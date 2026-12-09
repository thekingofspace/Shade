use std::collections::HashMap;
use std::fmt::Write;

use shade_core::instance::{ClassExt, PropertyKind, ServiceScope};

use crate::luau::{Event, Method};
use crate::model::{ClassInfo, GROUPS, Property, World, scope_label};
use crate::notes::{MemberNote, Notes, Section};
use crate::site::{Site, headings};

pub struct Renderer<'a> {
    pub world: &'a World,
    pub site: &'a Site,
    pub notes: &'a HashMap<&'static str, Notes>,
}

static EMPTY: Notes = Notes {
    summary: String::new(),
    intro: String::new(),
    members: Vec::new(),
    sections: Vec::new(),
    example: String::new(),
    see_also: String::new(),
};

fn cell(text: &str) -> String {
    text.split("\n\n").map(|paragraph| paragraph.split_whitespace().collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join("<br><br>").replace('|', "\\|")
}

fn code_cell(text: &str) -> String {
    format!("`{}`", text.replace('|', "\\|"))
}

fn first_paragraph(text: &str) -> &str {
    text.split("\n\n").next().unwrap_or("").trim()
}

fn first_sentence(text: &str) -> String {
    let paragraph = first_paragraph(text);
    if paragraph.starts_with("```") {
        return String::new();
    }
    let mut depth = 0i32;
    let mut code = false;
    let characters: Vec<(usize, char)> = paragraph.char_indices().collect();
    for (position, (index, character)) in characters.iter().enumerate() {
        match character {
            '`' => code = !code,
            '(' | '[' if !code => depth += 1,
            ')' | ']' if !code => depth -= 1,
            '.' if !code && depth <= 0 => {
                let next = characters.get(position + 1).map(|(_, next)| *next);
                if next.is_none_or(char::is_whitespace) {
                    return paragraph[..index + 1].to_string();
                }
            }
            _ => {}
        }
    }
    paragraph.to_string()
}

fn has_more(text: &str) -> bool {
    text.trim().contains("\n\n") || text.contains("```")
}

fn variable_name(class: &str) -> String {
    let leading = class.chars().take_while(char::is_ascii_uppercase).count();
    let lower = match leading {
        0 => 0,
        1 => 1,
        count if count == class.len() => count,
        count => count - 1,
    };
    format!("{}{}", class[..lower].to_lowercase(), &class[lower..])
}

fn placeholder(section: Section, name: &str) -> String {
    format!("@@anchor:{}:{name}@@", section.title())
}

fn resolve_placeholders(page: String) -> String {
    let mut ids: HashMap<(String, String), String> = HashMap::new();
    let mut current = String::new();
    for heading in headings(&page) {
        match heading.level {
            2 => current = heading.text.clone(),
            3 => {
                ids.entry((current.clone(), heading.text.clone())).or_insert(heading.id.clone());
            }
            _ => {}
        }
    }
    let mut out = String::with_capacity(page.len());
    let mut rest = page.as_str();
    while let Some(start) = rest.find("@@anchor:") {
        out.push_str(&rest[..start]);
        let after = &rest[start + "@@anchor:".len()..];
        let Some(end) = after.find("@@") else {
            out.push_str(&rest[start..]);
            rest = "";
            break;
        };
        let (section, name) = after[..end].split_once(':').unwrap_or(("", ""));
        let id = ids.get(&(section.to_string(), name.to_string())).cloned().unwrap_or_else(|| crate::site::slug(name));
        out.push('#');
        out.push_str(&id);
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    out
}

impl<'a> Renderer<'a> {
    fn notes_for(&self, class: &str) -> &Notes {
        self.notes.get(class).unwrap_or(&EMPTY)
    }

    pub fn class_link(&self, class: &str) -> String {
        if self.world.contains(class) { format!("[{class}]({class}.md)") } else { format!("`{class}`") }
    }

    fn type_target(&self, name: &str) -> Option<String> {
        if self.world.contains(name) {
            return Some(format!("{name}.md"));
        }
        if name == "Instance" {
            return Some(String::from("BaseInstance.md"));
        }
        if let Some(anchor) = self.site.find_in("api/datatypes.md", name) {
            return Some(anchor.link_from_classes());
        }
        self.site
            .by_text
            .get(name)
            .and_then(|anchors| anchors.iter().filter(|anchor| anchor.page.starts_with("api/") && anchor.level >= 2).min_by_key(|anchor| anchor.level))
            .map(|anchor| anchor.link_from_classes())
    }

    fn linked_type(&self, name: &str) -> String {
        match self.type_target(name) {
            Some(target) => format!("[{name}]({target})"),
            None => code_cell(name),
        }
    }

    fn luau_type(&self, ty: &str) -> String {
        let (base, optional) = match ty.strip_suffix('?') {
            Some(base) => (base, "`?`"),
            None => (ty, ""),
        };
        let simple = !base.is_empty() && base.chars().all(|character| character.is_alphanumeric() || character == '_');
        if simple && base.chars().next().is_some_and(char::is_uppercase) && let Some(target) = self.type_target(base) {
            return format!("[{base}]({target}){optional}");
        }
        code_cell(ty)
    }

    fn property_type(&self, kind: PropertyKind) -> String {
        match kind {
            PropertyKind::Bool => code_cell("boolean"),
            PropertyKind::Number => code_cell("number"),
            PropertyKind::String | PropertyKind::Uuid => code_cell("string"),
            PropertyKind::Enum(descriptor) => match self.site.find_in("api/enums.md", descriptor.name) {
                Some(anchor) => format!("[Enum.{}]({})", descriptor.name, anchor.link_from_classes()),
                None => code_cell(&format!("Enum.{}", descriptor.name)),
            },
            PropertyKind::Instance(class) => format!("{}`?`", self.linked_type(class)),
            PropertyKind::Asset(filter) => format!("{}`?` ({})", self.linked_type("AssetRef"), filter.name()),
            other => self.linked_type(other.type_name()),
        }
    }

    fn fallback_summary(&self, info: &ClassInfo) -> String {
        let parent = info.superclass().map(|superclass| superclass.name).unwrap_or("");
        if info.class.is_abstract {
            format!("Abstract base class shared by {} other classes.", self.world.classes.iter().filter(|other| other.chain.len() > info.chain.len() && other.class.inherits(info.class)).count())
        } else if info.is_service() {
            String::from("A service.")
        } else {
            format!("A kind of {parent}.")
        }
    }

    pub fn summary(&self, info: &ClassInfo) -> String {
        let notes = self.notes_for(info.name());
        if notes.summary.is_empty() { self.fallback_summary(info) } else { notes.summary.clone() }
    }

    fn facts(&self, info: &ClassInfo) -> String {
        let mut lines = Vec::new();
        let name = info.name();
        if info.chain.len() > 1 {
            let chain: Vec<String> =
                info.chain.iter().map(|class| if class.name == name { format!("**{name}**") } else { self.class_link(class.name) }).collect();
            lines.push(format!("**Inherits:** {}", chain.join(" › ")));
        } else {
            lines.push(String::from("**Inherits:** nothing. It is the root of every class."));
        }
        if info.superclass().is_none() {
            lines.push(String::from("**Inherited by:** every other class. See the [inheritance tree](index.md#inheritance-tree)."));
        } else if !info.subclasses.is_empty() {
            let links: Vec<String> = info.subclasses.iter().map(|class| self.class_link(class)).collect();
            lines.push(format!("**Inherited by:** {}", links.join(", ")));
        }
        let class = info.class;
        if class.is_abstract {
            lines.push(String::from("**Abstract:** it can't be created. It describes what the classes that inherit it share."));
        } else if info.is_service() {
            let (label, users) = scope_label(class.meta.scope);
            let place = match class.meta.scope {
                ServiceScope::Client => "Each scene tree has one.",
                ServiceScope::Server => "The server tree has one.",
                ServiceScope::Both => "Each scene tree and the server tree has one.",
                ServiceScope::Shared => "It lives in the shared tree, which is copied into the game and the server when they start.",
                ServiceScope::Studio => "It exists in Studio's edit tree and is never saved or shipped in a game.",
                ServiceScope::Custom(_) => "It lives in the Custom tree (custom.shadecustom), which is copied into the runtimes it reaches when they start.",
            };
            lines.push(format!("**Service:** get it with `game:GetService(\"{name}\")`. Services can't be created, reparented, cloned or destroyed."));
            lines.push(format!("**Scope:** {label}: {users}. {place}"));
        } else if class.creatable() {
            lines.push(format!("**Creatable:** `Instance.new(\"{name}\")`. Studio's Insert menu lists it under {}.", class.category()));
        } else {
            lines.push(format!("**Not creatable:** the engine or Studio makes it. `Instance.new(\"{name}\")` raises an error."));
        }
        let parents = class.required_parents();
        if !parents.is_empty() {
            let links: Vec<String> = parents.iter().map(|parent| self.class_link(parent)).collect();
            lines.push(format!("**Parent:** Studio's Insert menu offers it inside a {}.", links.join(" or a ")));
        }
        if class.meta.leaf {
            lines.push(String::from("**Holds no children:** Studio doesn't insert other instances into it."));
        }
        if class.hidden() {
            lines.push(String::from("**Hidden:** Studio's Explorer doesn't show it."));
        }
        if let Some(extension) = info.extension {
            lines.push(format!("**Extension:** added by the bundled `{extension}` extension."));
        }
        lines.iter().map(|line| format!("- {line}\n")).collect()
    }

    fn property_rows(&self, info: &ClassInfo, notes: &Notes, details: &mut String) -> String {
        let mut rows = String::new();
        let root = info.superclass().is_none();
        for property in &info.properties {
            let note = notes.member(Section::Properties, property.descriptor.name);
            let tags = self.property_tags(property, root);
            let row = self.property_row(property.descriptor.name, &self.property_type(property.descriptor.kind), note.and_then(|note| note.default.clone()).unwrap_or_else(|| property.default.clone()), note, &tags, details);
            rows.push_str(&row);
        }
        for field in &info.fields {
            if info.name() == "DataModel" && self.world.get(&field.name).is_some_and(ClassInfo::is_service) {
                continue;
            }
            let note = notes.member(Section::Properties, &field.name);
            let tags = vec![String::from("Luau only: not an instance property, so it isn't saved, shown in Properties or reported by `Changed`.")];
            let row = self.property_row(&field.name, &self.luau_type(&field.ty), note.and_then(|note| note.default.clone()).unwrap_or_else(|| String::from("—")), note, &tags, details);
            rows.push_str(&row);
        }
        rows
    }

    fn property_tags(&self, property: &Property, root: bool) -> Vec<String> {
        let descriptor = property.descriptor;
        let mut tags = Vec::new();
        if descriptor.read_only || descriptor.set.is_none() {
            tags.push(String::from("Read only."));
        }
        if !descriptor.serialized && !root {
            tags.push(String::from("Not saved."));
        }
        if descriptor.category == "Hidden" {
            tags.push(String::from("Hidden from Studio's Properties panel."));
        }
        if let Some(ancestor) = property.overrides {
            tags.push(format!("Overrides the property from {}.", self.class_link(ancestor)));
        }
        tags
    }

    fn property_row(&self, name: &str, ty: &str, default: String, note: Option<&MemberNote>, tags: &[String], details: &mut String) -> String {
        let body = note.map(|note| note.body.as_str()).unwrap_or("");
        let mut description = cell(first_paragraph(body));
        if has_more(body) {
            let _ = write!(details, "### {name}\n\n{body}\n\n");
            if !description.is_empty() {
                description.push(' ');
            }
            let _ = write!(description, "[More]({})", placeholder(Section::Properties, name));
        }
        let lowered = body.to_lowercase();
        let tag_text: Vec<String> = tags
            .iter()
            .filter(|tag| !lowered.contains(&tag.trim_end_matches('.').to_lowercase()))
            .map(|tag| format!("*{}*", tag.replace('|', "\\|")))
            .collect();
        if !tag_text.is_empty() {
            if !description.is_empty() {
                description.push(' ');
            }
            description.push_str(&tag_text.join(" "));
        }
        format!("| {name} | {ty} | {} | {description} |\n", default.replace('|', "\\|"))
    }

    fn method_section(&self, info: &ClassInfo, notes: &Notes) -> String {
        if info.methods.is_empty() {
            return String::new();
        }
        let mut table = String::from("## Methods\n\n| Method | Description |\n| --- | --- |\n");
        let mut details = String::new();
        for method in &info.methods {
            let note = notes.member(Section::Methods, &method.name);
            let body = note.map(|note| note.body.as_str()).unwrap_or("");
            let tags = self.method_tags(info, method, note);
            let name_cell = if body.is_empty() { method.name.clone() } else { format!("[{}]({})", method.name, placeholder(Section::Methods, &method.name)) };
            let mut description: Vec<String> = tags.iter().map(|tag| format!("*{tag}*")).collect();
            let sentence = first_sentence(body);
            if !sentence.is_empty() {
                description.push(sentence);
            }
            let _ = writeln!(table, "| {name_cell}{} | {} |", code_cell(&method.signature()), cell(&description.join(" ")));
            if !body.is_empty() {
                let _ = write!(details, "### {}\n\n```lua\n{}:{}{}\n```\n\n", method.name, info.name(), method.name, method.signature());
                if !tags.is_empty() {
                    let _ = write!(details, "{}\n\n", tags.iter().map(|tag| format!("*{tag}*")).collect::<Vec<_>>().join(" "));
                }
                let _ = write!(details, "{body}\n\n");
            }
        }
        format!("{table}\n{details}")
    }

    fn method_tags(&self, info: &ClassInfo, method: &Method, note: Option<&MemberNote>) -> Vec<String> {
        let mut tags = Vec::new();
        if method.name.ends_with("Async") || note.is_some_and(|note| note.has_tag("yields")) {
            tags.push(String::from("Yields."));
        }
        if let Some(ancestor) = info.overrides(&method.name) {
            tags.push(format!("Overrides the method from {}.", self.class_link(ancestor)));
        }
        tags
    }

    fn event_arguments(event: &Event, note: Option<&MemberNote>) -> String {
        let names = note.and_then(|note| note.params.as_ref()).filter(|names| names.len() == event.args.len());
        event
            .args
            .iter()
            .enumerate()
            .map(|(index, ty)| match names {
                Some(names) => format!("{}: {ty}", names[index]),
                None => ty.clone(),
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn event_section(&self, info: &ClassInfo, notes: &Notes) -> String {
        if info.events.is_empty() {
            return String::new();
        }
        let mut table = String::from("## Events\n\n| Event | Handler receives | Description |\n| --- | --- | --- |\n");
        let mut details = String::new();
        for event in &info.events {
            let note = notes.member(Section::Events, &event.name);
            let body = note.map(|note| note.body.as_str()).unwrap_or("");
            let arguments = Self::event_arguments(event, note);
            let receives = if arguments.is_empty() { String::from("nothing") } else { code_cell(&arguments) };
            let name_cell = if body.is_empty() { event.name.clone() } else { format!("[{}]({})", event.name, placeholder(Section::Events, &event.name)) };
            let mut description = Vec::new();
            if let Some(ancestor) = info.overrides(&event.name) {
                description.push(format!("*Overrides the event from {}.*", self.class_link(ancestor)));
            }
            let sentence = first_sentence(body);
            if !sentence.is_empty() {
                description.push(sentence);
            }
            let _ = writeln!(table, "| {name_cell} | {receives} | {} |", cell(&description.join(" ")));
            if !body.is_empty() {
                let pack = if event.args.is_empty() { String::from("()") } else { event.args.join(", ") };
                let _ = write!(details, "### {}\n\n```lua\n{}.{}: GameBindableInput<{pack}>\n```\n\n", event.name, info.name(), event.name);
                if arguments.is_empty() {
                    details.push_str("The handler receives no arguments.\n\n");
                } else {
                    let _ = write!(details, "The handler receives `{arguments}`.\n\n");
                }
                let _ = write!(details, "{body}\n\n");
            }
        }
        format!("{table}\n{details}")
    }

    fn inherited_defaults(&self, info: &ClassInfo) -> String {
        if info.inherited_defaults.is_empty() {
            return String::new();
        }
        let mut out = format!(
            "## Inherited defaults\n\nThese inherited properties start with a different value on {} than the page that declares them shows.\n\n| Property | Declared by | Default here |\n| --- | --- | --- |\n",
            info.name()
        );
        for (property, ancestor, value) in &info.inherited_defaults {
            let _ = writeln!(out, "| {property} | {} | {} |", self.class_link(ancestor), value.replace('|', "\\|"));
        }
        out.push('\n');
        out
    }

    fn example(&self, info: &ClassInfo, notes: &Notes) -> String {
        if !notes.example.is_empty() {
            return format!("## Example\n\n{}\n\n", notes.example);
        }
        let name = info.name();
        let variable = variable_name(name);
        if info.is_service() {
            return format!("## Example\n\n```lua\nlocal {variable} = game:GetService(\"{name}\")\n```\n\n");
        }
        if info.class.creatable() {
            let parent = match info.class.required_parents().first() {
                Some(_) => String::new(),
                None => format!("{variable}.Parent = workspace\n"),
            };
            if info.class.is_a("BasePart") || info.class.is_a("Model") || info.class.is_a("Folder") {
                return format!("## Example\n\n```lua\nlocal {variable} = Instance.new(\"{name}\")\n{parent}```\n\n");
            }
            return format!("## Example\n\n```lua\nlocal {variable} = Instance.new(\"{name}\")\n```\n\n");
        }
        String::new()
    }

    fn see_also(&self, info: &ClassInfo, notes: &Notes) -> String {
        let mut lines: Vec<String> = Vec::new();
        for anchor in self.site.class_sections(info.name()) {
            let text = if anchor.level == 1 { format!("{} guide", anchor.page_title) } else { format!("{} › {}", anchor.page_title, info.name()) };
            let line = format!("- [{text}]({})", anchor.link_from_classes());
            if !lines.contains(&line) {
                lines.push(line);
            }
        }
        let mut out = String::new();
        if lines.is_empty() && notes.see_also.is_empty() {
            return out;
        }
        out.push_str("## See also\n\n");
        for line in &lines {
            out.push_str(line);
            out.push('\n');
        }
        if !notes.see_also.is_empty() {
            out.push_str(&notes.see_also);
            out.push('\n');
        }
        out.push('\n');
        out
    }

    pub fn class_page(&self, info: &ClassInfo) -> String {
        let name = info.name();
        let notes = self.notes_for(name);
        let mut out = format!("# {name}\n\n{}\n\n{}\n", self.summary(info), self.facts(info));
        if !notes.intro.is_empty() {
            let _ = write!(out, "{}\n\n", notes.intro);
        }
        let has_properties = !info.properties.is_empty() || info.fields.iter().any(|field| !(name == "DataModel" && self.world.get(&field.name).is_some_and(ClassInfo::is_service)));
        let mut missing = Vec::new();
        if !has_properties {
            missing.push("properties");
        }
        if info.methods.is_empty() {
            missing.push("methods");
        }
        if info.events.is_empty() {
            missing.push("events");
        }
        if let Some(superclass) = info.superclass() {
            let _ = write!(
                out,
                "Also has everything from {}: the properties, methods and events of {} and the classes above it work on {name} too. They are listed on those pages and not repeated here.",
                self.class_link(superclass.name),
                superclass.name
            );
            if !missing.is_empty() {
                let _ = write!(out, " {name} adds no {} of its own.", join_words(&missing));
            }
            out.push_str("\n\n");
        }
        for section in notes.sections.iter().filter(|section| section.leading) {
            let _ = write!(out, "## {}\n\n{}\n\n", section.heading, section.body);
        }
        if has_properties {
            let mut details = String::new();
            let rows = self.property_rows(info, notes, &mut details);
            let _ = write!(out, "## Properties\n\n| Name | Type | Default | Description |\n| --- | --- | --- | --- |\n{rows}\n{details}");
        }
        out.push_str(&self.method_section(info, notes));
        out.push_str(&self.event_section(info, notes));
        if name == "DataModel" {
            out.push_str(&self.data_model_services());
        }
        for section in notes.sections.iter().filter(|section| !section.leading) {
            let _ = write!(out, "## {}\n\n{}\n\n", section.heading, section.body);
        }
        out.push_str(&self.inherited_defaults(info));
        out.push_str(&self.example(info, notes));
        out.push_str(&self.see_also(info, notes));
        let page = resolve_placeholders(out);
        format!("{}\n", page.trim_end())
    }

    fn data_model_services(&self) -> String {
        let services: Vec<&ClassInfo> = self.world.classes.iter().filter(|info| info.is_service() && !info.class.is_abstract).collect();
        let mut out = String::from(
            "## Services\n\nEvery service in the tree is also reachable as a field named after its class, such as `game.Workspace`, and through `game:GetService(name)`, which luau-lsp types as that service. A service's scope says which scripts can use it.\n\n| Service | Scope | Used by |\n| --- | --- | --- |\n",
        );
        for info in services {
            let (label, users) = scope_label(info.class.meta.scope);
            let _ = writeln!(out, "| {} | {label} | {} |", self.class_link(info.name()), upper_first(users));
        }
        out.push('\n');
        out
    }

    pub fn index_page(&self) -> String {
        let mut out = String::from("# Class reference\n\n");
        let _ = write!(
            out,
            "Every instance class in Shade has a page here. There are {} classes. The pages are generated from the engine's class registry and the Luau type definitions, so they always match the engine.\n\n",
            self.world.classes.len()
        );
        out.push_str("A class page lists only the members that class declares itself. Everything a class inherits is listed on the page of the class that declares it; follow the **Inherits** line at the top of each page. In type annotations, `Instance` means [BaseInstance](BaseInstance.md).\n\n");
        out.push_str("See [Generated types](../../types.md#class-reference) for how the pages are made and how to add descriptions.\n\n");
        for group in GROUPS {
            let members: Vec<&ClassInfo> = self.world.classes.iter().filter(|info| info.group == *group).collect();
            if members.is_empty() {
                continue;
            }
            let _ = write!(out, "## {group}\n\n| Class | Kind | Summary |\n| --- | --- | --- |\n");
            for info in members {
                let _ = writeln!(out, "| {} | {} | {} |", self.class_link(info.name()), info.kind(), cell(&self.summary(info)));
            }
            out.push('\n');
        }
        out.push_str("## Inheritance tree\n\n");
        for root in self.world.classes.iter().filter(|info| info.superclass().is_none()) {
            self.tree(&mut out, root, 0);
        }
        out
    }

    fn tree(&self, out: &mut String, info: &ClassInfo, depth: usize) {
        let suffix = if info.class.is_abstract { " *(abstract)*" } else { "" };
        let _ = writeln!(out, "{}- {}{suffix}", "  ".repeat(depth), self.class_link(info.name()));
        for child in &info.subclasses {
            if let Some(child) = self.world.get(child) {
                self.tree(out, child, depth + 1);
            }
        }
    }
}

fn upper_first(text: &str) -> String {
    let mut characters = text.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().chain(characters).collect(),
        None => String::new(),
    }
}

fn join_words(words: &[&str]) -> String {
    match words {
        [] => String::new(),
        [only] => only.to_string(),
        [first, second] => format!("{first} or {second}"),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}
