use std::collections::{BTreeMap, HashMap, HashSet};
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::groups::{PakGroup, PakGroups};

pub const LAYOUT_FORMAT: u32 = 1;
pub const SMALL_ASSET: u64 = 256 * 1024;
pub const LARGE_ASSET: u64 = 16 * 1024 * 1024;
pub const SMALL_PAK: u64 = 8 * 1024 * 1024;
pub const MEDIUM_PAK: u64 = 32 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Tier {
    Small,
    Medium,
    Large,
}

impl Tier {
    pub fn of(size: u64) -> Self {
        if size < SMALL_ASSET {
            Self::Small
        } else if size < LARGE_ASSET {
            Self::Medium
        } else {
            Self::Large
        }
    }

    pub fn capacity(self) -> Option<u64> {
        match self {
            Self::Small => Some(SMALL_PAK),
            Self::Medium => Some(MEDIUM_PAK),
            Self::Large => None,
        }
    }

    pub fn growth_limit(self) -> Option<u64> {
        self.capacity().map(|capacity| capacity + capacity / 4)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Lane {
    Data,
    Assets,
}

impl Lane {
    pub fn of(path: &str) -> Self {
        match path.strip_prefix(crate::project::ASSETS_DIR) {
            Some(rest) if rest.starts_with('/') => Self::Assets,
            _ => Self::Data,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stamp {
    pub size: u64,
    pub seconds: u64,
    pub nanos: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryRecord {
    pub pak: u32,
    pub size: u64,
    #[serde(with = "hex")]
    pub hash: [u8; 32],
    pub offset: u64,
    pub length: u64,
    #[serde(with = "hex")]
    pub nonce: [u8; 12],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stamp: Option<Stamp>,
}

fn yes() -> bool {
    true
}

fn is_true(value: &bool) -> bool {
    *value
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PakRecord {
    pub tier: Tier,
    pub lane: Lane,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub required: bool,
    #[serde(with = "hex")]
    pub content: [u8; 32],
    pub length: u64,
    pub members: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layout {
    pub format: u32,
    #[serde(with = "hex")]
    pub key: [u8; 32],
    pub next_pak: u32,
    pub paks: BTreeMap<u32, PakRecord>,
    pub entries: BTreeMap<String, EntryRecord>,
}

impl Layout {
    pub fn load(path: &Path) -> Option<Self> {
        let layout: Self = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
        layout.is_consistent().then_some(layout)
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(directory) = path.parent() {
            std::fs::create_dir_all(directory)?;
        }
        let bytes = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        crate::project::write_atomic(path, &bytes)
    }

    pub fn is_consistent(&self) -> bool {
        let pak_members: usize = self.paks.values().map(|pak| pak.members.len()).sum();
        let mut names = HashSet::new();
        let unique_names = self.paks.values().filter_map(|pak| pak.name.as_ref()).all(|name| names.insert(name.to_ascii_lowercase()));
        unique_names
            && self.format == LAYOUT_FORMAT
            && pak_members == self.entries.len()
            && self.entries.values().all(|entry| self.paks.contains_key(&entry.pak))
            && self.paks.iter().all(|(id, pak)| {
                *id > 0
                    && *id < self.next_pak
                    && !pak.members.is_empty()
                    && pak.members.windows(2).all(|pair| pair[0] < pair[1])
                    && (pak.name.is_some() || pak.tier != Tier::Large || pak.members.len() == 1)
                    && (pak.name.is_some() || pak.required)
                    && pak.name.as_deref().is_none_or(|name| super::groups::check_name(name).is_ok())
                    && pak.members.iter().all(|member| self.entries.get(member).is_some_and(|entry| entry.pak == *id))
            })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Item {
    pub size: u64,
    pub hash: [u8; 32],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedPak {
    pub tier: Tier,
    pub lane: Lane,
    pub name: Option<String>,
    pub required: bool,
    pub members: Vec<String>,
    pub dirty: bool,
}

impl PlannedPak {
    pub fn file_name(&self, id: u32) -> String {
        super::pak_file_name(id, self.name.as_deref())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub next_pak: u32,
    pub paks: BTreeMap<u32, PlannedPak>,
}

pub fn plan(previous: Option<&Layout>, items: &BTreeMap<String, Item>, key: &[u8; 32], groups: &PakGroups) -> Plan {
    let mut paks = BTreeMap::new();
    let mut placed: HashSet<&str> = HashSet::new();
    let mut next_pak = previous.map_or(1, |previous| previous.next_pak.max(1));
    let rekeyed = previous.is_some_and(|previous| previous.key != *key);
    let unchanged = |member: &str, item: &Item| previous.and_then(|previous| previous.entries.get(member)).is_some_and(|entry| entry.hash == item.hash && entry.size == item.size);
    let mut grouped: BTreeMap<&str, (&PakGroup, Vec<&String>)> = BTreeMap::new();
    if !groups.is_empty() {
        for path in items.keys() {
            if let Some(group) = groups.group_of(path) {
                grouped.entry(group.name.as_str()).or_insert_with(|| (group, Vec::new())).1.push(path);
            }
        }
    }
    let named: HashMap<&str, (u32, &PakRecord)> = previous
        .map(|previous| previous.paks.iter().filter_map(|(id, pak)| pak.name.as_deref().map(|name| (name, (*id, pak)))).collect())
        .unwrap_or_default();
    for (name, (group, members)) in grouped {
        let members: Vec<String> = members.into_iter().cloned().collect();
        let total: u64 = members.iter().map(|member| items[member].size).sum();
        let (id, dirty) = match named.get(name) {
            Some((id, record)) => (*id, rekeyed || record.members != members || !members.iter().all(|member| unchanged(member, &items[member]))),
            None => {
                next_pak += 1;
                (next_pak - 1, true)
            }
        };
        for member in &members {
            if let Some((path, _)) = items.get_key_value(member) {
                placed.insert(path.as_str());
            }
        }
        paks.insert(id, PlannedPak { tier: Tier::of(total), lane: Lane::Assets, name: Some(name.to_string()), required: group.required, members, dirty });
    }
    if let Some(previous) = previous {
        for (id, pak) in previous.paks.iter().filter(|(_, pak)| pak.name.is_none()) {
            let mut dirty = rekeyed;
            let mut kept: Vec<String> = Vec::new();
            let mut changed: Vec<(&str, u64)> = Vec::new();
            let mut total = 0u64;
            for member in &pak.members {
                let Some(item) = items.get(member).filter(|_| !placed.contains(member.as_str())) else {
                    dirty = true;
                    continue;
                };
                if unchanged(member, item) {
                    total += item.size;
                    kept.push(member.clone());
                } else if Tier::of(item.size) == pak.tier {
                    changed.push((member, item.size));
                } else {
                    dirty = true;
                }
            }
            let limit = pak.tier.growth_limit();
            for (member, size) in changed {
                dirty = true;
                if limit.is_none_or(|limit| total + size <= limit) {
                    total += size;
                    kept.push(member.to_string());
                }
            }
            if kept.is_empty() {
                continue;
            }
            kept.sort();
            for member in &kept {
                if let Some((path, _)) = items.get_key_value(member) {
                    placed.insert(path.as_str());
                }
            }
            paks.insert(*id, PlannedPak { tier: pak.tier, lane: pak.lane, name: None, required: true, members: kept, dirty });
        }
    }
    let mut buckets: BTreeMap<(Lane, Tier), Vec<(&String, u64)>> = BTreeMap::new();
    for (path, item) in items {
        if !placed.contains(path.as_str()) {
            buckets.entry((Lane::of(path), Tier::of(item.size))).or_default().push((path, item.size));
        }
    }
    for ((lane, tier), members) in buckets {
        let capacity = tier.capacity();
        let mut open: Vec<String> = Vec::new();
        let mut total = 0u64;
        for (path, size) in members {
            let fits = !open.is_empty() && capacity.is_some_and(|capacity| total + size <= capacity);
            if !fits && !open.is_empty() {
                paks.insert(next_pak, PlannedPak { tier, lane, name: None, required: true, members: std::mem::take(&mut open), dirty: true });
                next_pak += 1;
                total = 0;
            }
            open.push(path.clone());
            total += size;
        }
        if !open.is_empty() {
            paks.insert(next_pak, PlannedPak { tier, lane, name: None, required: true, members: open, dirty: true });
            next_pak += 1;
        }
    }
    Plan { next_pak, paks }
}
