use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::ffi::OsStr;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, LazyLock, Weak};

use parking_lot::{Mutex, RwLock};

use crate::instance::{Instance, PropertyKind, SarFolder, Variant};
use crate::scripting::Chunk;
use crate::vfs::VfsEntry;

pub use shade_sar::folder::file_name;
pub use shade_sar::{EXTENSION, FORMAT_VERSION, MAGIC, Manifest};

pub const MOUNT_DIR: &str = ".sar";
pub const SCRIPTS_DIR: &str = ".scripts";
pub const SERVICE: &str = "SarService";
pub const DEFAULT_FOLDER: &str = "mods";
pub const WRITER: &str = "Shade Studio";
const MAX_REWRITE: usize = 16 * 1024 * 1024;

pub struct Archive {
    inner: shade_sar::Archive,
    compiled: Mutex<HashMap<String, Result<Chunk, String>>>,
}

impl std::fmt::Debug for Archive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.inner.fmt(f)
    }
}

impl Archive {
    pub fn read_index(file: &Path) -> Result<Archive, String> {
        Ok(Archive { inner: shade_sar::Archive::open(file)?, compiled: Mutex::new(HashMap::new()) })
    }

    pub fn id(&self) -> &str {
        self.inner.id()
    }

    pub fn file(&self) -> &Path {
        self.inner.file()
    }

    pub fn manifest(&self) -> &Manifest {
        self.inner.manifest()
    }

    pub fn script_paths(&self) -> impl Iterator<Item = &str> {
        self.inner.scripts()
    }

    pub fn asset_paths(&self) -> impl Iterator<Item = &str> {
        self.inner.assets()
    }

    pub fn has_asset(&self, path: &str) -> bool {
        self.inner.has_asset(path)
    }

    pub fn blob_reads(&self) -> usize {
        self.inner.blob_reads()
    }

    pub fn mount_root(&self) -> String {
        format!("{MOUNT_DIR}/{}", self.id())
    }

    pub fn asset_path(&self, asset: &str) -> String {
        format!("{MOUNT_DIR}/{}/{asset}", self.id())
    }

    pub fn script_path(&self, source: &str) -> String {
        format!("{MOUNT_DIR}/{}/{SCRIPTS_DIR}/{source}", self.id())
    }

    pub fn read_tree(&self) -> Result<Vec<u8>, String> {
        self.inner.read_tree().map_err(|error| error.to_string())
    }

    pub fn read_script(&self, source: &str) -> io::Result<Vec<u8>> {
        self.inner.read_script(source)
    }

    pub fn read_asset(&self, asset: &str) -> io::Result<Vec<u8>> {
        self.inner.read_asset(asset).map(|bytes| self.mount_text(bytes))
    }

    fn script_key(rest: &str) -> Option<&str> {
        rest.strip_prefix(SCRIPTS_DIR).and_then(|rest| rest.strip_prefix('/'))
    }

    fn read_relative(&self, rest: &str) -> io::Result<Vec<u8>> {
        match Self::script_key(rest) {
            Some(source) => self.read_script(source),
            None => self.read_asset(rest),
        }
    }

    fn is_file(&self, rest: &str) -> bool {
        match Self::script_key(rest) {
            Some(source) => self.inner.has_script(source),
            None => self.inner.has_asset(rest),
        }
    }

    fn has_relative(&self, rest: &str) -> bool {
        if rest.is_empty() {
            return true;
        }
        if rest == SCRIPTS_DIR {
            return self.inner.has_script_folder("");
        }
        match Self::script_key(rest) {
            Some(source) => self.inner.has_script(source) || self.inner.has_script_folder(source),
            None => self.inner.has_asset(rest) || self.inner.has_asset_folder(rest),
        }
    }

    fn mount_text(&self, bytes: Vec<u8>) -> Vec<u8> {
        if bytes.len() > MAX_REWRITE {
            return bytes;
        }
        let Ok(text) = std::str::from_utf8(&bytes) else {
            return bytes;
        };
        let mut current = Cow::Borrowed(text);
        for quote in ['"', '\'', '`'] {
            if let Some(rewritten) = self.rewrite_quoted(&current, quote) {
                current = Cow::Owned(rewritten);
            }
        }
        match current {
            Cow::Borrowed(_) => bytes,
            Cow::Owned(text) => text.into_bytes(),
        }
    }

