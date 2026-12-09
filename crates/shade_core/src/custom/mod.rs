pub mod enums;
pub mod globals;
pub mod literal;
pub mod parse;
mod shape;

use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};

use parking_lot::{Mutex, RwLock};

pub use enums::{ENUM_EXTENSION, EnumDecl, ItemDecl};
pub use globals::{CustomGlobal, ENGINE_GLOBALS, GLOBAL_EXTENSION, create_global_files, global_names, global_template, global_types, global_unit_template};
pub use parse::{ClassDecl, ClassError, EventDecl, GlobalDecl, MethodDecl, Param, PropertyDecl, ServiceDecl, TypeDecl};
pub use shape::{CATEGORY, CustomShape, CustomState, MAX_SLOTS, Slot, Stored, extra_values, intern, placeholder, store_raw, store_serialized, track};

use crate::instance::{AssetFilter, ClassDescriptor, CustomReach, Instance, PropertyKind, ServiceScope, Variant, class_registry, is_builtin_class, set_custom_classes};
use crate::output::{OutputLevel, OutputLocation, OutputSink};
use crate::scripting::Chunk;

pub const CLASSES_DIR: &str = "classes";
pub const CLASS_EXTENSION: &str = "class";
pub const TRAIT_EXTENSION: &str = "trait";
pub const UNIT_FILE: &str = "unit.luau";
pub const ICON_FILE: &str = "icon.svg";
const MAX_DEPTH: usize = 8;
const MAX_CLASSES: usize = 2000;

pub const INSTANCE_METHODS: &[&str] = &[
    "FindFirstChild",
    "FindFirstChildOfClass",
    "FindFirstChildWhichIsA",
    "FindFirstAncestor",
    "FindFirstAncestorOfClass",
    "FindFirstAncestorWhichIsA",
    "GetChildren",
    "GetDescendants",
    "SetAttribute",
    "GetAttribute",
    "GetAttributes",
    "GetAttributeChangedSignal",
    "AddTag",
    "RemoveTag",
    "HasTag",
    "GetTags",
    "GetPropertyChangedSignal",
    "GetPropertyNames",
    "IsA",
    "IsAncestorOf",
    "IsDescendantOf",
    "GetFullName",
    "Destroy",
    "Clone",
    "ClearAllChildren",
    "WaitForChild",
    "Get",
    "Set",
    "SendUpdate",
    "Implements",
    "Expose",
    "ExposedUpdate",
    "Data",
];

const HOOK_SIGNATURES: &[(&str, &str)] = &[
    ("Constructed", ") -> ()"),
    ("Changing", ", property: string, value: any) -> any"),
    ("Changed", ", property: string, value: any, old: any) -> ()"),
    ("ChildAdded", ", child: Instance) -> ()"),
    ("ChildRemoved", ", child: Instance) -> ()"),
    ("AncestryChanged", ", child: Instance, parent: Instance?) -> ()"),
    ("AttributeChanged", ", name: string, value: any) -> ()"),
    ("Destroying", ") -> ()"),
    ("TagAdded", ", tag: string) -> ()"),
    ("TagRemoved", ", tag: string) -> ()"),
];

pub const CLASS_FIELDS: &[&str] = &[
    "Registered",
    "Constructed",
    "Data",
    "Name",
    "Super",
    "Changing",
    "Changed",
    "ChildAdded",
    "ChildRemoved",
    "AncestryChanged",
    "AttributeChanged",
    "Destroying",
    "TagAdded",
    "TagRemoved",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Diagnostic {
    pub path: String,
    pub line: u32,
    pub message: String,
    pub severity: Severity,
}

impl Diagnostic {
    pub fn error(path: &str, line: u32, message: impl Into<String>) -> Self {
        Self { path: path.to_string(), line, message: message.into(), severity: Severity::Error }
    }

    pub fn warning(path: &str, line: u32, message: impl Into<String>) -> Self {
        Self { path: path.to_string(), line, message: message.into(), severity: Severity::Warning }
    }

    pub fn text(&self) -> String {
        format!("{}:{}: {}", self.path, self.line.max(1), self.message)
    }

    pub fn report(&self, output: &OutputSink) {
        let level = match self.severity {
            Severity::Error => OutputLevel::Error,
            Severity::Warning => OutputLevel::Warning,
        };
        output.write(level, self.text(), false, Some(OutputLocation::new(&self.path, self.line.max(1), Some(&self.path))));
    }
}

#[derive(Clone, Debug)]
pub struct ClassSource {
    pub name: String,
    pub class_path: String,
    pub declaration: Result<String, String>,
    pub unit_path: String,
    pub unit: Option<Result<Vec<u8>, String>>,
    pub icon_path: Option<String>,
}

#[derive(Clone, Debug)]
pub struct EnumSource {
    pub name: String,
    pub path: String,
    pub declaration: Result<String, String>,
}

#[derive(Clone, Debug, Default)]
pub struct Sources {
    pub classes: Vec<ClassSource>,
    pub traits: Vec<ClassSource>,
    pub enums: Vec<EnumSource>,
    pub globals: Vec<ClassSource>,
}

impl From<Vec<ClassSource>> for Sources {
    fn from(classes: Vec<ClassSource>) -> Self {
        Self { classes, ..Self::default() }
    }
}

#[derive(Debug)]
pub struct CustomEnum {
    pub name: &'static str,
    pub descriptor: &'static crate::enums::EnumDescriptor,
    pub path: String,
    pub line: u32,
}

#[derive(Clone, Debug)]
pub struct PropertyInfo {
    pub name: &'static str,
    pub kind: PropertyKind,
    pub read_only: bool,
    pub type_text: String,
    pub line: u32,
    pub range: Option<(f64, f64)>,
    pub origin: Option<&'static str>,
}

#[derive(Clone, Debug)]
pub struct MethodInfo {
    pub name: &'static str,
    pub params: Vec<Param>,
    pub returns: Option<String>,
    pub line: u32,
    pub origin: Option<&'static str>,
}

#[derive(Clone, Debug)]
pub struct EventInfo {
    pub name: &'static str,
    pub params: Vec<Param>,
    pub line: u32,
}

pub struct CustomClass {
    pub name: &'static str,
    pub parent: Option<&'static str>,
    pub descriptor: &'static ClassDescriptor,
    pub behaviour: bool,
    pub service: Option<ServiceScope>,
    pub service_line: Option<u32>,
    pub internal: bool,
    pub traits: Vec<&'static str>,
    pub line: u32,
    pub properties: Vec<PropertyInfo>,
    pub methods: Vec<MethodInfo>,
    pub events: Vec<EventInfo>,
    pub class_path: String,
    pub unit_path: String,
    pub unit: Option<Chunk>,
    pub icon_path: Option<String>,
}

impl CustomClass {
    pub fn method(&self, name: &str) -> Option<&MethodInfo> {
        self.methods.iter().find(|method| method.name == name)
    }

    pub fn event(&self, name: &str) -> Option<&EventInfo> {
        self.events.iter().find(|event| event.name == name)
    }
}

pub struct CustomTrait {
    pub name: &'static str,
    pub requires: Vec<&'static str>,
    pub all: Vec<&'static str>,
    pub properties: Vec<PropertyInfo>,
    pub own: Vec<shape::OwnProperty>,
    pub methods: Vec<MethodInfo>,
    pub events: Vec<EventInfo>,
    pub path: String,
    pub line: u32,
    pub unit_path: String,
    pub unit: Option<Chunk>,
}

impl CustomTrait {
    fn member_names(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.properties.iter().map(|property| property.name).chain(self.methods.iter().map(|method| method.name)).chain(self.events.iter().map(|event| event.name))
    }
}

impl std::fmt::Debug for CustomTrait {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "CustomTrait({})", self.name)
    }
}

impl std::fmt::Debug for CustomClass {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "CustomClass({})", self.name)
    }
}

#[derive(Default)]
pub struct ClassSet {
    pub classes: Vec<Arc<CustomClass>>,
    pub traits: Vec<Arc<CustomTrait>>,
    pub enums: Vec<Arc<CustomEnum>>,
    pub globals: Vec<Arc<CustomGlobal>>,
    pub generation: u64,
    by_name: HashMap<&'static str, usize>,
}

impl ClassSet {
    fn new(built: Built, generation: u64) -> Self {
        let by_name = built.classes.iter().enumerate().map(|(index, class)| (class.name, index)).collect();
        Self { classes: built.classes, traits: built.traits, enums: built.enums, globals: built.globals, generation, by_name }
    }

    pub fn get_global(&self, name: &str) -> Option<&Arc<CustomGlobal>> {
        self.globals.iter().find(|global| global.name == name)
    }

    pub fn get_trait(&self, name: &str) -> Option<&Arc<CustomTrait>> {
        self.traits.iter().find(|custom| custom.name == name)
    }

