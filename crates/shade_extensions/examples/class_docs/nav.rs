use std::path::Path;

use serde::{Deserialize, Serialize};

pub const SECTION_TITLE: &str = "Class reference";

#[derive(Serialize, Deserialize)]
struct NavPage {
    path: String,
    title: String,
    #[serde(flatten)]
    extra: serde_json::Map<String, serde_json::Value>,
}

#[derive(Serialize, Deserialize)]
struct NavGroup {
    title: String,
    pages: Vec<NavPage>,
}

#[derive(Serialize, Deserialize)]
struct NavSection {
    title: String,
    pages: Vec<NavPage>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    groups: Vec<NavGroup>,
    #[serde(flatten)]
    extra: serde_json::Map<String, serde_json::Value>,
}

fn nav_pages(pages: &[(String, String)]) -> Vec<NavPage> {
    pages.iter().map(|(path, title)| NavPage { path: path.clone(), title: title.clone(), extra: serde_json::Map::new() }).collect()
}

pub fn update(path: &Path, pages: &[(String, String)], groups: &[(String, Vec<(String, String)>)]) -> Result<bool, String> {
    let text = std::fs::read_to_string(path).map_err(|error| format!("could not read {}: {error}", path.display()))?;
    let mut sections: Vec<NavSection> = serde_json::from_str(&text).map_err(|error| format!("could not parse {}: {error}", path.display()))?;
    let section = NavSection {
        title: SECTION_TITLE.to_string(),
        pages: nav_pages(pages),
        groups: groups.iter().map(|(title, pages)| NavGroup { title: title.clone(), pages: nav_pages(pages) }).collect(),
        extra: serde_json::Map::new(),
    };
    match sections.iter().position(|existing| existing.title == SECTION_TITLE) {
        Some(index) => sections[index] = section,
        None => sections.push(section),
    }
    let mut updated = serde_json::to_string_pretty(&sections).map_err(|error| error.to_string())?;
    updated.push('\n');
    if updated == text {
        return Ok(false);
    }
    std::fs::write(path, updated).map_err(|error| format!("could not write {}: {error}", path.display()))?;
    Ok(true)
}