    fn rewrite_quoted(&self, text: &str, quote: char) -> Option<String> {
        let mut out = String::new();
        let mut copied = 0;
        let mut rest_start = 0;
        let mut changed = false;
        while let Some(found) = text[rest_start..].find(quote) {
            let start = rest_start + found + quote.len_utf8();
            let Some(length) = text[start..].find(quote) else {
                break;
            };
            let inside = &text[start..start + length];
            let file = inside.split('#').next().unwrap_or(inside);
            if !inside.contains('\n') && self.inner.has_asset(file) {
                out.push_str(&text[copied..start]);
                out.push_str(&self.asset_path(inside));
                copied = start + length;
                changed = true;
            }
            rest_start = start + length + quote.len_utf8();
            if rest_start >= text.len() {
                break;
            }
        }
        changed.then(|| {
            out.push_str(&text[copied..]);
            out
        })
    }

    pub fn compile_scripts(&self) {
        let sources: Vec<String> = self.inner.scripts().map(str::to_string).collect();
        for source in sources {
            let key = self.script_path(&source);
            if self.compiled.lock().contains_key(&key) {
                continue;
            }
            let result = self
                .read_script(&source)
                .map_err(|error| error.to_string())
                .and_then(|bytes| crate::scripting::luau_compiler().compile(bytes).map(Chunk::from).map_err(|error| crate::scripting::scheduler::error_message(&error)))
                .map_err(|message| format!("{source}: {message}"));
            self.compiled.lock().insert(key, result);
        }
    }

    pub fn compiled(&self, virtual_path: &str) -> Option<Result<Chunk, String>> {
        self.compiled.lock().get(virtual_path).cloned()
    }

    pub fn chunks(&self) -> Vec<(String, Chunk)> {
        self.compiled.lock().iter().filter_map(|(path, chunk)| chunk.as_ref().ok().map(|chunk| (path.clone(), chunk.clone()))).collect()
    }
}

static MOUNTS: LazyLock<RwLock<HashMap<String, Weak<Archive>>>> = LazyLock::new(|| RwLock::new(HashMap::new()));

pub fn open(file: &Path) -> Result<Arc<Archive>, String> {
    let archive = Archive::read_index(file)?;
    let mut mounts = MOUNTS.write();
    mounts.retain(|_, archive| archive.strong_count() > 0);
    if let Some(existing) = mounts.get(archive.id()).and_then(Weak::upgrade)
        && existing.file() == archive.file()
    {
        return Ok(existing);
    }
    let archive = Arc::new(archive);
    mounts.insert(archive.id().to_string(), Arc::downgrade(&archive));
    Ok(archive)
}

pub fn mounted(id: &str) -> Option<Arc<Archive>> {
    MOUNTS.read().get(id).and_then(Weak::upgrade)
}

pub fn mounted_count() -> usize {
    MOUNTS.read().values().filter(|archive| archive.strong_count() > 0).count()
}

fn split_virtual(path: &Path) -> Option<(Arc<Archive>, String)> {
    if !path.as_os_str().as_encoded_bytes().windows(MOUNT_DIR.len()).any(|window| window == MOUNT_DIR.as_bytes()) {
        return None;
    }
    let parts: Vec<Component> = path.components().collect();
    let marker = Component::Normal(OsStr::new(MOUNT_DIR));
    for index in 0..parts.len().saturating_sub(1) {
        if parts[index] != marker {
            continue;
        }
        let Component::Normal(id) = parts[index + 1] else {
            continue;
        };
        let Some(archive) = id.to_str().and_then(mounted) else {
            continue;
        };
        let mut rest = Vec::new();
        for part in &parts[index + 2..] {
            match part {
                Component::Normal(name) => rest.push(name.to_str()?),
                _ => return None,
            }
        }
        return Some((archive, rest.join("/")));
    }
    None
}

fn split_relative(relative: &str) -> Option<(Arc<Archive>, String)> {
    let rest = relative.strip_prefix(MOUNT_DIR)?.strip_prefix('/')?;
    let (id, rest) = rest.split_once('/').unwrap_or((rest, ""));
    let rest = rest.trim_end_matches('/');
    if !rest.is_empty() && !shade_sar::safe_path(rest, true) {
        return None;
    }
    Some((mounted(id)?, rest.to_string()))
}

pub fn read_virtual(path: &Path) -> Option<io::Result<Vec<u8>>> {
    let (archive, rest) = split_virtual(path)?;
    Some(archive.read_relative(&rest))
}

pub fn exists_virtual(path: &Path) -> Option<bool> {
    let (archive, rest) = split_virtual(path)?;
    Some(archive.has_relative(&rest))
}

pub fn is_file_virtual(path: &Path) -> Option<bool> {
    let (archive, rest) = split_virtual(path)?;
    Some(archive.is_file(&rest))
}