    pub fn get_enum(&self, name: &str) -> Option<&Arc<CustomEnum>> {
        self.enums.iter().find(|custom| custom.name == name)
    }

    pub fn get(&self, name: &str) -> Option<&Arc<CustomClass>> {
        self.by_name.get(name).and_then(|index| self.classes.get(*index))
    }

    pub fn chain(&self, name: &str) -> Vec<Arc<CustomClass>> {
        let mut chain = Vec::new();
        let mut current = self.get(name);
        while let Some(class) = current {
            if chain.len() > self.classes.len() {
                break;
            }
            chain.push(class.clone());
            current = class.parent.and_then(|parent| self.get(parent));
        }
        chain
    }
}

#[derive(Default)]
pub struct Built {
    pub classes: Vec<Arc<CustomClass>>,
    pub traits: Vec<Arc<CustomTrait>>,
    pub enums: Vec<Arc<CustomEnum>>,
    pub globals: Vec<Arc<CustomGlobal>>,
    pub diagnostics: Vec<Diagnostic>,
}

static CURRENT: LazyLock<RwLock<Arc<ClassSet>>> = LazyLock::new(|| RwLock::new(Arc::new(ClassSet::default())));
static GENERATION: AtomicU64 = AtomicU64::new(0);
static INSTALLING: Mutex<()> = Mutex::new(());

const MAX_PENDING: usize = 1000;

static PENDING: Mutex<Vec<Diagnostic>> = Mutex::new(Vec::new());
static REPORTED: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

pub fn report(diagnostic: Diagnostic) {
    let mut pending = PENDING.lock();
    if pending.len() < MAX_PENDING {
        pending.push(diagnostic);
    }
}

pub fn report_once(key: String, diagnostic: Diagnostic) {
    if REPORTED.lock().insert(key) {
        report(diagnostic);
    }
}

pub fn take_pending() -> Vec<Diagnostic> {
    std::mem::take(&mut *PENDING.lock())
}

pub fn report_pending(output: &OutputSink) {
    let pending = take_pending();
    for diagnostic in pending {
        diagnostic.report(output);
    }
}

static RULES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn rules_active() -> bool {
    RULES.load(Ordering::Acquire)
}

fn join_names(names: &[&str], last: &str) -> String {
    let shown: Vec<&str> = names.iter().map(|name| if *name == "BaseInstance" { "Instance" } else { name }).collect();
    match shown.as_slice() {
        [] => String::new(),
        [only] => only.to_string(),
        [rest @ .., final_name] => format!("{} {last} {final_name}", rest.join(", ")),
    }
}

pub fn class_is_a(class: &'static ClassDescriptor, name: &str) -> bool {
    class.is_a(name) || class.meta.custom.is_some_and(|shape| shape.traits.contains(&name))
}

fn descendants_rule(ancestor: &Instance, candidate_class: &'static ClassDescriptor) -> Result<(), String> {
    let Some(shape) = ancestor.class().meta.custom else {
        return Ok(());
    };
    for list in &shape.rules.descendants {
        if !list.iter().any(|name| class_is_a(candidate_class, name)) {
            return Err(format!("{} only accepts {} descendants, not {}", ancestor.class_name(), join_names(list, "and"), candidate_class.name));
        }
    }
    Ok(())
}

pub fn check_parent_class(child: &'static ClassDescriptor, parent: &Instance) -> Result<(), String> {
    if let Some(shape) = child.meta.custom {
        for list in &shape.rules.parents {
            if !list.iter().any(|name| parent.is_a(name)) {
                return Err(format!("{} can only be parented to {}", child.name, join_names(list, "or")));
            }
        }
    }
    if let Some(shape) = parent.class().meta.custom {
        for list in &shape.rules.children {
            if !list.iter().any(|name| class_is_a(child, name)) {
                return Err(format!("{} only accepts {} children", parent.class_name(), join_names(list, "and")));
            }
        }
    }
    for ancestor in std::iter::once(parent.clone()).chain(parent.ancestors()) {
        descendants_rule(&ancestor, child)?;
    }
    Ok(())
}

pub fn check_move(child: &Instance, parent: &Instance) -> Result<(), String> {
    check_parent_class(child.class(), parent)?;
    let guarded: Vec<Instance> = std::iter::once(parent.clone())
        .chain(parent.ancestors())
        .filter(|ancestor| ancestor.class().meta.custom.is_some_and(|shape| !shape.rules.descendants.is_empty()))
        .collect();
    if guarded.is_empty() {
        return Ok(());
    }
    for descendant in child.descendants() {
        for ancestor in &guarded {
            descendants_rule(ancestor, descendant.class())?;
        }
    }
    Ok(())
}

const MAX_RULE_WARNINGS: usize = 50;

pub fn report_hierarchy(root: &Instance) {
    if !rules_active() {
        return;
    }
    let mut reported = 0;
    for instance in root.descendants() {
        let Some(parent) = instance.parent() else {
            continue;
        };
        if let Err(message) = check_parent_class(instance.class(), &parent) {
            if reported < MAX_RULE_WARNINGS {
                let (path, line) = find(instance.class_name()).map(|class| (class.class_path.clone(), class.line)).unwrap_or_else(|| (String::from(CLASSES_DIR), 1));
                report(Diagnostic::warning(&path, line, format!("{} breaks a hierarchy rule and was loaded anyway: {message}", instance.full_name())));
            }
            reported += 1;
        }
    }
    if reported > MAX_RULE_WARNINGS {
        report(Diagnostic::warning(CLASSES_DIR, 1, format!("{} more instances break hierarchy rules", reported - MAX_RULE_WARNINGS)));
    }
}

pub fn property_range(instance: &Instance, property: &str) -> Option<(f64, f64)> {
    instance.class().meta.custom?.slot(property)?.range
}

static HOOKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn note_hooks() {
    HOOKED.store(true, Ordering::Release);
}

pub fn hooks_active() -> bool {
    HOOKED.load(Ordering::Acquire)
}

pub fn current() -> Arc<ClassSet> {
    CURRENT.read().clone()
}

pub fn generation() -> u64 {
    GENERATION.load(Ordering::Acquire)
}

pub fn find(name: &str) -> Option<Arc<CustomClass>> {
    current().get(name).cloned()
}

pub fn service_locked_reason(instance: &Instance) -> Option<String> {
    let shape = instance.class().meta.custom.filter(|shape| shape.service.is_some() && !shape.placeholder)?;
    let path = find(shape.name).map(|class| class.class_path.clone()).unwrap_or_else(|| format!("{}.{CLASS_EXTENSION}", shape.name));
    Some(format!("{} is the service {path} declares, so it can't be renamed or deleted by hand; change or delete the class file instead", instance.name()))
}

pub fn behaviour_allowed(instance: &Instance) -> bool {
    instance.class().meta.custom.is_none_or(|shape| shape.behaviour)
}

