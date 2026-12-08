use std::fmt::Write;
use std::path::Path;

use crate::enums::registry;
use crate::instance::{ClassDescriptor, PropertyKind, class_registry, creatable_classes, service_classes};

pub const TYPES_FILE: &str = "types.d.luau";
pub const DISTINCT_ITEM_ENUMS: &[&str] = &["Allocation"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TypeSection {
    Base,
    Declarations,
    ClassMembers(&'static str),
    Globals,
}

pub struct TypeFragment {
    pub section: TypeSection,
    pub order: i32,
    pub source: &'static str,
}

inventory::collect!(TypeFragment);

#[macro_export]
macro_rules! luau_types {
    ($section:expr, $order:expr, $source:expr $(,)?) => {
        $crate::inventory::submit! {
            $crate::typedefs::TypeFragment { section: $section, order: $order, source: $source }
        }
    };
}

fn fragments(section: TypeSection) -> Vec<&'static TypeFragment> {
    let mut selected: Vec<&'static TypeFragment> =
        inventory::iter::<TypeFragment>.into_iter().filter(|fragment| fragment.section == section).collect();
    selected.sort_by_key(|fragment| fragment.order);
    selected
}

fn push_fragments(out: &mut String, section: TypeSection) {
    for fragment in fragments(section) {
        out.push('\n');
        out.push_str(fragment.source.trim());
        out.push('\n');
    }
}

fn class_member_lines(class: &'static ClassDescriptor) -> Vec<String> {
    fragments(TypeSection::ClassMembers(class.name))
        .iter()
        .flat_map(|fragment| fragment.source.lines())
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

fn luau_type(kind: PropertyKind) -> String {
    match kind {
        PropertyKind::Bool => "boolean".into(),
        PropertyKind::Number => "number".into(),
        PropertyKind::String | PropertyKind::Uuid => "string".into(),
        PropertyKind::Vector3 => "Vector3".into(),
        PropertyKind::CFrame => "CFrame".into(),
        PropertyKind::Color3 => "Color3".into(),
        PropertyKind::Vector2 => "Vector2".into(),
        PropertyKind::UDim => "UDim".into(),
        PropertyKind::UDim2 => "UDim2".into(),
        PropertyKind::Rect => "Rect".into(),
        PropertyKind::ColorSequence => "ColorSequence".into(),
        PropertyKind::NumberSequence => "NumberSequence".into(),
        PropertyKind::Enum(descriptor) => format!("Enum{}", descriptor.name),
        PropertyKind::Instance(class) => format!("{class}?"),
        PropertyKind::Asset(_) => "AssetRef?".into(),
    }
}

fn class_map(name: &str, classes: &[&'static ClassDescriptor]) -> String {
    let mut out = format!("\nexport type {name} = {{\n");
    for class in classes {
        let _ = writeln!(out, "\t{0}: {0},", class.name);
    }
    out.push_str("}\n");
    out
}

fn data_model_extras() -> Vec<String> {
    let services = service_classes(|_| true);
    let mut lines: Vec<String> = services.iter().map(|class| format!("{}: {}", class.name, class.name)).collect();
    lines.push(String::from("GetService: GetServiceFunction"));
    lines
}

fn instance_library() -> String {
    String::from("declare Instance: {\n\tnew: <K>(className: keyof<CreatableMap> & K, parent: Instance?) -> index<CreatableMap, K>,\n}\n")
}

pub fn generate() -> String {
    let mut out = generate_base();
    out.push_str(&crate::custom::global_types());
    out
}

pub fn generate_base() -> String {
    let mut out = String::new();
    push_fragments(&mut out, TypeSection::Base);
    for descriptor in registry().all() {
        let _ = writeln!(out, "\ndeclare extern type Enum{} extends EnumItem with end", descriptor.name);
        let distinct = DISTINCT_ITEM_ENUMS.contains(&descriptor.name);
        if distinct {
            for item in descriptor.items {
                let _ = writeln!(out, "declare extern type Enum{0}_{1} extends Enum{0} with end", descriptor.name, item.name);
            }
        }
        let _ = writeln!(out, "declare extern type Enum{}_INTERNAL extends Enum with", descriptor.name);
        for item in descriptor.items {
            if distinct {
                let _ = writeln!(out, "\t{1}: Enum{0}_{1}", descriptor.name, item.name);
            } else {
                let _ = writeln!(out, "\t{}: Enum{}", item.name, descriptor.name);
            }
        }
        for (alias, target) in crate::enums::item_aliases(*descriptor) {
            if distinct {
                let _ = writeln!(out, "\t{alias}: Enum{}_{target}", descriptor.name);
            } else {
                let _ = writeln!(out, "\t{alias}: Enum{}", descriptor.name);
            }
        }
        out.push_str("end\n");
    }
    push_fragments(&mut out, TypeSection::Declarations);
    let mut names: Vec<&str> = class_registry().all().iter().map(|class| class.name).collect();
    names.extend(crate::custom::trait_names());
    names.sort_unstable();
    let _ = writeln!(out, "\nexport type ClassName = {}", names.iter().map(|name| format!("\"{name}\"")).collect::<Vec<_>>().join(" | "));
    out.push_str(&class_map("ServiceMap", &service_classes(|_| true)));
    out.push_str("\nexport type GetServiceFunction = <K>(self: DataModel, className: keyof<ServiceMap> & K) -> index<ServiceMap, K>\n");
    out.push_str(&class_map("CreatableMap", &creatable_classes()));
    for class in class_registry().all() {
        let header = match class.superclass {
            Some(superclass) => format!("declare extern type {} extends {} with", class.name, superclass.name),
            None => format!("declare extern type {} with", class.name),
        };
        let _ = writeln!(out, "\n{header}");
        let custom = class.meta.custom.is_some();
        for property in class.properties {
            let access = if custom && property.read_only { "read " } else { "" };
            let _ = writeln!(out, "\t{access}{}: {}", property.name, luau_type(property.kind));
        }
        let mut members = class_member_lines(class);
        if class.name == "DataModel" {
            members.extend(data_model_extras());
        }
        if custom {
            members.extend(crate::custom::member_lines(class.name));
        }
        for member in members {
            let _ = writeln!(out, "\t{member}");
        }
        out.push_str("end\n");
    }
    out.push_str(&crate::custom::class_types());
    push_fragments(&mut out, TypeSection::Globals);
    out.push_str("\ndeclare Enum: {\n");
    for descriptor in registry().all() {
        let _ = writeln!(out, "\t{0}: Enum{0}_INTERNAL,", descriptor.name);
    }
    out.push_str("}\n");
    out.push('\n');
    out.push_str(&instance_library());
    out
}

pub fn write_in_background(directory: std::path::PathBuf) {
    crate::tasks::spawn_blocking(move || {
        if let Err(error) = write_to(&directory) {
            bevy::log::warn!("could not write {}: {error}", directory.join(TYPES_FILE).display());
        }
    });
}

pub fn write_to(directory: &Path) -> std::io::Result<()> {
    let path = directory.join(TYPES_FILE);
    let contents = generate();
    if std::fs::read_to_string(&path).ok().as_deref() == Some(contents.as_str()) {
        return Ok(());
    }
    std::fs::write(path, contents)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn definitions_cover_classes_enums_and_globals() {
        let definitions = generate();
        for line in definitions.lines().map(str::trim_start).filter(|line| line.starts_with("function ") || line.starts_with("declare function ")) {
            let parameters = line.split_once('(').map(|(_, rest)| rest).unwrap_or_default();
            let parameters = parameters.split_once("):").map(|(parameters, _)| parameters).unwrap_or(parameters);
            let depth_zero: String = {
                let mut depth = 0;
                parameters.chars().filter(|character| {
                    match character {
                        '(' | '{' | '<' => depth += 1,
                        ')' | '}' | '>' => depth -= 1,
                        _ => {}
                    }
                    depth == 0
                }).collect()
            };
            for (index, _) in depth_zero.match_indices("...") {
                let before = depth_zero[..index].trim_end();
                if before.is_empty() || before.ends_with(',') {
                    assert!(depth_zero[index + 3..].starts_with(':'), "variadic parameters need `...: type` in: {line}");
                }
            }
        }
        for expected in [
            "declare extern type BaseInstance with",
            "declare extern type Camera extends BaseInstance with",
            "\tCameraType: EnumCameraType",
            "\tCurrentCamera: Camera?",
            "declare extern type Script extends BaseScript with",
            "declare extern type EnumLightingTechnology_INTERNAL extends Enum with",
            "\tRealistic: EnumLightingTechnology",
            "\tNetworkingService: NetworkingService,",
                        "export type GetServiceFunction = <K>(self: DataModel, className: keyof<ServiceMap> & K) -> index<ServiceMap, K>",
            "\tGetService: GetServiceFunction",
            "new: <K>(className: keyof<CreatableMap> & K, parent: Instance?) -> index<CreatableMap, K>",
            "declare task: {",
            "declare game: DataModel",
            "@deprecated function CreateStream(self, options: StreamOptions): NetworkStream",
            "function Host(self, port: number | string, options: HostOptions?): ServerConnection",
            "declare extern type EnumAllocation_Vector3 extends EnumAllocation with end",
            "\tVector3: EnumAllocation_Vector3",
            "declare Alloc: AllocLibrary & AllocConstructor",
            "declare function Dealloc(buffer: AllocBuffer): ()",
        ] {
            assert!(definitions.contains(expected), "missing {expected:?}");
        }
        assert!(definitions.match_indices("--").all(|(index, _)| definitions[index..].starts_with("--![")), "typedefs may only contain --![...] attributes, not comments");
    }
}