pub fn vfs_entry(relative: &str) -> Option<VfsEntry> {
    let (archive, rest) = split_relative(relative)?;
    if !archive.has_relative(&rest) {
        return None;
    }
    let path = relative.trim_end_matches('/').to_string();
    let (parent, file) = path.rsplit_once('/').map(|(parent, file)| (parent.to_string(), file.to_string())).unwrap_or_default();
    let is_dir = rest.is_empty() || !archive.is_file(&rest);
    let as_path = Path::new(&file);
    let name = if is_dir { file.clone() } else { as_path.file_stem().map(|stem| stem.to_string_lossy().to_string()).unwrap_or_else(|| file.clone()) };
    let extension = if is_dir { String::new() } else { as_path.extension().map(|extension| extension.to_string_lossy().to_lowercase()).unwrap_or_default() };
    Some(VfsEntry { path, parent, name, extension, is_dir })
}

pub fn archive_of_path(path: &str) -> Option<Arc<Archive>> {
    split_relative(path).map(|(archive, _)| archive)
}

pub fn scoped_asset(script_source: &str, path: &str) -> Option<String> {
    if path.starts_with(MOUNT_DIR) {
        return None;
    }
    let (archive, rest) = split_relative(script_source)?;
    Archive::script_key(&rest)?;
    let file = path.split('#').next().unwrap_or(path);
    archive.has_asset(file).then(|| archive.asset_path(path))
}

#[derive(Default)]
struct SarHold {
    archive: Option<Arc<Archive>>,
    pending: bool,
}

pub fn archive_of(folder: &Instance) -> Option<Arc<Archive>> {
    folder.existing_extra(|hold: &mut SarHold| hold.archive.clone()).flatten()
}

fn hold(folder: &Instance, archive: Arc<Archive>, pending: bool) {
    folder.with_extra(|hold: &mut SarHold| {
        hold.archive = Some(archive);
        hold.pending = pending;
    });
    let weak = folder.downgrade();
    folder.signals().destroying.bind_native_once(move |_| {
        if let Some(folder) = weak.upgrade() {
            drop(folder.take_extra::<SarHold>());
        }
    });
}

pub fn service(game: &Instance) -> Option<Instance> {
    crate::instance::game::get_service(game, SERVICE)
}

pub fn loaded(game: &Instance) -> Vec<(Instance, Arc<Archive>)> {
    let Some(service) = service(game) else {
        return Vec::new();
    };
    service
        .children()
        .into_iter()
        .filter(|child| !child.is_destroyed())
        .filter_map(|child| archive_of(&child).map(|archive| (child, archive)))
        .collect()
}

pub fn scene_ended(game: &Instance) {
    for (folder, _) in loaded(game) {
        let _ = folder.destroy();
    }
}

pub struct Prepared {
    pub archive: Arc<Archive>,
    pub folder: Instance,
    pub entry: Instance,
}

fn describe(error: impl std::fmt::Display, file: &Path) -> String {
    format!("{}: {error}", file.display())
}

pub fn prepare(file: &Path) -> Result<Prepared, String> {
    let archive = open(file)?;
    instantiate(&archive)
}

pub enum Load {
    Loaded(Instance),
    Fresh(Prepared),
}

pub fn loaded_folder(game: &Instance, id: &str) -> Option<Instance> {
    loaded(game).into_iter().find(|(_, archive)| archive.id() == id).map(|(folder, _)| folder)
}

pub fn prepare_for(service: &Instance, file: &Path) -> Result<Load, String> {
    let archive = open(file)?;
    if let Some(existing) = service.parent().and_then(|game| loaded_folder(&game, archive.id())) {
        return Ok(Load::Loaded(existing));
    }
    instantiate(&archive).map(Load::Fresh)
}

fn entry_by_path(folder: &Instance, names: &[String]) -> Option<Instance> {
    if names.is_empty() {
        return None;
    }
    names.iter().try_fold(folder.clone(), |parent, name| parent.find_first_child(name, false))
}