pub enum Member {
    Method(&'static str),
    Event(&'static str),
}

pub fn member(class_name: &str, key: &str) -> Option<Member> {
    let set = current();
    let mut current = set.get(class_name);
    let mut depth = 0;
    while let Some(class) = current {
        if let Some(method) = class.method(key) {
            return Some(Member::Method(method.name));
        }
        if let Some(event) = class.event(key) {
            return Some(Member::Event(event.name));
        }
        depth += 1;
        if depth > set.classes.len() {
            break;
        }
        current = class.parent.and_then(|parent| set.get(parent));
    }
    None
}

pub fn method_declaration(class_name: &str, key: &str) -> Option<(Arc<CustomClass>, u32)> {
    current().chain(class_name).into_iter().find_map(|class| class.method(key).map(|method| method.line).map(|line| (class.clone(), line)))
}

fn class_file_name(file: &str) -> Option<&str> {
    file.strip_suffix(&format!(".{CLASS_EXTENSION}")).filter(|stem| !stem.is_empty())
}

fn enum_file_name(file: &str) -> Option<&str> {
    file.strip_suffix(&format!(".{ENUM_EXTENSION}")).filter(|stem| !stem.is_empty())
}

fn trait_file_name(file: &str) -> Option<&str> {
    file.strip_suffix(&format!(".{TRAIT_EXTENSION}")).filter(|stem| !stem.is_empty())
}

fn global_file_name(file: &str) -> Option<&str> {
    file.strip_suffix(&format!(".{GLOBAL_EXTENSION}")).filter(|stem| !stem.is_empty())
}

fn source_file_name(file: &str) -> bool {
    class_file_name(file).is_some() || enum_file_name(file).is_some() || trait_file_name(file).is_some() || global_file_name(file).is_some()
}

fn declaration_stem(path: &str) -> &str {
    [CLASS_EXTENSION, TRAIT_EXTENSION, GLOBAL_EXTENSION].iter().find_map(|extension| path.strip_suffix(&format!(".{extension}"))).unwrap_or(path)
}

fn unit_path_for(class_path: &str) -> String {
    format!("{}/{UNIT_FILE}", declaration_stem(class_path))
}

fn icon_path_for(class_path: &str) -> String {
    format!("{}/{ICON_FILE}", declaration_stem(class_path))
}

fn class_roots(root: &Path) -> Vec<(std::path::PathBuf, String)> {
    let mut roots = vec![(root.join(CLASSES_DIR), String::from(CLASSES_DIR))];
    let mut crates: Vec<String> = std::fs::read_dir(root.join(crate::project::EXTENSIONS_DIR))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().join(CLASSES_DIR).is_dir())
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .filter(|name| !name.starts_with('.'))
        .collect();
    crates.sort();
    for name in crates {
        let relative = format!("{}/{name}/{CLASSES_DIR}", crate::project::EXTENSIONS_DIR);
        roots.push((root.join(&relative), relative));
    }
    roots
}

fn class_files_on_disk(root: &Path) -> Vec<String> {
    let mut files = Vec::new();
    let mut stack: Vec<(std::path::PathBuf, String, usize)> = class_roots(root).into_iter().map(|(path, relative)| (path, relative, 0usize)).collect();
    while let Some((directory, relative, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            let path = entry.path();
            let child = format!("{relative}/{name}");
            if path.is_dir() {
                if depth + 1 < MAX_DEPTH {
                    stack.push((path, child, depth + 1));
                }
            } else if source_file_name(&name) {
                files.push(child);
            }
            if files.len() >= MAX_CLASSES {
                break;
            }
        }
    }
    files.sort();
    files
}

fn in_class_root(file: &str) -> bool {
    let parts: Vec<&str> = file.split('/').collect();
    match parts.as_slice() {
        [first, .., _] if *first == CLASSES_DIR => true,
        [first, _, classes, .., _] if *first == crate::project::EXTENSIONS_DIR && *classes == CLASSES_DIR => true,
        _ => false,
    }
}

pub fn class_files(root: &Path) -> Vec<String> {
    match crate::pack::files_under(root) {
        Some(packed) => {
            let mut files: Vec<String> = packed.into_iter().filter(|file| in_class_root(file) && file.rsplit('/').next().is_some_and(source_file_name)).collect();
            files.sort();
            files
        }
        None => class_files_on_disk(root),
    }
}

pub fn read_sources(root: &Path) -> Sources {
    let files = class_files(root);
    let enums = files
        .iter()
        .filter_map(|path| path.rsplit('/').next().and_then(enum_file_name).map(|name| (name.to_string(), path.clone())))
        .map(|(name, path)| EnumSource { declaration: crate::pack::read_to_string(&root.join(&path)).map_err(|error| error.to_string()), name, path })
        .collect();
    let declaration = |class_path: String| {
            let file = class_path.rsplit('/').next().unwrap_or_default();
            let name = class_file_name(file).or_else(|| trait_file_name(file)).or_else(|| global_file_name(file)).unwrap_or_default().to_string();
            let declaration = crate::pack::read_to_string(&root.join(&class_path)).map_err(|error| error.to_string());
            let unit_path = unit_path_for(&class_path);
            let unit_file = root.join(&unit_path);
            let unit = crate::pack::exists(&unit_file).then(|| crate::pack::read(&unit_file).map_err(|error| error.to_string()));
            let icon = icon_path_for(&class_path);
            let icon_path = (!crate::pack::is_packed(&root.join(&icon)) && root.join(&icon).is_file()).then_some(icon);
            ClassSource { name, class_path, declaration, unit_path, unit, icon_path }
        };
    let classes = files.iter().filter(|path| path.rsplit('/').next().and_then(class_file_name).is_some()).cloned().map(declaration).collect();
    let traits = files.iter().filter(|path| path.rsplit('/').next().and_then(trait_file_name).is_some()).cloned().map(declaration).collect();
    let globals = files.iter().filter(|path| path.rsplit('/').next().and_then(global_file_name).is_some()).cloned().map(declaration).collect();
    Sources { classes, traits, enums, globals }
}

pub fn fingerprint(root: &Path) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for class_path in class_files_on_disk(root) {
        class_path.hash(&mut hasher);
        for path in [class_path.clone(), unit_path_for(&class_path), icon_path_for(&class_path)] {
            if let Ok(metadata) = std::fs::metadata(root.join(&path)) {
                metadata.len().hash(&mut hasher);
                metadata.modified().ok().hash(&mut hasher);
            } else {
                0u8.hash(&mut hasher);
            }
        }
    }
    hasher.finish()
}

fn error_line(message: &str) -> (u32, String) {
    let mut search = 0;
    while let Some(found) = message[search..].find(':') {
        let colon = search + found;
        let rest = message[colon + 1..].trim_start();
        let digits = rest.chars().take_while(char::is_ascii_digit).count();
        if digits > 0 && rest[digits..].starts_with(':') {
            let line = rest[..digits].parse().unwrap_or(1);
            return (line, rest[digits + 1..].trim().to_string());
        }
        search = colon + 1;
    }
    (1, message.trim().to_string())
}

fn compile_unit(bytes: &[u8]) -> Result<Chunk, String> {
    if let Some(bytecode) = bytes.strip_prefix(crate::scripting::BYTECODE_MAGIC) {
        return Ok(Chunk::from(bytecode.to_vec()));
    }
    crate::scripting::luau_compiler().compile(bytes).map(Chunk::from).map_err(|error| crate::scripting::scheduler::error_message(&error))
}

fn value_kind(name: &str) -> Option<PropertyKind> {
    Some(match name {
        "number" => PropertyKind::Number,
        "string" => PropertyKind::String,
        "boolean" | "bool" => PropertyKind::Bool,
        "Vector3" => PropertyKind::Vector3,
        "Vector2" => PropertyKind::Vector2,
        "CFrame" => PropertyKind::CFrame,
        "Color3" => PropertyKind::Color3,
        "UDim" => PropertyKind::UDim,
        "UDim2" => PropertyKind::UDim2,
        "Rect" => PropertyKind::Rect,
        "ColorSequence" => PropertyKind::ColorSequence,
        "NumberSequence" => PropertyKind::NumberSequence,
        _ => return None,
    })
}

fn asset_filter(name: &str) -> Option<AssetFilter> {
    Some(match name {
        "Image" => AssetFilter::Image,
        "Mesh" => AssetFilter::Mesh,
        "Shader" => AssetFilter::Shader,
        "Animation" => AssetFilter::Animation,
        "Audio" => AssetFilter::Audio,
        "SoundGraph" => AssetFilter::SoundGraph,
        "TerrainGraph" => AssetFilter::TerrainGraph,
        "Font" => AssetFilter::Font,
        "Video" => AssetFilter::Video,
        "Any" => AssetFilter::Any,
        _ => return None,
    })
}

fn default_value(kind: PropertyKind) -> Variant {
    match kind {
        PropertyKind::Bool => Variant::Bool(false),
        PropertyKind::Number => Variant::Number(0.0),
        PropertyKind::String | PropertyKind::Asset(_) => Variant::String(String::new()),
        PropertyKind::Vector3 => Variant::Vector3(crate::datatypes::Vector3::ZERO),
        PropertyKind::CFrame => Variant::CFrame(crate::datatypes::CFrame::IDENTITY),
        PropertyKind::Color3 => Variant::Color3(crate::datatypes::Color3::BLACK),
        PropertyKind::Vector2 => Variant::Vector2(crate::datatypes::Vector2::ZERO),
        PropertyKind::UDim => Variant::UDim(crate::datatypes::UDim::ZERO),
        PropertyKind::UDim2 => Variant::UDim2(crate::datatypes::UDim2::ZERO),
        PropertyKind::Rect => Variant::Rect(crate::datatypes::Rect::ZERO),
        PropertyKind::ColorSequence => Variant::ColorSequence(crate::datatypes::ColorSequence::default()),
        PropertyKind::NumberSequence => Variant::NumberSequence(crate::datatypes::NumberSequence::default()),
        PropertyKind::Enum(descriptor) => descriptor.items.first().and_then(|item| descriptor.item_by_name(item.name)).map(Variant::Enum).unwrap_or(Variant::Nil),
        PropertyKind::Instance(_) => Variant::Instance(None),
        PropertyKind::Uuid => Variant::Nil,
    }
}

fn luau_param_types(params: &[Param]) -> String {
    let types: Vec<String> = params.iter().map(|param| if param.is_variadic() { format!("...{}", param.ty) } else { param.ty.clone() }).collect();
    if types.is_empty() { String::from("()") } else { types.join(", ") }
}

fn luau_params(params: &[Param]) -> String {
    params.iter().map(|param| format!("{}: {}", param.name, param.ty)).collect::<Vec<_>>().join(", ")
}

