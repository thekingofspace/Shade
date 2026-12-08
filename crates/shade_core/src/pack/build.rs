use std::borrow::Cow;
use std::collections::BTreeMap;
use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rayon::prelude::*;

use super::layout::{EntryRecord, Item, LAYOUT_FORMAT, Layout, PakRecord, PlannedPak, Stamp, Tier, plan};
use super::groups::PakGroups;
use super::{Index, IndexEntry, IndexPak, PACK_FILE, PAK_DIRECTORY, PAK_EXTENSION, PAK_HEADER, Sealer, key_fingerprint, pak_header, read_pak_header, write_index};

const SETTLED: Duration = Duration::from_secs(2);
const WRITERS: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PackSource {
    Bytes(Vec<u8>),
    File(PathBuf),
}

impl PackSource {
    pub fn read(&self) -> io::Result<Cow<'_, [u8]>> {
        match self {
            Self::Bytes(bytes) => Ok(Cow::Borrowed(bytes)),
            Self::File(path) => std::fs::read(path).map(Cow::Owned).map_err(|error| io::Error::new(error.kind(), format!("{}: {error}", path.display()))),
        }
    }
}

impl From<Vec<u8>> for PackSource {
    fn from(bytes: Vec<u8>) -> Self {
        Self::Bytes(bytes)
    }
}

pub struct PackBuild<'a> {
    pub data: &'a Path,
    pub key: [u8; 32],
    pub cache: Option<&'a Path>,
    pub reuse: &'a [PathBuf],
    pub groups: &'a PakGroups,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PackReport {
    pub files: usize,
    pub paks: usize,
    pub written: usize,
    pub written_bytes: u64,
    pub reused: usize,
    pub total_bytes: u64,
    pub fresh_layout: bool,
}

impl std::fmt::Display for PackReport {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "{} file(s) in {} pak(s), {} ({} written, {}; {} reused)",
            self.files,
            self.paks,
            size_text(self.total_bytes),
            self.written,
            size_text(self.written_bytes),
            self.reused
        )
    }
}

pub fn size_text(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let value = bytes as f64;
    if value >= GB {
        format!("{:.1} GB", value / GB)
    } else if value >= MB {
        format!("{:.1} MB", value / MB)
    } else if value >= KB {
        format!("{:.0} KB", value / KB)
    } else {
        format!("{bytes} B")
    }
}

struct Measured {
    item: Item,
    stamp: Option<Stamp>,
}

struct Placed {
    record: PakRecord,
    entries: Vec<(String, EntryRecord)>,
}

fn cancelled_error() -> io::Error {
    io::Error::new(io::ErrorKind::Interrupted, "cancelled")
}

fn stamp(metadata: &std::fs::Metadata, now: SystemTime) -> Option<Stamp> {
    let modified = metadata.modified().ok()?;
    if now.duration_since(modified).ok()? < SETTLED {
        return None;
    }
    let since = modified.duration_since(UNIX_EPOCH).ok()?;
    Some(Stamp { size: metadata.len(), seconds: since.as_secs(), nanos: since.subsec_nanos() })
}

fn measure(files: &BTreeMap<String, PackSource>, previous: Option<&Layout>, cancelled: &(dyn Fn() -> bool + Sync)) -> io::Result<BTreeMap<String, Measured>> {
    let now = SystemTime::now();
    let sources: Vec<(&String, &PackSource)> = files.iter().collect();
    sources
        .par_iter()
        .map(|(path, source)| {
            if cancelled() {
                return Err(cancelled_error());
            }
            let measured = match source {
                PackSource::Bytes(bytes) => Measured { item: Item { size: bytes.len() as u64, hash: *blake3::hash(bytes).as_bytes() }, stamp: None },
                PackSource::File(file) => {
                    let described = |error: io::Error| io::Error::new(error.kind(), format!("{}: {error}", file.display()));
                    let metadata = std::fs::metadata(file).map_err(described)?;
                    let stamp = stamp(&metadata, now);
                    let known = previous.and_then(|layout| layout.entries.get(path.as_str())).filter(|known| stamp.is_some() && known.stamp == stamp);
                    match known {
                        Some(known) => Measured { item: Item { size: known.size, hash: known.hash }, stamp },
                        None => {
                            let mut hasher = blake3::Hasher::new();
                            hasher.update_reader(std::fs::File::open(file).map_err(described)?).map_err(described)?;
                            Measured { item: Item { size: hasher.count(), hash: *hasher.finalize().as_bytes() }, stamp }
                        }
                    }
                }
            };
            Ok(((*path).clone(), measured))
        })
        .collect()
}

