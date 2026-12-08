use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::platform::Platform;

pub const API: &str = "https://api.github.com";
pub const WEB: &str = "https://github.com";
pub const CHECKSUMS: &str = "SHA256SUMS";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Repository {
    pub api: String,
    pub slug: String,
    pub web: String,
}

impl Default for Repository {
    fn default() -> Self {
        Self { api: API.to_string(), slug: crate::DEFAULT_REPOSITORY.to_string(), web: WEB.to_string() }
    }
}

fn env_value(name: &str) -> Option<String> {
    std::env::var(name).ok().map(|value| value.trim().trim_end_matches('/').to_string()).filter(|value| !value.is_empty())
}

impl Repository {
    pub fn from_env() -> Self {
        let defaults = Self::default();
        Self {
            api: env_value("SHADE_UPDATE_API").unwrap_or(defaults.api),
            slug: env_value("SHADE_UPDATE_REPO").unwrap_or(defaults.slug),
            web: env_value("SHADE_UPDATE_WEB").unwrap_or(defaults.web),
        }
    }

    pub fn latest_release_url(&self) -> String {
        format!("{}/repos/{}/releases/latest", self.api, self.slug)
    }

    pub fn tag_release_url(&self, tag: &str) -> String {
        format!("{}/repos/{}/releases/tags/{tag}", self.api, self.slug)
    }

    pub fn git_url(&self) -> String {
        format!("{}/{}.git", self.web, self.slug)
    }

    pub fn tag_archive_url(&self, tag: &str) -> String {
        format!("{}/{}/archive/refs/tags/{tag}.tar.gz", self.web, self.slug)
    }

    pub fn releases_page(&self) -> String {
        format!("{}/{}/releases", self.web, self.slug)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asset {
    pub name: String,
    pub size: u64,
    pub url: String,
    #[serde(default)]
    pub digest: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    pub tag: String,
    pub version: String,
    pub name: String,
    pub notes: String,
    pub page: String,
    pub published: String,
    #[serde(default)]
    pub prerelease: bool,
    pub assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct ApiAsset {
    name: String,
    #[serde(default)]
    size: u64,
    browser_download_url: String,
    #[serde(default)]
    digest: Option<String>,
}

#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<ApiAsset>,
}

pub fn parse_release(bytes: &[u8]) -> Result<Release> {
    let api: ApiRelease = serde_json::from_slice(bytes).map_err(|error| Error::new(format!("GitHub sent a release Shade could not read: {error}")))?;
    let version = crate::version::normalize(&api.tag_name).to_string();
    Ok(Release {
        name: api.name.filter(|name| !name.trim().is_empty()).unwrap_or_else(|| format!("Shade {version}")),
        version,
        tag: api.tag_name,
        notes: api.body.unwrap_or_default(),
        page: api.html_url,
        published: api.published_at.unwrap_or_default(),
        prerelease: api.prerelease || api.draft,
        assets: api
            .assets
            .into_iter()
            .map(|asset| Asset { name: asset.name, size: asset.size, url: asset.browser_download_url, digest: asset.digest })
            .collect(),
    })
}

impl Release {
    pub fn asset(&self, name: &str) -> Option<&Asset> {
        self.assets.iter().find(|asset| asset.name == name)
    }

    pub fn archive(&self, platform: Platform) -> Option<&Asset> {
        self.asset(&platform.archive_name(&self.version)).or_else(|| {
            self.assets.iter().find(|asset| {
                asset.name.starts_with("shade-") && !asset.name.starts_with("shade-installer") && asset.name.ends_with(platform.archive_suffix())
            })
        })
    }

    pub fn checksums(&self) -> Option<&Asset> {
        self.asset(CHECKSUMS)
    }

    pub fn installer(&self, platform: Platform) -> Option<&Asset> {
        self.asset(platform.installer_asset())
    }

    pub fn sar(&self, platform: Platform) -> Option<&Asset> {
        self.asset(platform.sar_asset())
    }

    pub fn is_stable(&self) -> bool {
        !self.prerelease && crate::version::parse(&self.tag).is_some_and(|version| version.pre.is_empty())
    }

    pub fn offers_update(&self, current: &str) -> bool {
        self.is_stable() && crate::version::is_newer(&self.version, current)
    }

    pub fn published_date(&self) -> &str {
        self.published.get(..10).unwrap_or(&self.published)
    }
}

pub enum Fetched {
    Release { release: Release, etag: Option<String> },
    NotModified,
}

const ACCEPT: (&str, &str) = ("Accept", "application/vnd.github+json");
const API_VERSION: (&str, &str) = ("X-GitHub-Api-Version", "2022-11-28");

pub fn fetch_latest_if_changed(repository: &Repository, etag: Option<&str>) -> Result<Fetched> {
    let url = repository.latest_release_url();
    let mut headers = vec![ACCEPT, API_VERSION];
    if let Some(etag) = etag {
        headers.push(("If-None-Match", etag));
    }
    let mut response = crate::http::get(&url, &headers)?;
    let status = response.status().as_u16();
    if status == 304 {
        return Ok(Fetched::NotModified);
    }
    if status == 404 {
        return Err(Error::new(format!("{} has no published release yet.", repository.slug)));
    }
    if !response.status().is_success() {
        return Err(crate::http::status_error(&url, &mut response));
    }
    let etag = crate::http::header(&response, "etag");
    let bytes = response.body_mut().read_to_vec().map_err(|error| Error::new(format!("Could not read the release from GitHub: {error}")))?;
    Ok(Fetched::Release { release: parse_release(&bytes)?, etag })
}

pub fn fetch_tag(repository: &Repository, tag: &str) -> Result<Release> {
    let url = repository.tag_release_url(tag);
    let mut response = crate::http::get(&url, &[ACCEPT, API_VERSION])?;
    if response.status().as_u16() == 404 {
        return Err(Error::new(format!("{} has no {tag} release.", repository.slug)));
    }
    if !response.status().is_success() {
        return Err(crate::http::status_error(&url, &mut response));
    }
    let bytes = response.body_mut().read_to_vec().map_err(|error| Error::new(format!("Could not read the release from GitHub: {error}")))?;
    parse_release(&bytes)
}

pub fn fetch_latest(repository: &Repository) -> Result<Release> {
    match fetch_latest_if_changed(repository, None)? {
        Fetched::Release { release, .. } => Ok(release),
        Fetched::NotModified => Err(Error::new("GitHub answered 304 to an unconditional request.")),
    }
}