fn instance_members() -> HashSet<&'static str> {
    let mut names: HashSet<&'static str> = crate::instance::classes::BASE_INSTANCE.properties.iter().map(|property| property.name).collect();
    names.extend(crate::instance::InstanceSignals::NAMES);
    names.extend(INSTANCE_METHODS.iter().copied());
    names
}

struct Parsed {
    decl: ClassDecl,
    source: ClassSource,
}

type EnumLookup<'a> = &'a dyn Fn(&str) -> Option<&'static crate::enums::EnumDescriptor>;

fn resolve_kind(ty: &TypeDecl, declared: &HashSet<String>, enums: EnumLookup) -> Result<PropertyKind, String> {
    match ty {
        TypeDecl::Enum(name) => enums(name).map(PropertyKind::Enum).ok_or_else(|| format!("Enum.{name} is not an enum; add classes/{name}.{ENUM_EXTENSION} or use a built-in enum")),
        TypeDecl::Asset(None) => Ok(PropertyKind::Asset(AssetFilter::Any)),
        TypeDecl::Asset(Some(filter)) => asset_filter(filter)
            .map(PropertyKind::Asset)
            .ok_or_else(|| format!("AssetRef<{filter}> is not an asset kind; use Image, Mesh, Shader, Animation, Audio, SoundGraph, Font or Any")),
        TypeDecl::Named { name, optional } => {
            if let Some(kind) = value_kind(name) {
                if *optional {
                    return Err(format!("{name} properties can't be nil; remove the `?` (only instance properties are optional)"));
                }
                return Ok(kind);
            }
            if name == "Instance" || name == "BaseInstance" {
                return Ok(PropertyKind::Instance("BaseInstance"));
            }
            if declared.contains(name) || (is_builtin_class(name) && class_registry().get(name).is_some()) {
                return Ok(PropertyKind::Instance(intern(name)));
            }
            Err(format!("unknown type \"{name}\"; expected a value type (number, string, boolean, Vector3, Vector2, CFrame, Color3, UDim, UDim2, Rect, ColorSequence, NumberSequence), Enum.Name, AssetRef or a class name"))
        }
    }
}

fn type_text(ty: &TypeDecl, kind: PropertyKind) -> String {
    match (ty, kind) {
        (_, PropertyKind::Instance(class)) => {
            let class = if class == "BaseInstance" { "Instance" } else { class };
            format!("{class}?")
        }
        (_, PropertyKind::Enum(descriptor)) => format!("Enum{}", descriptor.name),
        (_, PropertyKind::Asset(_)) => String::from("AssetRef?"),
        (_, PropertyKind::Bool) => String::from("boolean"),
        (TypeDecl::Named { name, .. }, _) => name.clone(),
        (other, _) => other.text(),
    }
}

fn build_enums(sources: Vec<EnumSource>, diagnostics: &mut Vec<Diagnostic>) -> Vec<Arc<CustomEnum>> {
    let mut built: Vec<Arc<CustomEnum>> = Vec::new();
    for source in sources {
        let text = match &source.declaration {
            Ok(text) => text,
            Err(error) => {
                diagnostics.push(Diagnostic::error(&source.path, 1, format!("could not read the enum: {error}")));
                continue;
            }
        };
        let decl = match enums::parse(text) {
            Ok(decl) => decl,
            Err(errors) => {
                diagnostics.extend(errors.into_iter().map(|error| Diagnostic::error(&source.path, error.line, error.message)));
                continue;
            }
        };
        if decl.name != source.name {
            diagnostics.push(Diagnostic::error(&source.path, decl.line, format!("this file declares enum {}, but its name says {}; the enum name must match the file name", decl.name, source.name)));
            continue;
        }
        if crate::enums::is_builtin_enum(&decl.name) {
            diagnostics.push(Diagnostic::error(&source.path, decl.line, format!("Enum.{} is a built-in enum; pick another name", decl.name)));
            continue;
        }
        if let Some(existing) = built.iter().find(|other| other.name == decl.name) {
            diagnostics.push(Diagnostic::error(&source.path, decl.line, format!("enum {} is already declared in {}", decl.name, existing.path)));
            continue;
        }
        let descriptor = enums::descriptor(&decl);
        built.push(Arc::new(CustomEnum { name: descriptor.name, descriptor, path: source.path.clone(), line: decl.line }));
    }
    built
}

fn parse_sources(sources: Vec<ClassSource>, kind: parse::DeclKind, diagnostics: &mut Vec<Diagnostic>) -> Vec<Parsed> {
    let word = kind.keyword();
    let mut parsed: Vec<Parsed> = Vec::new();
    for source in sources {
        let text = match &source.declaration {
            Ok(text) => text,
            Err(error) => {
                diagnostics.push(Diagnostic::error(&source.class_path, 1, format!("could not read the {word}: {error}")));
                continue;
            }
        };
        let result = match kind {
            parse::DeclKind::Class => parse::parse(text),
            parse::DeclKind::Trait => parse::parse_trait(text),
        };
        match result {
            Ok(decl) => {
                if decl.name != source.name {
                    diagnostics.push(Diagnostic::error(&source.class_path, decl.line, format!("this file declares {word} {}, but its name says {}; the {word} name must match the file name", decl.name, source.name)));
                    continue;
                }
                if let Some(existing) = parsed.iter().find(|other| other.decl.name == decl.name) {
                    diagnostics.push(Diagnostic::error(&source.class_path, decl.line, format!("{word} {} is already declared in {}", decl.name, existing.source.class_path)));
                    continue;
                }
                if is_builtin_class(&decl.name) {
                    diagnostics.push(Diagnostic::error(&source.class_path, decl.line, format!("{} is a built-in class; pick another name", decl.name)));
                    continue;
                }
                parsed.push(Parsed { decl, source });
            }
            Err(errors) => {
                for error in errors {
                    diagnostics.push(Diagnostic::error(&source.class_path, error.line, error.message));
                }
            }
        }
    }
    parsed
}

fn format_number(value: f64) -> String {
    if value == f64::INFINITY {
        String::from("math.huge")
    } else if value == f64::NEG_INFINITY {
        String::from("-math.huge")
    } else {
        value.to_string()
    }
}

fn resolve_property(property: &PropertyDecl, category: &'static str, origin: Option<&'static str>, path: &str, declared: &HashSet<String>, enum_lookup: EnumLookup) -> Result<(PropertyInfo, shape::OwnProperty), Diagnostic> {
    let error = |message: String| Diagnostic::error(path, property.line, message);
    let kind = resolve_kind(&property.ty, declared, enum_lookup).map_err(|message| error(format!("property {}: {message}", property.name)))?;
    let mut default = match &property.default {
        None => default_value(kind),
        Some(text) if matches!(kind, PropertyKind::Enum(_)) && parse::is_identifier(text) && !matches!(text.as_str(), "true" | "false" | "nil") => {
            let PropertyKind::Enum(descriptor) = kind else {
                return Err(error(format!("property {} default: {text} is not an enum item", property.name)));
            };
            descriptor
                .item_by_name(text)
                .map(Variant::Enum)
                .ok_or_else(|| error(format!("property {} default: {text} is not a valid member of Enum.{}", property.name, descriptor.name)))?
        }
        Some(text) => match literal::parse_with(text, enum_lookup) {
            Ok(Variant::Nil) if matches!(kind, PropertyKind::Instance(_)) => Variant::Instance(None),
            Ok(_) if matches!(kind, PropertyKind::Instance(_)) => return Err(error(format!("property {}: instance properties can only default to nil", property.name))),
            Ok(value) => value.coerce(kind).map_err(|message| error(format!("property {} default: {message}", property.name)))?,
            Err(message) => return Err(error(format!("property {} default: {message}", property.name))),
        },
    };
    let range = match (property.min, property.max) {
        (None, None) => None,
        (min, max) => {
            if !matches!(kind, PropertyKind::Number) {
                return Err(error(format!("property {}: min and max only work on number properties", property.name)));
            }
            let (low, high) = (min.unwrap_or(f64::NEG_INFINITY), max.unwrap_or(f64::INFINITY));
            if let Variant::Number(number) = default {
                if property.default.is_some() && !(low..=high).contains(&number) {
                    return Err(error(format!("property {} default {} is outside its range (min {} max {})", property.name, format_number(number), format_number(low), format_number(high))));
                }
                default = Variant::Number(number.clamp(low, high));
            }
            Some((low, high))
        }
    };
    let name = intern(&property.name);
    let info = PropertyInfo { name, kind, read_only: property.read_only, type_text: type_text(&property.ty, kind), line: property.line, range, origin };
    Ok((info, shape::OwnProperty { name, kind, default, category, range, read_only: property.read_only }))
}

