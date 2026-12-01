use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section {
    Properties,
    Methods,
    Events,
}

impl Section {
    pub fn title(self) -> &'static str {
        match self {
            Self::Properties => "Properties",
            Self::Methods => "Methods",
            Self::Events => "Events",
        }
    }
}

pub struct MemberNote {
    pub section: Section,
    pub name: String,
    pub params: Option<Vec<String>>,
    pub tags: Vec<String>,
    pub default: Option<String>,
    pub body: String,
}

impl MemberNote {
    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.iter().any(|existing| existing.eq_ignore_ascii_case(tag))
    }
}

#[derive(Debug, PartialEq)]
pub struct NoteSection {
    pub heading: String,
    pub body: String,
    pub leading: bool,
}

#[derive(Default)]
pub struct Notes {
    pub summary: String,
    pub intro: String,
    pub members: Vec<MemberNote>,
    pub sections: Vec<NoteSection>,
    pub example: String,
    pub see_also: String,
}

impl Notes {
    pub fn member(&self, section: Section, name: &str) -> Option<&MemberNote> {
        self.members.iter().find(|member| member.section == section && member.name == name)
    }
}

pub fn load(directory: &Path, class: &str) -> Option<Notes> {
    let text = std::fs::read_to_string(directory.join(format!("{class}.md"))).ok()?;
    Some(parse(&text))
}

enum Target {
    Intro,
    Member(usize),
    Section(usize),
    Example,
    SeeAlso,
    Ignored,
}

pub fn parse(text: &str) -> Notes {
    let mut notes = Notes::default();
    let mut intro = String::new();
    let mut section: Option<Section> = None;
    let mut target = Target::Intro;
    let mut fenced = false;
    let mut members_seen = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        }
        if !fenced && !line.trim_start().starts_with("```") {
            if let Some(heading) = line.strip_prefix("## ") {
                let heading = heading.trim();
                section = match heading {
                    "Properties" => Some(Section::Properties),
                    "Methods" => Some(Section::Methods),
                    "Events" => Some(Section::Events),
                    _ => None,
                };
                members_seen |= section.is_some();
                target = match heading {
                    _ if section.is_some() => Target::Ignored,
                    "Example" | "Examples" => Target::Example,
                    "See also" => Target::SeeAlso,
                    _ => {
                        notes.sections.push(NoteSection { heading: heading.to_string(), body: String::new(), leading: !members_seen });
                        Target::Section(notes.sections.len() - 1)
                    }
                };
                continue;
            }
            if let (Some(current), Some(heading)) = (section, line.strip_prefix("### ")) {
                notes.members.push(member_heading(current, heading.trim()));
                target = Target::Member(notes.members.len() - 1);
                continue;
            }
        }
        let buffer = match &target {
            Target::Intro => &mut intro,
            Target::Member(index) => &mut notes.members[*index].body,
            Target::Section(index) => &mut notes.sections[*index].body,
            Target::Example => &mut notes.example,
            Target::SeeAlso => &mut notes.see_also,
            Target::Ignored => continue,
        };
        buffer.push_str(line);
        buffer.push('\n');
    }
    for member in &mut notes.members {
        if member.section == Section::Properties {
            let trimmed = member.body.trim_start();
            if let Some(rest) = trimmed.strip_prefix("Default:") {
                let (first, remainder) = rest.split_once('\n').unwrap_or((rest, ""));
                member.default = Some(first.trim().to_string());
                member.body = remainder.to_string();
            }
        }
        member.body = member.body.trim().to_string();
    }
    for note_section in &mut notes.sections {
        note_section.body = note_section.body.trim().to_string();
    }
    notes.example = notes.example.trim().to_string();
    notes.see_also = notes.see_also.trim().to_string();
    let intro = intro.trim();
    let (summary, rest) = match intro.split_once("\n\n") {
        Some((summary, rest)) => (summary, rest),
        None => (intro, ""),
    };
    notes.summary = summary.lines().map(str::trim).collect::<Vec<_>>().join(" ");
    notes.intro = rest.trim().to_string();
    notes
}

fn member_heading(section: Section, heading: &str) -> MemberNote {
    let name_end = heading.find(|character: char| !(character.is_alphanumeric() || character == '_')).unwrap_or(heading.len());
    let name = heading[..name_end].to_string();
    let mut rest = heading[name_end..].trim();
    let mut params = None;
    if rest.starts_with('(')
        && let Some(close) = rest.find(')')
    {
        params = Some(rest[1..close].split(',').map(|param| param.trim().to_string()).filter(|param| !param.is_empty()).collect());
        rest = rest[close + 1..].trim();
    }
    let mut tags = Vec::new();
    if let Some(inner) = rest.strip_prefix('[').and_then(|inner| inner.split_once(']')).map(|(inner, _)| inner) {
        tags = inner.split(',').map(|tag| tag.trim().to_string()).filter(|tag| !tag.is_empty()).collect();
    }
    MemberNote { section, name, params, tags, default: None, body: String::new() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_every_part_of_a_note() {
        let notes = parse(
            "One line summary\nstill the summary.\n\nMore intro.\n\n## Usage\n\nFirst.\n\n## Properties\n\n### Size\nDefault: `4, 1, 2`\nSize in studs.\n\n## Methods\n\n### LoadAsync [yields]\nLoads it.\n\n```lua\n## not a heading\n```\n\n## Events\n\n### Touched(otherPart)\nFires.\n\n## Fonts\n\nText.\n\n## Example\n\n```lua\nprint(1)\n```\n",
        );
        assert_eq!(notes.summary, "One line summary still the summary.");
        assert_eq!(notes.intro, "More intro.");
        let size = notes.member(Section::Properties, "Size").unwrap();
        assert_eq!(size.default.as_deref(), Some("`4, 1, 2`"));
        assert_eq!(size.body, "Size in studs.");
        let load = notes.member(Section::Methods, "LoadAsync").unwrap();
        assert!(load.has_tag("yields"));
        assert!(load.body.contains("## not a heading"));
        assert_eq!(notes.member(Section::Events, "Touched").unwrap().params.as_deref(), Some(&[String::from("otherPart")][..]));
        assert_eq!(
            notes.sections,
            vec![
                NoteSection { heading: String::from("Usage"), body: String::from("First."), leading: true },
                NoteSection { heading: String::from("Fonts"), body: String::from("Text."), leading: false },
            ]
        );
        assert_eq!(notes.example, "```lua\nprint(1)\n```");
    }
}