fn same_file(first: &Path, second: &Path) -> bool {
    match (first.canonicalize(), second.canonicalize()) {
        (Ok(first), Ok(second)) => first == second,
        _ => false,
    }
}

fn reuse(sources: &[PathBuf], file_name: &str, record: &PakRecord, target: &Path) -> bool {
    for source in sources {
        let candidate = source.join(PAK_DIRECTORY).join(file_name);
        let matches = std::fs::metadata(&candidate).is_ok_and(|metadata| metadata.is_file() && metadata.len() == record.length)
            && read_pak_header(&candidate).is_ok_and(|content| content == record.content);
        if !matches {
            continue;
        }
        if same_file(&candidate, target) {
            return true;
        }
        let temporary = target.with_extension("link");
        let _ = std::fs::remove_file(&temporary);
        let placed = std::fs::hard_link(&candidate, &temporary).or_else(|_| std::fs::copy(&candidate, &temporary).map(|_| ())).and_then(|()| std::fs::rename(&temporary, target));
        if placed.is_ok() {
            return true;
        }
        let _ = std::fs::remove_file(&temporary);
    }
    false
}

fn record_of(pak: &PlannedPak, content: [u8; 32], length: u64) -> PakRecord {
    PakRecord { tier: pak.tier, lane: pak.lane, name: pak.name.clone(), required: pak.required, content, length, members: pak.members.clone() }
}

fn content_update(hasher: &mut blake3::Hasher, path: &str, hash: &[u8; 32], nonce: &[u8; 12], length: u64) {
    hasher.update(&(path.len() as u64).to_le_bytes());
    hasher.update(path.as_bytes());
    hasher.update(hash);
    hasher.update(nonce);
    hasher.update(&length.to_le_bytes());
}