fn compile_unit_source(source: &ClassSource, diagnostics: &mut Vec<Diagnostic>) -> Option<Chunk> {
    match &source.unit {
        None => None,
        Some(Err(error)) => {
            diagnostics.push(Diagnostic::error(&source.unit_path, 1, format!("could not read the unit: {error}")));
            None
        }
        Some(Ok(bytes)) => match compile_unit(bytes) {
            Ok(chunk) => Some(chunk),
            Err(message) => {
                let (line, message) = error_line(&message);
                diagnostics.push(Diagnostic::error(&source.unit_path, line, message));
                None
            }
        },
    }
}

fn topological(parsed: &[Parsed], links: impl Fn(&ClassDecl) -> Vec<String>, failed: &HashSet<usize>) -> Vec<usize> {
    let index: HashMap<&str, usize> = parsed.iter().enumerate().map(|(position, entry)| (entry.decl.name.as_str(), position)).collect();
    let mut order: Vec<usize> = Vec::new();
    let mut placed: HashSet<usize> = HashSet::new();
    loop {
        let before = order.len();
        for (position, entry) in parsed.iter().enumerate() {
            if placed.contains(&position) || failed.contains(&position) {
                continue;
            }
            if links(&entry.decl).iter().all(|link| index.get(link.as_str()).is_some_and(|link| placed.contains(link))) {
                placed.insert(position);
                order.push(position);
            }
        }
        if order.len() == before {
            break;
        }
    }
    order
}

fn find_cycle(start: &str, links: &dyn Fn(&str) -> Vec<String>) -> Option<Vec<String>> {
    let mut stack: Vec<(String, Vec<String>)> = vec![(start.to_string(), vec![start.to_string()])];
    let mut visited: HashSet<String> = HashSet::new();
    while let Some((current, path)) = stack.pop() {
        for next in links(&current) {
            if next == start {
                let mut cycle = path.clone();
                cycle.push(next);
                return Some(cycle);
            }
            if visited.insert(next.clone()) {
                let mut extended = path.clone();
                extended.push(next.clone());
                stack.push((next, extended));
            }
        }
    }
    None
}

fn reserved_member(name: &str, what: &str, path: &str, line: u32, members: &HashSet<&'static str>) -> Result<(), Diagnostic> {
    if members.contains(name) {
        return Err(Diagnostic::error(path, line, format!("{name} is already a member of every Instance; pick another {what} name")));
    }
    if what == "method" && CLASS_FIELDS.contains(&name) {
        return Err(Diagnostic::error(path, line, format!("{name} is reserved on the class table; pick another method name")));
    }
    Ok(())
}

fn build_traits(parsed: Vec<Parsed>, class_names: &HashSet<String>, declared: &HashSet<String>, enum_lookup: EnumLookup, diagnostics: &mut Vec<Diagnostic>) -> Vec<Arc<CustomTrait>> {
    let names: HashSet<String> = parsed.iter().map(|entry| entry.decl.name.clone()).collect();
    let mut failed: HashSet<usize> = HashSet::new();
    for (position, entry) in parsed.iter().enumerate() {
        let path = &entry.source.class_path;
        if class_names.contains(&entry.decl.name) {
            diagnostics.push(Diagnostic::error(path, entry.decl.line, format!("{} is already a class; traits and classes share names", entry.decl.name)));
            failed.insert(position);
            continue;
        }
        let Some((required, line)) = &entry.decl.implements else {
            continue;
        };
        for name in required {
            if names.contains(name) {
                continue;
            }
            let message = if class_names.contains(name) || is_builtin_class(name) {
                format!("{} can only require other traits; {name} is a class", entry.decl.name)
            } else {
                format!("{} requires {name}, but there is no classes/{name}.{TRAIT_EXTENSION}", entry.decl.name)
            };
            diagnostics.push(Diagnostic::error(path, *line, message));
            failed.insert(position);
        }
        let links = |name: &str| parsed.iter().find(|other| other.decl.name == name).and_then(|other| other.decl.implements.as_ref()).map(|(names, _)| names.clone()).unwrap_or_default();
        if let Some(cycle) = find_cycle(&entry.decl.name, &links) {
            diagnostics.push(Diagnostic::error(path, *line, format!("trait requirement cycle: {}", cycle.join(" -> "))));
            failed.insert(position);
        }
    }
    let order = topological(&parsed, |decl| decl.implements.as_ref().map(|(names, _)| names.clone()).unwrap_or_default(), &failed);
    let members = instance_members();
    let mut built: Vec<Arc<CustomTrait>> = Vec::new();
    let skipped: Vec<usize> = (0..parsed.len()).filter(|position| !failed.contains(position) && !order.contains(position)).collect();
    for position in skipped {
        let entry = &parsed[position];
        let line = entry.decl.implements.as_ref().map(|(_, line)| *line).unwrap_or(entry.decl.line);
        diagnostics.push(Diagnostic::error(&entry.source.class_path, line, format!("{} can't load because a trait it requires has errors", entry.decl.name)));
    }
    for position in order {
        let entry = &parsed[position];
        let decl = &entry.decl;
        let path = &entry.source.class_path;
        let name = intern(&decl.name);
        let required: Vec<Arc<CustomTrait>> = match &decl.implements {
            Some((names, line)) => {
                let found: Vec<Arc<CustomTrait>> = names.iter().filter_map(|required| built.iter().find(|other| other.name == required).cloned()).collect();
                if found.len() != names.len() {
                    diagnostics.push(Diagnostic::error(path, *line, format!("{name} can't load because a trait it requires has errors")));
                    continue;
                }
                found
            }
            None => Vec::new(),
        };
        let mut all: Vec<&'static str> = Vec::new();
        for trait_ in &required {
            for included in &trait_.all {
                if !all.contains(included) {
                    all.push(included);
                }
            }
        }
        let mut errors = Vec::new();
        let mut inherited: HashMap<&'static str, &'static str> = HashMap::new();
        for included in &all {
            if let Some(trait_) = built.iter().find(|other| other.name == *included) {
                for member in trait_.member_names() {
                    if let Some(first) = inherited.insert(member, trait_.name)
                        && first != trait_.name
                    {
                        let line = decl.implements.as_ref().map(|(_, line)| *line).unwrap_or(decl.line);
                        errors.push(Diagnostic::error(path, line, format!("{first} and {} both declare {member}", trait_.name)));
                    }
                }
            }
        }
        let check = |member: &str, line: u32, what: &str| -> Result<(), Diagnostic> {
            reserved_member(member, what, path, line, &members)?;
            if let Some(owner) = inherited.get(member) {
                return Err(Diagnostic::error(path, line, format!("{member} is already declared by trait {owner}")));
            }
            Ok(())
        };
        let mut properties = Vec::new();
        let mut own = Vec::new();
        for property in &decl.properties {
            match check(&property.name, property.line, "property").and_then(|()| resolve_property(property, name, Some(name), path, declared, enum_lookup)) {
                Ok((info, property)) => {
                    properties.push(info);
                    own.push(property);
                }
                Err(error) => errors.push(error),
            }
        }
        let mut methods = Vec::new();
        for method in &decl.methods {
            match check(&method.name, method.line, "method") {
                Ok(()) => methods.push(MethodInfo { name: intern(&method.name), params: method.params.clone(), returns: method.returns.clone(), line: method.line, origin: Some(name) }),
                Err(error) => errors.push(error),
            }
        }
        let mut events = Vec::new();
        for event in &decl.events {
            match check(&event.name, event.line, "event") {
                Ok(()) => events.push(EventInfo { name: intern(&event.name), params: event.params.clone(), line: event.line }),
                Err(error) => errors.push(error),
            }
        }
        if !errors.is_empty() {
            diagnostics.extend(errors);
            continue;
        }
        all.push(name);
        let unit = compile_unit_source(&entry.source, diagnostics);
        built.push(Arc::new(CustomTrait {
            name,
            requires: required.iter().map(|trait_| trait_.name).collect(),
            all,
            properties,
            own,
            methods,
            events,
            path: path.clone(),
            line: decl.line,
            unit_path: entry.source.unit_path.clone(),
            unit,
        }));
    }
    built
}