pub fn instantiate(archive: &Arc<Archive>) -> Result<Prepared, String> {
    let tree = archive.read_tree().map_err(|error| describe(error, archive.file()))?;
    let folder = crate::project::load_model_bytes(&tree).map_err(|error| describe(format!("its instance tree can't be loaded: {error}"), archive.file()))?;
    if folder.class_name() != "SarFolder" {
        return Err(describe(format!("its root is a {}, not a SarFolder", folder.class_name()), archive.file()));
    }
    archive.compile_scripts();
    folder.set_archivable_raw(false);
    let renamed: HashMap<String, String> = archive.asset_paths().map(|asset| (asset.to_string(), archive.asset_path(asset))).collect();
    crate::ssmf::remap_assets(std::slice::from_ref(&folder), &renamed);
    for instance in crate::ssmf::subtree(&folder) {
        if let Some(source) = crate::ssmf::script_path(&instance) {
            let _ = instance.set_property("SourcePath", Variant::String(archive.script_path(&source)));
        }
    }
    let name = archive.manifest().name.clone();
    let entry = entry_point(&folder, archive)
        .ok_or_else(|| format!("{name} ({}) has no entry point: its SarFolder's EntryPoint is empty", archive.file().display()))?;
    let source = crate::ssmf::script_path(&entry).unwrap_or_default();
    match archive.compiled(&source) {
        Some(Ok(_)) => {}
        Some(Err(message)) => return Err(format!("{name}'s entry point {} does not compile: {message}", entry.name())),
        None => return Err(format!("{name}'s entry point {} has no source in {}", entry.name(), archive.file().display())),
    }
    Ok(Prepared { archive: archive.clone(), folder, entry })
}

pub fn attach(service: &Instance, prepared: Prepared, pending: bool) -> Result<(Instance, bool), String> {
    if let Some(existing) = service.parent().and_then(|game| loaded_folder(&game, prepared.archive.id())) {
        return Ok((existing, false));
    }
    hold(&prepared.folder, prepared.archive.clone(), pending);
    prepared.folder.set_parent(Some(service)).map_err(|error| error.to_string())?;
    Ok((prepared.folder, true))
}

pub fn take_pending(game: &Instance) -> Vec<(Instance, Arc<Archive>)> {
    loaded(game)
        .into_iter()
        .filter(|(folder, _)| folder.existing_extra(|hold: &mut SarHold| std::mem::take(&mut hold.pending)).unwrap_or(false))
        .collect()
}

pub fn entry_point(folder: &Instance, archive: &Archive) -> Option<Instance> {
    folder
        .cast::<SarFolder>()
        .and_then(|folder| folder.entry_point())
        .or_else(|| entry_by_path(folder, &archive.manifest().entry_point))
        .filter(|entry| entry.is_a("Script") && entry.is_descendant_of(folder))
}

#[derive(Clone, Default)]
pub struct KeptSars(Arc<Mutex<Vec<Arc<Archive>>>>);

impl KeptSars {
    pub fn keep(&self, archive: &Arc<Archive>) -> bool {
        let mut kept = self.0.lock();
        if kept.iter().any(|existing| existing.id() == archive.id()) {
            return false;
        }
        kept.push(archive.clone());
        true
    }

    pub fn release(&self, id: &str) -> bool {
        let released: Vec<Arc<Archive>> = {
            let mut kept = self.0.lock();
            let (released, rest) = std::mem::take(&mut *kept).into_iter().partition(|archive| archive.id() == id);
            *kept = rest;
            released
        };
        !released.is_empty()
    }

    pub fn contains(&self, id: &str) -> bool {
        self.0.lock().iter().any(|archive| archive.id() == id)
    }

    pub fn list(&self) -> Vec<Arc<Archive>> {
        self.0.lock().clone()
    }

    pub fn clear(&self) {
        let released = std::mem::take(&mut *self.0.lock());
        drop(released);
    }
}

pub fn attach_kept(game: &Instance, kept: &KeptSars) -> Vec<String> {
    let archives = kept.list();
    if archives.is_empty() {
        return Vec::new();
    }
    let Some(service) = service(game) else {
        return vec![String::from("kept SARs could not be re-attached: the scene has no SarService")];
    };
    let mut problems = Vec::new();
    for archive in archives {
        if let Err(message) = instantiate(&archive).and_then(|prepared| attach(&service, prepared, true)) {
            problems.push(format!("Could not re-attach kept SAR {}: {message}", archive.manifest().name));
        }
    }
    problems
}

#[derive(Debug)]
pub struct Exported {
    pub bytes: Vec<u8>,
    pub manifest: Manifest,
    pub instances: usize,
    pub scripts: usize,
    pub assets: usize,
    pub missing: Vec<String>,
    pub warnings: Vec<String>,
}

fn relative_names(folder: &Instance, target: &Instance) -> Vec<String> {
    let mut names = vec![target.name()];
    names.extend(target.ancestors().take_while(|ancestor| ancestor != folder).map(|ancestor| ancestor.name()));
    names.reverse();
    names
}

fn inside(folder: &Instance, target: &Instance) -> bool {
    target == folder || target.is_descendant_of(folder)
}

