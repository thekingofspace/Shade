use std::fs;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::github::{self, Fetched, Release, Repository};

pub const DEFAULT_MAX_AGE: Duration = Duration::from_secs(12 * 60 * 60);

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct CheckCache {
    repository: String,
    checked_at: u64,
    etag: Option<String>,
    release: Option<Release>,
}

fn read(path: &Path) -> CheckCache {
    fs::read(path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

fn write(path: &Path, cache: &CheckCache) {
    if let Ok(bytes) = serde_json::to_vec_pretty(cache) {
        let _ = crate::layout::write_atomic(path, &bytes);
    }
}

pub fn latest_release(cache_file: Option<&Path>, repository: &Repository, max_age: Duration, force: bool) -> Result<Release> {
    let Some(cache_file) = cache_file else {
        return github::fetch_latest(repository);
    };
    let mut cache = read(cache_file);
    if cache.repository != repository.slug {
        cache = CheckCache { repository: repository.slug.clone(), ..Default::default() };
    }
    let age = crate::layout::now().saturating_sub(cache.checked_at);
    if !force
        && age < max_age.as_secs()
        && let Some(release) = &cache.release
    {
        return Ok(release.clone());
    }
    let etag = cache.release.as_ref().and(cache.etag.as_deref());
    match github::fetch_latest_if_changed(repository, etag)? {
        Fetched::NotModified => {
            cache.checked_at = crate::layout::now();
            write(cache_file, &cache);
            cache.release.ok_or_else(|| Error::new("GitHub reported no change, but nothing was cached."))
        }
        Fetched::Release { release, etag } => {
            let cache = CheckCache { repository: repository.slug.clone(), checked_at: crate::layout::now(), etag, release: Some(release.clone()) };
            write(cache_file, &cache);
            Ok(release)
        }
    }
}