pub fn build(sources: impl Into<Sources>) -> Built {
    let Sources { classes: sources, traits: trait_sources, enums: enum_sources, globals: global_sources } = sources.into();
    let mut diagnostics = Vec::new();
    let custom_enums = build_enums(enum_sources, &mut diagnostics);
    let enum_lookup = |name: &str| -> Option<&'static crate::enums::EnumDescriptor> {
        custom_enums
            .iter()
            .find(|custom| custom.name == name)
            .map(|custom| custom.descriptor)
            .or_else(|| crate::enums::is_builtin_enum(name).then(|| crate::enums::registry().get(name)).flatten())
    };
    let parsed = parse_sources(sources, parse::DeclKind::Class, &mut diagnostics);
    let parsed_traits = parse_sources(trait_sources, parse::DeclKind::Trait, &mut diagnostics);
    let class_names: HashSet<String> = parsed.iter().map(|entry| entry.decl.name.clone()).collect();
    let declared: HashSet<String> = class_names.iter().cloned().chain(parsed_traits.iter().map(|entry| entry.decl.name.clone())).collect();
    let trait_paths: HashMap<String, String> = parsed_traits.iter().map(|entry| (entry.decl.name.clone(), entry.source.class_path.clone())).collect();
    let traits = build_traits(parsed_traits, &class_names, &declared, &enum_lookup, &mut diagnostics);
    let index: HashMap<String, usize> = parsed.iter().enumerate().map(|(position, entry)| (entry.decl.name.clone(), position)).collect();
    let mut failed: HashSet<usize> = HashSet::new();
    for (position, entry) in parsed.iter().enumerate() {
        let Some((parent, line)) = &entry.decl.inherits else {
            continue;
        };
        if is_builtin_class(parent) || parent == "Instance" {
            let hint = if parent == "Instance" { " (leave out `inherits` to extend Instance)" } else { "" };
            diagnostics.push(Diagnostic::error(&entry.source.class_path, *line, format!("{} can only inherit another custom class; {parent} is built in{hint}", entry.decl.name)));
            failed.insert(position);
            continue;
        }
        if !index.contains_key(parent) {
            let message = if declared.contains(parent) {
                format!("{} can't inherit {parent} because it is a trait; use `implements {parent}`", entry.decl.name)
            } else {
                format!("{} inherits {parent}, but there is no classes/{parent}.{CLASS_EXTENSION}", entry.decl.name)
            };
            diagnostics.push(Diagnostic::error(&entry.source.class_path, *line, message));
            failed.insert(position);
            continue;
        }
        let links = |name: &str| parsed.iter().find(|other| other.decl.name == name).and_then(|other| other.decl.inherits.as_ref()).map(|(parent, _)| vec![parent.clone()]).unwrap_or_default();
        if let Some(cycle) = find_cycle(&entry.decl.name, &links) {
            diagnostics.push(Diagnostic::error(&entry.source.class_path, *line, format!("inheritance cycle: {}", cycle.join(" -> "))));
            failed.insert(position);
        }
    }
    let order = topological(&parsed, |decl| decl.inherits.as_ref().map(|(parent, _)| vec![parent.clone()]).unwrap_or_default(), &failed);
    for (position, entry) in parsed.iter().enumerate() {
        if !failed.contains(&position) && !order.contains(&position)
            && let Some((parent, line)) = &entry.decl.inherits
        {
            diagnostics.push(Diagnostic::error(&entry.source.class_path, *line, format!("{} can't load because its parent class {parent} has errors", entry.decl.name)));
        }
    }
    let members = instance_members();
    let mut built: HashMap<String, Arc<CustomClass>> = HashMap::new();
    let mut classes: Vec<Arc<CustomClass>> = Vec::new();
    for position in order {
        let entry = &parsed[position];
        let decl = &entry.decl;
        let path = &entry.source.class_path;
        let parent = match &decl.inherits {
            Some((parent, line)) => match built.get(parent) {
                Some(parent) => Some(parent.clone()),
                None => {
                    diagnostics.push(Diagnostic::error(path, *line, format!("{} can't load because its parent class {parent} has errors", decl.name)));
                    continue;
                }
            },
            None => None,
        };
        let mut inherited: HashMap<&str, (&str, &'static str)> = HashMap::new();
        let mut ancestor = parent.clone();
        while let Some(class) = ancestor {
            for property in &class.properties {
                inherited.entry(property.name).or_insert((class.name, "property"));
            }
            for method in &class.methods {
                inherited.entry(method.name).or_insert((class.name, "method"));
            }
            for event in &class.events {
                inherited.entry(event.name).or_insert((class.name, "event"));
            }
            ancestor = class.parent.and_then(|name| built.get(name).cloned());
        }
        let mut errors = Vec::new();
        let parent_traits: Vec<&'static str> = parent.as_ref().map(|parent| parent.traits.clone()).unwrap_or_default();
        let mut new_traits: Vec<Arc<CustomTrait>> = Vec::new();
        let implements_line = decl.implements.as_ref().map(|(_, line)| *line).unwrap_or(decl.line);
        if let Some((names, line)) = &decl.implements {
            for trait_name in names {
                match traits.iter().find(|candidate| candidate.name == trait_name) {
                    Some(found) => {
                        for included in &found.all {
                            if !parent_traits.contains(included) && !new_traits.iter().any(|existing| existing.name == *included)
                                && let Some(included) = traits.iter().find(|candidate| candidate.name == *included)
                            {
                                new_traits.push(included.clone());
                            }
                        }
                    }
                    None => {
                        let message = if class_names.contains(trait_name) || is_builtin_class(trait_name) {
                            format!("{} can only implement traits; {trait_name} is a class", decl.name)
                        } else if declared.contains(trait_name) {
                            format!("{} implements {trait_name}, which has errors", decl.name)
                        } else {
                            format!("{} implements {trait_name}, but there is no classes/{trait_name}.{TRAIT_EXTENSION}", decl.name)
                        };
                        errors.push(Diagnostic::error(path, *line, message));
                    }
                }
            }
        }
        let mut trait_members: HashMap<&'static str, &'static str> = HashMap::new();
        for trait_ in &new_traits {
            for member in trait_.member_names() {
                if let Some((owner, kind)) = inherited.get(member) {
                    errors.push(Diagnostic::error(path, implements_line, format!("{member} from trait {} is already declared as a {kind} by {owner}", trait_.name)));
                    continue;
                }
                if let Some(first) = trait_members.insert(member, trait_.name)
                    && first != trait_.name
                {
                    errors.push(Diagnostic::error(path, implements_line, format!("{first} and {} both declare {member}", trait_.name)));
                }
            }
        }
        let check_member = |name: &str, line: u32, what: &str| -> Result<(), Diagnostic> {
            reserved_member(name, what, path, line, &members)?;
            if let Some(owner) = trait_members.get(name) {
                return Err(Diagnostic::error(path, line, format!("{name} is already declared by trait {owner}")));
            }
            if let Some((owner, kind)) = inherited.get(name)
                && !(what == "method" && *kind == "method")
            {
                let article = if *kind == "event" { "an" } else { "a" };
                return Err(Diagnostic::error(path, line, format!("{name} is already declared as {article} {kind} by {owner}")));
            }
            Ok(())
        };
        let name = intern(&decl.name);
        let mut own = Vec::new();
        let mut properties = Vec::new();
        let mut methods = Vec::new();
        let mut events = Vec::new();
        for trait_ in &new_traits {
            properties.extend(trait_.properties.iter().cloned());
            own.extend(trait_.own.iter().cloned());
            methods.extend(trait_.methods.iter().cloned());
            events.extend(trait_.events.iter().cloned());
        }
        for property in &decl.properties {
            match check_member(&property.name, property.line, "property").and_then(|()| resolve_property(property, name, None, path, &declared, &enum_lookup)) {
                Ok((info, property)) => {
                    properties.push(info);
                    own.push(property);
                }
                Err(error) => errors.push(error),
            }
        }
        for method in &decl.methods {
            if let Err(error) = check_member(&method.name, method.line, "method") {
                errors.push(error);
            } else {
                methods.push(MethodInfo { name: intern(&method.name), params: method.params.clone(), returns: method.returns.clone(), line: method.line, origin: None });
            }
        }
        for event in &decl.events {
            if let Err(error) = check_member(&event.name, event.line, "event") {
                errors.push(error);
            } else {
                events.push(EventInfo { name: intern(&event.name), params: event.params.clone(), line: event.line });
            }
        }
        let mut rules = parent.as_ref().and_then(|parent| parent.descriptor.meta.custom).map(|shape| shape.rules.clone()).unwrap_or_default();
        for rule in &decl.rules {
            let mut names = Vec::new();
            for entry in &rule.names {
                let known = declared.contains(entry) || entry == "Instance" || class_registry().get(entry).is_some_and(|_| is_builtin_class(entry));
                if known {
                    names.push(if entry == "Instance" { "BaseInstance" } else { intern(entry) });
                } else {
                    errors.push(Diagnostic::error(path, rule.line, format!("{}: there is no class or trait named {entry}", rule.kind.keyword())));
                }
            }
            match rule.kind {
                parse::RuleKind::Parents => rules.parents.push(names),
                parse::RuleKind::Children => rules.children.push(names),
                parse::RuleKind::Descendants => rules.descendants.push(names),
            }
        }
        if !errors.is_empty() {
            diagnostics.extend(errors);
            continue;
        }
        let behaviour = match decl.behaviour {
            Some((allowed, _)) => allowed,
            None => parent.as_ref().is_none_or(|parent| parent.behaviour),
        };
        let parent_descriptor = parent.as_ref().map(|parent| parent.descriptor).unwrap_or(&crate::instance::classes::BASE_INSTANCE);
        let service = decl.service.map(|(scope, _)| match scope {
            ServiceDecl::Both => ServiceScope::Both,
            ServiceDecl::Client => ServiceScope::Client,
            ServiceDecl::Server => ServiceScope::Server,
            ServiceDecl::Shared => ServiceScope::Shared,
            ServiceDecl::Custom(reach) => ServiceScope::Custom(reach),
        });
        let internal = decl.internal.is_some() || parent.as_ref().is_some_and(|parent| parent.internal);
        let all_traits: Vec<&'static str> = new_traits.iter().map(|trait_| trait_.name).chain(parent_traits.iter().copied()).collect();
        let flags = shape::Flags { behaviour, placeholder: false, traits: all_traits.clone(), rules, service, internal };
        let descriptor = match shape::descriptor(name, parent_descriptor, own, flags) {
            Ok(descriptor) => descriptor,
            Err(message) => {
                diagnostics.push(Diagnostic::error(path, decl.line, message));
                continue;
            }
        };
        let own_methods: Vec<&'static str> = methods.iter().filter(|method| method.origin.is_none()).map(|method| method.name).collect();
        if entry.source.unit.is_none() && !own_methods.is_empty() {
            diagnostics.push(Diagnostic::warning(path, decl.line, format!("{} declares {} but has no {}", decl.name, own_methods.join(", "), entry.source.unit_path)));
        }
        let unit = compile_unit_source(&entry.source, &mut diagnostics);
        let class = Arc::new(CustomClass {
            name,
            parent: parent.as_ref().map(|parent| parent.name),
            descriptor,
            behaviour,
            service,
            service_line: decl.service.map(|(_, line)| line),
            internal,
            traits: all_traits,
            line: decl.line,
            properties,
            methods,
            events,
            class_path: entry.source.class_path.clone(),
            unit_path: entry.source.unit_path.clone(),
            unit,
            icon_path: entry.source.icon_path.clone(),
        });
        built.insert(decl.name.clone(), class.clone());
        classes.push(class);
    }
    let globals = if global_sources.is_empty() {
        Vec::new()
    } else {
        let mut taken: HashMap<String, String> = trait_paths;
        taken.extend(parsed.iter().map(|entry| (entry.decl.name.clone(), entry.source.class_path.clone())));
        let class_list: Vec<String> = classes.iter().map(|class| class.name.to_string()).collect();
        let trait_list: Vec<String> = traits.iter().map(|trait_| trait_.name.to_string()).collect();
        let enum_list: Vec<String> = custom_enums.iter().map(|custom| custom.name.to_string()).collect();
        let context = globals::context(&globals::Declared { classes: &class_list, traits: &trait_list, enums: &enum_list });
        globals::build(global_sources, &taken, &context, &mut diagnostics)
    };
    diagnostics.sort_by(|a, b| (a.path.as_str(), a.line).cmp(&(b.path.as_str(), b.line)));
    Built { classes, traits, enums: custom_enums, globals, diagnostics }
}