fn write_pak(
    data: &Path,
    id: u32,
    pak: &PlannedPak,
    files: &BTreeMap<String, PackSource>,
    measured: &BTreeMap<String, Measured>,
    sealer: &Sealer,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> io::Result<Placed> {
    let target = data.join(PAK_DIRECTORY).join(pak.file_name(id));
    let temporary = target.with_extension("partial");
    let written = (|| {
        let mut writer = io::BufWriter::new(std::fs::File::create(&temporary)?);
        writer.write_all(&[0u8; PAK_HEADER as usize])?;
        let mut content = sealer.content();
        let mut offset = PAK_HEADER;
        let mut entries = Vec::with_capacity(pak.members.len());
        for member in &pak.members {
            if cancelled() {
                return Err(cancelled_error());
            }
            let source = files.get(member).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("{member} is not in the build")))?;
            let plain = source.read()?;
            let hash = *blake3::hash(&plain).as_bytes();
            let size = plain.len() as u64;
            let (sealed, nonce) = sealer.seal(member.as_bytes(), &plain)?;
            drop(plain);
            writer.write_all(&sealed)?;
            let length = sealed.len() as u64;
            content_update(&mut content, member, &hash, &nonce, length);
            let stamp = measured.get(member).filter(|known| known.item.hash == hash).and_then(|known| known.stamp);
            entries.push((member.clone(), EntryRecord { pak: id, size, hash, offset, length, nonce, stamp }));
            offset += length;
        }
        let mut file = writer.into_inner().map_err(|error| error.into_error())?;
        let content: [u8; 32] = *content.finalize().as_bytes();
        file.seek(SeekFrom::Start(0))?;
        file.write_all(&pak_header(&content))?;
        drop(file);
        std::fs::rename(&temporary, &target)?;
        Ok(Placed { record: record_of(pak, content, offset), entries })
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    written
}

fn remove_stale(directory: &Path, keep: &[String]) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let ours = [PAK_EXTENSION, "partial", "link"].iter().any(|extension| name.ends_with(&format!(".{extension}")));
        if ours && !keep.contains(&name) && entry.path().is_file() {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

pub fn build_packs(build: &PackBuild, files: &BTreeMap<String, PackSource>, cancelled: &(dyn Fn() -> bool + Sync)) -> io::Result<PackReport> {
    let sealer = Sealer::new(build.key);
    let fingerprint = key_fingerprint(&build.key);
    let previous = build.cache.and_then(Layout::load);
    let measured = measure(files, previous.as_ref(), cancelled)?;
    let items: BTreeMap<String, Item> = measured.iter().map(|(path, measured)| (path.clone(), measured.item)).collect();
    let plan = plan(previous.as_ref(), &items, &fingerprint, build.groups);
    let directory = build.data.join(PAK_DIRECTORY);
    std::fs::create_dir_all(&directory)?;
    let keep: Vec<String> = plan.paks.iter().map(|(id, pak)| pak.file_name(*id)).collect();
    remove_stale(&directory, &keep);
    let mut placed: BTreeMap<u32, Placed> = BTreeMap::new();
    let mut work: Vec<(u32, &PlannedPak)> = Vec::new();
    for (id, pak) in &plan.paks {
        let known = previous.as_ref().filter(|_| !pak.dirty).and_then(|previous| previous.paks.get(id).map(|record| (previous, record)));
        if let Some((previous, record)) = known
            && reuse(build.reuse, &pak.file_name(*id), record, &build.data.join(PAK_DIRECTORY).join(pak.file_name(*id)))
        {
            let entries = pak
                .members
                .iter()
                .filter_map(|member| {
                    let mut entry = previous.entries.get(member)?.clone();
                    entry.stamp = measured.get(member).and_then(|measured| measured.stamp);
                    Some((member.clone(), entry))
                })
                .collect();
            placed.insert(*id, Placed { record: record_of(pak, record.content, record.length), entries });
            continue;
        }
        work.push((*id, pak));
    }
    if cancelled() {
        return Err(cancelled_error());
    }
    let reused = placed.len();
    let (large, rest): (Vec<_>, Vec<_>) = work.into_iter().partition(|(_, pak)| pak.tier == Tier::Large);
    let write = |(id, pak): &(u32, &PlannedPak)| write_pak(build.data, *id, pak, files, &measured, &sealer, cancelled).map(|placed| (*id, placed));
    let threads = std::thread::available_parallelism().map_or(1, usize::from).min(WRITERS);
    let mut written: Vec<io::Result<(u32, Placed)>> = match rayon::ThreadPoolBuilder::new().num_threads(threads).build() {
        Ok(pool) => pool.install(|| rest.par_iter().map(write).collect()),
        Err(_) => rest.iter().map(write).collect(),
    };
    written.extend(large.iter().map(write));
    let mut report = PackReport { files: files.len(), paks: plan.paks.len(), reused, fresh_layout: previous.is_none(), ..PackReport::default() };
    for result in written {
        let (id, pak) = result?;
        report.written += 1;
        report.written_bytes += pak.record.length;
        placed.insert(id, pak);
    }
    let mut layout = Layout { format: LAYOUT_FORMAT, key: fingerprint, next_pak: plan.next_pak, paks: BTreeMap::new(), entries: BTreeMap::new() };
    for (id, pak) in placed {
        report.total_bytes += pak.record.length;
        layout.entries.extend(pak.entries);
        layout.paks.insert(id, pak.record);
    }
    if !layout.is_consistent() {
        return Err(io::Error::other("the planned game data layout is inconsistent"));
    }
    let index = Index {
        paks: layout
            .paks
            .iter()
            .map(|(id, pak)| IndexPak { id: *id, name: pak.name.clone(), required: pak.required, length: pak.length, content: pak.content })
            .collect(),
        entries: layout.entries.iter().map(|(path, entry)| (path.clone(), IndexEntry { pak: entry.pak, offset: entry.offset, length: entry.length, nonce: entry.nonce })).collect(),
    };
    write_index(&build.data.join(PACK_FILE), &index, &sealer)?;
    if let Some(cache) = build.cache {
        layout.save(cache)?;
    }
    Ok(report)
}

pub fn write_pack(output: &Path, files: &BTreeMap<String, Vec<u8>>, key: [u8; 32]) -> io::Result<()> {
    let data = output.parent().unwrap_or(Path::new("."));
    if output.file_name().and_then(|name| name.to_str()) != Some(PACK_FILE) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("the game data index must be named {PACK_FILE}")));
    }
    let sources: BTreeMap<String, PackSource> = files.iter().map(|(path, bytes)| (path.clone(), PackSource::Bytes(bytes.clone()))).collect();
    build_packs(&PackBuild { data, key, cache: None, reuse: &[], groups: &PakGroups::default() }, &sources, &|| false).map(|_| ())
}
