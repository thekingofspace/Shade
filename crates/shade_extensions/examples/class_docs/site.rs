use std::collections::HashMap;
use std::path::Path;

pub const CLASSES_DIR: &str = "api/classes";

#[derive(Clone)]
pub struct Heading {
    pub level: usize,
    pub text: String,
    pub id: String,
}

#[derive(Clone)]
pub struct Anchor {
    pub page: String,
    pub page_title: String,
    pub level: usize,
    pub id: String,
}

#[derive(Default)]
pub struct Site {
    pub by_text: HashMap<String, Vec<Anchor>>,
}

impl Site {
    pub fn load(pages: &Path) -> Site {
        let mut site = Site::default();
        let mut files = Vec::new();
        collect_markdown(pages, pages, &mut files);
        files.sort();
        for page in files {
            if page.starts_with(&format!("{CLASSES_DIR}/")) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(pages.join(&page)) else { continue };
            let headings = headings(&text);
            let page_title = headings.iter().find(|heading| heading.level == 1).map(|heading| heading.text.clone()).unwrap_or_else(|| page.clone());
            for heading in headings {
                site.by_text.entry(heading.text.clone()).or_default().push(Anchor {
                    page: page.clone(),
                    page_title: page_title.clone(),
                    level: heading.level,
                    id: heading.id,
                });
            }
        }
        site
    }

    pub fn find_in(&self, page: &str, text: &str) -> Option<&Anchor> {
        self.by_text.get(text)?.iter().find(|anchor| anchor.page == page)
    }

    pub fn class_sections(&self, class: &str) -> Vec<&Anchor> {
        let mut found: Vec<&Anchor> = self
            .by_text
            .get(class)
            .map(|anchors| anchors.iter().filter(|anchor| !anchor.page.starts_with("dev/")).collect())
            .unwrap_or_default();
        found.sort_by_key(|anchor| (!anchor.page.starts_with("api/"), anchor.level, anchor.page.clone()));
        found
    }
}

impl Anchor {
    pub fn link_from_classes(&self) -> String {
        let path = relative_from_classes(&self.page);
        if self.level == 1 { path } else { format!("{path}#{}", self.id) }
    }
}

pub fn relative_from_classes(page: &str) -> String {
    match page.strip_prefix("api/") {
        Some(rest) => format!("../{rest}"),
        None => format!("../../{page}"),
    }
}

fn collect_markdown(root: &Path, directory: &Path, files: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(directory) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_markdown(root, &path, files);
        } else if path.extension().is_some_and(|extension| extension == "md")
            && let Ok(relative) = path.strip_prefix(root)
        {
            files.push(relative.to_string_lossy().replace('\\', "/"));
        }
    }
}

pub fn slug(text: &str) -> String {
    let lowered = text.trim().to_lowercase();
    let mut kept = String::new();
    let mut in_tag = false;
    for character in lowered.chars() {
        match character {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if in_tag => {}
            'a'..='z' | '0'..='9' | ' ' | '_' | '-' => kept.push(character),
            _ => {}
        }
    }
    let mut out = String::new();
    let mut previous_dash = false;
    for character in kept.chars() {
        let dash = character == ' ' || character == '_' || character == '-';
        if dash {
            if !previous_dash {
                out.push('-');
            }
        } else {
            out.push(character);
        }
        previous_dash = dash;
    }
    out
}

pub fn plain_text(markdown: &str) -> String {
    let mut out = String::new();
    let mut chars = markdown.chars().peekable();
    while let Some(character) = chars.next() {
        match character {
            '`' | '*' => {}
            '[' => {
                let mut label = String::new();
                for next in chars.by_ref() {
                    if next == ']' {
                        break;
                    }
                    label.push(next);
                }
                if chars.peek() == Some(&'(') {
                    for next in chars.by_ref() {
                        if next == ')' {
                            break;
                        }
                    }
                }
                out.push_str(&plain_text(&label));
            }
            _ => out.push(character),
        }
    }
    out
}

pub fn headings(markdown: &str) -> Vec<Heading> {
    let mut used: HashMap<String, usize> = HashMap::new();
    let mut found = Vec::new();
    let mut fenced = false;
    for line in markdown.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        let level = line.chars().take_while(|character| *character == '#').count();
        if !(1..=6).contains(&level) || !line[level..].starts_with(' ') {
            continue;
        }
        let text = plain_text(line[level..].trim());
        if level > 4 {
            continue;
        }
        let mut id = slug(&text);
        let count = used.entry(id.clone()).or_insert(0);
        if *count > 0 {
            id = format!("{id}-{count}");
        }
        *count += 1;
        found.push(Heading { level, text, id });
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_match_the_site() {
        assert_eq!(slug("SoundService.SoundDampeningMode"), "soundservicesounddampeningmode");
        assert_eq!(slug("Getters and setters"), "getters-and-setters");
        assert_eq!(slug("9-slice panels"), "9-slice-panels");
        let found = headings("# A\n\n## Methods\n\n```lua\n## no\n```\n\n### `Size`\n\n## Methods\n");
        let ids: Vec<&str> = found.iter().map(|heading| heading.id.as_str()).collect();
        assert_eq!(ids, ["a", "methods", "size", "methods-1"]);
    }
}