pub fn install(built: Built) -> Vec<Diagnostic> {
    let _installing = INSTALLING.lock();
    let mut diagnostics = built.diagnostics;
    crate::enums::set_custom_enums(built.enums.iter().map(|custom| custom.descriptor).collect());
    let descriptors: Vec<&'static ClassDescriptor> = built.classes.iter().map(|class| class.descriptor).collect();
    if let Err(error) = set_custom_classes(descriptors) {
        diagnostics.push(Diagnostic::error(CLASSES_DIR, 1, format!("could not register the custom classes: {error}")));
        return diagnostics;
    }
    let by_name: HashMap<&str, &Arc<CustomClass>> = built.classes.iter().map(|class| (class.name, class)).collect();
    let mut mismatches: HashMap<(&'static str, &'static str), (PropertyKind, usize)> = HashMap::new();
    for instance in shape::live_instances() {
        let Some(shape) = instance.class().meta.custom else {
            continue;
        };
        let Some(class) = by_name.get(shape.name) else {
            continue;
        };
        if std::ptr::eq(instance.class(), class.descriptor) {
            continue;
        }
        for mismatch in shape::migrate(&instance, class.descriptor) {
            mismatches.entry((mismatch.class, mismatch.property)).or_insert((mismatch.kind, 0)).1 += 1;
        }
    }
    for ((class_name, property), (kind, count)) in mismatches {
        let (path, line) = by_name
            .get(class_name)
            .map(|class| (class.class_path.clone(), class.properties.iter().find(|info| info.name == property).map(|info| info.line).unwrap_or(class.line)))
            .unwrap_or_else(|| (String::from(CLASSES_DIR), 1));
        diagnostics.push(Diagnostic::warning(&path, line, format!("{class_name}.{property}: {count} instance(s) had a value that doesn't fit {} and now use the default", kind.type_name())));
    }
    let previous = current();
    for class in &built.classes {
        let Some(old) = previous.get(class.name) else {
            continue;
        };
        let message = match (old.service, class.service) {
            (Some(ServiceScope::Custom(_)), after) if after.is_none_or(|after| !after.in_custom()) => format!(
                "{} is no longer a `service custom` class; its instance and children stay in the Custom panel and are saved, but games no longer get them. Move the children where you need them, or add `service custom` back",
                class.name
            ),
            (Some(_), None) => format!("{} is no longer a service; existing {} instances stay where they are as ordinary instances", class.name, class.name),
            (Some(before), Some(after)) if before.in_custom() && after.in_custom() && before != after => format!(
                "{} now reaches {} instead of {}; its Custom panel instance and children are kept",
                class.name,
                reach_name(after),
                reach_name(before)
            ),
            (Some(before), Some(after)) if after.in_custom() && !before.in_custom() => format!(
                "{} is now a `service custom` class: the Custom panel keeps one instance (Studio moves the open {} copy there with its children when the panel has none); other copies are dropped, in scenes that aren't open the next time they load",
                class.name,
                scope_name(before)
            ),
            (Some(before), Some(after)) if before != after => format!(
                "{} moved from the {} to the {} service scope; trees outside the new scope drop it the next time they load, so copy anything you need first",
                class.name,
                scope_name(before),
                scope_name(after)
            ),
            _ => continue,
        };
        let line = class.service_line.unwrap_or(class.line);
        diagnostics.push(Diagnostic::warning(&class.class_path, line, message));
    }
    let generation = GENERATION.load(Ordering::Acquire) + 1;
    RULES.store(built.classes.iter().any(|class| class.descriptor.meta.custom.is_some_and(|shape| !shape.rules.is_empty())), Ordering::Release);
    *CURRENT.write() = Arc::new(ClassSet::new(Built { diagnostics: Vec::new(), ..built }, generation));
    GENERATION.store(generation, Ordering::Release);
    for diagnostic in &diagnostics {
        report(diagnostic.clone());
    }
    diagnostics
}

pub fn scope_name(scope: ServiceScope) -> &'static str {
    match scope {
        ServiceScope::Client => "client",
        ServiceScope::Server => "server",
        ServiceScope::Both => "both",
        ServiceScope::Shared => "shared",
        ServiceScope::Studio => "studio",
        ServiceScope::Custom(CustomReach::Both) => "custom",
        ServiceScope::Custom(CustomReach::Client) => "custom client",
        ServiceScope::Custom(CustomReach::Server) => "custom server",
    }
}

fn reach_name(scope: ServiceScope) -> &'static str {
    match scope.custom_reach() {
        Some(CustomReach::Client) => "clients only",
        Some(CustomReach::Server) => "the server only",
        _ => "clients and the server",
    }
}

pub fn report_restore_failure(instance: &Instance, property: &str, message: &str) {
    let (path, line) = find(instance.class_name())
        .map(|class| {
            let line = current().chain(class.name).iter().find_map(|ancestor| ancestor.properties.iter().find(|info| info.name == property).map(|info| info.line)).unwrap_or(class.line);
            (class.class_path.clone(), line)
        })
        .unwrap_or_else(|| (String::from(CLASSES_DIR), 1));
    report(Diagnostic::warning(&path, line, format!("{}.{property}: {message}; it now uses the default", instance.full_name())));
}

pub fn load_project(root: &Path) -> Vec<Diagnostic> {
    install(build(read_sources(root)))
}

pub fn clear() {
    install(Built::default());
}