pub fn outside_references(folder: &Instance) -> Vec<String> {
    let mut found = Vec::new();
    for instance in crate::ssmf::subtree(folder) {
        for property in instance.class().all_properties() {
            if !property.serialized || !matches!(property.kind, PropertyKind::Instance(_)) {
                continue;
            }
            if let Variant::Instance(Some(target)) = (property.get)(&instance)
                && !inside(folder, &target)
            {
                found.push(format!(
                    "{}.{} points at {}, which is outside {}; it will be empty when the SAR loads",
                    instance.full_name(),
                    property.name,
                    target.full_name(),
                    folder.name()
                ));
            }
        }
    }
    found
}

pub fn export(folder: &Instance, read_script: &dyn Fn(&str) -> Option<String>, read_asset: &dyn Fn(&str) -> Option<Vec<u8>>) -> Result<Exported, String> {
    let sar = folder.cast::<SarFolder>().ok_or_else(|| format!("{} is a {}, not a SarFolder", folder.full_name(), folder.class_name()))?;
    let name = folder.name();
    if !folder.archivable() {
        return Err(format!("{name} is not archivable, so it can't be exported"));
    }
    let entry = sar.entry_point().ok_or_else(|| format!("{name} has no EntryPoint; set it to the Script that starts the mod"))?;
    if !entry.is_descendant_of(folder) {
        return Err(format!("{name}'s EntryPoint {} is outside the SarFolder; it must be a Script inside it", entry.full_name()));
    }
    if !entry.archivable() || !entry.ancestors().take_while(|ancestor| ancestor != folder).all(|ancestor| ancestor.archivable()) {
        return Err(format!("{name}'s EntryPoint {} is not archivable", entry.full_name()));
    }
    if entry.get_property("Enabled") == Ok(Variant::Bool(false)) {
        return Err(format!("{name}'s EntryPoint {} is disabled; enable it so the mod can start", entry.full_name()));
    }
    let entry_source = crate::ssmf::script_path(&entry).ok_or_else(|| format!("{name}'s EntryPoint {} has no SourcePath", entry.full_name()))?;
    let mut warnings = outside_references(folder);
    let collected = crate::ssmf::collect(std::slice::from_ref(folder), read_script, read_asset);
    if !collected.package.scripts.contains_key(&entry_source) {
        return Err(format!("{name}'s EntryPoint source {entry_source} could not be read"));
    }
    let root = collected.package.roots.into_iter().next().ok_or_else(|| format!("{name} could not be serialized"))?;
    let tree = serde_json::to_vec(&root).map_err(|error| error.to_string())?;
    let mut assets = BTreeMap::new();
    for (path, bytes) in collected.package.assets {
        if shade_sar::safe_path(&path, false) {
            assets.insert(path, bytes);
        } else {
            warnings.push(format!("{path} was left out: SAR asset paths can't have hidden folders or files"));
        }
    }
    let mut scripts = BTreeMap::new();
    for (path, source) in collected.package.scripts {
        if shade_sar::safe_path(&path, true) {
            scripts.insert(path, source.into_bytes());
        } else {
            warnings.push(format!("script {path} was left out: its SourcePath leaves the project"));
        }
    }
    let state = sar.read(|state| state.clone());
    let manifest = Manifest {
        name: name.clone(),
        version: state.version,
        author: state.author,
        description: state.description,
        entry_point: relative_names(folder, &entry),
        shade_version: env!("CARGO_PKG_VERSION").to_string(),
        writer: WRITER.to_string(),
        format_version: FORMAT_VERSION,
    };
    let contents = shade_sar::Contents { manifest: manifest.clone(), tree, scripts, assets };
    let bytes = shade_sar::encode(&contents)?;
    Ok(Exported {
        bytes,
        manifest,
        instances: collected.count,
        scripts: contents.scripts.len(),
        assets: contents.assets.len(),
        missing: collected.missing,
        warnings,
    })
}

pub fn resolve_file(root: &Path, path: &str) -> Result<PathBuf, String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err(String::from("expected a path to a .sar file"));
    }
    let candidate = PathBuf::from(trimmed);
    Ok(if candidate.is_absolute() { candidate } else { root.join(candidate) })
}

pub fn list_files(root: &Path, folder: &str) -> Vec<String> {
    let shown = folder.trim().replace('\\', "/").trim_end_matches('/').to_string();
    let shown = if shown.is_empty() { String::from(".") } else { shown };
    let Ok(directory) = resolve_file(root, &shown) else {
        return Vec::new();
    };
    let mut files: Vec<String> = std::fs::read_dir(directory)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .filter(|name| Path::new(name).extension().is_some_and(|extension| extension.eq_ignore_ascii_case(EXTENSION)))
        .map(|name| if shown == "." { name } else { format!("{shown}/{name}") })
        .collect();
    files.sort();
    files
}

#[cfg(test)]
mod tests;