pub fn member_lines(class_name: &str) -> Vec<String> {
    let Some(class) = find(class_name) else {
        return Vec::new();
    };
    let mut lines = Vec::new();
    if class.parent.is_none() {
        lines.push(String::from("Data: { [any]: any }"));
    }
    for event in &class.events {
        lines.push(format!("{}: GameBindableInput<{}>", event.name, luau_param_types(&event.params)));
    }
    for method in &class.methods {
        let params = luau_params(&method.params);
        let separator = if params.is_empty() { "" } else { ", " };
        lines.push(format!("function {}(self{separator}{params}): {}", method.name, method.returns.as_deref().unwrap_or("()")));
    }
    lines
}

pub fn class_types() -> String {
    let set = current();
    let mut out = String::new();
    for class in &set.classes {
        let _ = writeln!(out, "\nexport type {}Class = {{", class.name);
        let _ = writeln!(out, "\tName: string,");
        let _ = writeln!(out, "\tData: {{ [any]: any }},");
        match class.parent {
            Some(parent) => {
                let _ = writeln!(out, "\tSuper: {parent}Class,");
            }
            None => {
                let _ = writeln!(out, "\tSuper: nil,");
            }
        }
        let _ = writeln!(out, "\tRegistered: (() -> ())?,");
        for (hook, signature) in HOOK_SIGNATURES {
            let _ = writeln!(out, "\t{hook}: ((self: {}{signature})?,", class.name);
        }
        let mut seen = HashSet::new();
        for ancestor in set.chain(class.name) {
            for method in &ancestor.methods {
                if !seen.insert(method.name) {
                    continue;
                }
                let params = luau_params(&method.params);
                let separator = if params.is_empty() { "" } else { ", " };
                let _ = writeln!(out, "\t{}: (self: {}{separator}{params}) -> {},", method.name, class.name, method.returns.as_deref().unwrap_or("()"));
            }
        }
        out.push_str("\t[string]: any,\n}\n");
    }
    if !set.classes.is_empty() {
        out.push_str("\nexport type ShadeClass = {\n\tName: string,\n\tData: { [any]: any },\n\tSuper: ShadeClass?,\n\tRegistered: (() -> ())?,\n");
        for (hook, signature) in HOOK_SIGNATURES {
            let _ = writeln!(out, "\t{hook}: ((self: any{signature})?,");
        }
        out.push_str("\t[string]: any,\n}\n\ndeclare class: ShadeClass\n");
    }
    for trait_ in &set.traits {
        let members: Vec<&Arc<CustomTrait>> = trait_.all.iter().filter_map(|name| set.get_trait(name)).collect();
        let _ = writeln!(out, "\nexport type {} = BaseInstance & {{", trait_.name);
        for member in &members {
            for property in &member.properties {
                let _ = writeln!(out, "\t{}: {},", property.name, property.type_text);
            }
            for event in &member.events {
                let _ = writeln!(out, "\t{}: GameBindableInput<{}>,", event.name, luau_param_types(&event.params));
            }
            for method in &member.methods {
                let params = luau_params(&method.params);
                let separator = if params.is_empty() { "" } else { ", " };
                let _ = writeln!(out, "\t{}: (self: any{separator}{params}) -> {},", method.name, method.returns.as_deref().unwrap_or("()"));
            }
        }
        out.push_str("}\n");
        let _ = writeln!(out, "\nexport type {}Trait = {{", trait_.name);
        let _ = writeln!(out, "\tName: string,");
        let _ = writeln!(out, "\tData: {{ [any]: any }},");
        let _ = writeln!(out, "\tRegistered: (() -> ())?,");
        for (hook, signature) in HOOK_SIGNATURES {
            let _ = writeln!(out, "\t{hook}: ((self: {}{signature})?,", trait_.name);
        }
        for member in &members {
            for method in &member.methods {
                let params = luau_params(&method.params);
                let separator = if params.is_empty() { "" } else { ", " };
                let _ = writeln!(out, "\t{}: (self: {}{separator}{params}) -> {},", method.name, trait_.name, method.returns.as_deref().unwrap_or("()"));
            }
        }
        out.push_str("\t[string]: any,\n}\n");
    }
    if !set.traits.is_empty() {
        out.push_str("\nexport type ShadeTrait = {\n\tName: string,\n\tData: { [any]: any },\n\tRegistered: (() -> ())?,\n");
        for (hook, signature) in HOOK_SIGNATURES {
            let _ = writeln!(out, "\t{hook}: ((self: any{signature})?,");
        }
        out.push_str("\t[string]: any,\n}\n\ndeclare trait: ShadeTrait\n");
    }
    out
}

pub fn trait_names() -> Vec<&'static str> {
    current().traits.iter().map(|trait_| trait_.name).collect()
}

pub fn trait_template(name: &str) -> String {
    format!("trait {name}\nproperty Health: number = 100 min 0 max 100\nmethod TakeDamage(amount: number)\nevent Died()\n")
}

pub fn trait_unit_template(name: &str) -> String {
    format!(
        "local trait: {name}Trait = trait :: any\n\nfunction trait.TakeDamage(self: {name}, amount: number)\n\tself.Health -= amount\n\tif self.Health <= 0 then\n\t\tself.Died:Fire()\n\tend\nend\n"
    )
}

pub fn create_trait_files(root: &Path, name: &str) -> Result<String, String> {
    if !parse::is_identifier(name) {
        return Err(format!("\"{name}\" is not a valid trait name; use letters, digits and _, starting with a letter"));
    }
    if is_builtin_class(name) {
        return Err(format!("{name} is a built-in class"));
    }
    if name_taken(root, name) {
        return Err(format!("{name} already exists"));
    }
    let path = format!("{CLASSES_DIR}/{name}.{TRAIT_EXTENSION}");
    std::fs::create_dir_all(root.join(CLASSES_DIR).join(name)).map_err(|error| error.to_string())?;
    std::fs::write(root.join(&path), trait_template(name)).map_err(|error| error.to_string())?;
    let unit = unit_path_for(&path);
    if !root.join(&unit).exists() {
        std::fs::write(root.join(&unit), trait_unit_template(name)).map_err(|error| error.to_string())?;
    }
    Ok(path)
}

fn name_taken(root: &Path, name: &str) -> bool {
    let files = class_files_on_disk(root);
    [CLASS_EXTENSION, TRAIT_EXTENSION, GLOBAL_EXTENSION].iter().any(|extension| {
        let file = format!("{name}.{extension}");
        files.iter().any(|path| path.rsplit('/').next() == Some(file.as_str()))
    })
}

pub fn unit_template(name: &str) -> String {
    format!(
        "local class: {name}Class = class :: any\n\nfunction class.Registered()\nend\n\nfunction class.Constructed(self: {name})\n\tself.Data.Created = os.clock()\nend\n\nfunction class.Describe(self: {name}): string\n\treturn `{{self.Name}} is a {name}`\nend\n"
    )
}

pub fn class_template(name: &str) -> String {
    format!("class {name}\nbehaviour allowed\n\nproperty Enabled: boolean = true\nmethod Describe(): string\nevent Triggered()\n")
}

pub fn create_files(root: &Path, name: &str) -> Result<String, String> {
    if !parse::is_identifier(name) {
        return Err(format!("\"{name}\" is not a valid class name; use letters, digits and _, starting with a letter"));
    }
    if is_builtin_class(name) {
        return Err(format!("{name} is a built-in class"));
    }
    let class_path = format!("{CLASSES_DIR}/{name}.{CLASS_EXTENSION}");
    if root.join(&class_path).exists() || name_taken(root, name) {
        return Err(format!("{name} already exists"));
    }
    let unit_path = unit_path_for(&class_path);
    std::fs::create_dir_all(root.join(CLASSES_DIR).join(name)).map_err(|error| error.to_string())?;
    std::fs::write(root.join(&class_path), class_template(name)).map_err(|error| error.to_string())?;
    if !root.join(&unit_path).exists() {
        std::fs::write(root.join(&unit_path), unit_template(name)).map_err(|error| error.to_string())?;
    }
    Ok(class_path)
}

pub fn create_enum_file(root: &Path, name: &str) -> Result<String, String> {
    if !parse::is_identifier(name) {
        return Err(format!("\"{name}\" is not a valid enum name; use letters, digits and _, starting with a letter"));
    }
    if crate::enums::is_builtin_enum(name) {
        return Err(format!("Enum.{name} is a built-in enum"));
    }
    let file = format!("{name}.{ENUM_EXTENSION}");
    if class_files_on_disk(root).iter().any(|path| path.rsplit('/').next() == Some(file.as_str())) {
        return Err(format!("{name} already exists"));
    }
    let path = format!("{CLASSES_DIR}/{file}");
    std::fs::create_dir_all(root.join(CLASSES_DIR)).map_err(|error| error.to_string())?;
    std::fs::write(root.join(&path), enums::template(name)).map_err(|error| error.to_string())?;
    Ok(path)
}

#[cfg(test)]
mod tests;
