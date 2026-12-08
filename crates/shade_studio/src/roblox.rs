use std::collections::HashMap;

use rbx_dom_weak::types::{
    Attributes, CFrame as RbxCFrame, Color3 as RbxColor3, Color3uint8, ColorSequence as RbxColorSequence, ColorSequenceKeypoint as RbxColorKeypoint, Enum as RbxEnum, Matrix3,
    NumberSequence as RbxNumberSequence, NumberSequenceKeypoint as RbxNumberKeypoint, Rect as RbxRect, Ref, Tags, UDim as RbxUDim, UDim2 as RbxUDim2, Variant as Rbx,
    VariantType, Vector2 as RbxVector2, Vector3 as RbxVector3,
};
use rbx_dom_weak::{InstanceBuilder, WeakDom};
use rbx_reflection::{DataType, ReflectionDatabase};
use shade_core::datatypes::{CFrame, Color3, ColorSequence, ColorSequenceKeypoint, NumberSequence, NumberSequenceKeypoint, Rect, UDim, UDim2, Vector2, Vector3};
use shade_core::instance::{Instance, PropertyKind, Variant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum NoteKind {
    Script,
    Replaced,
    Emptied,
    Skipped,
    Warning,
}

impl NoteKind {
    pub fn title(self) -> &'static str {
        match self {
            NoteKind::Script => "Scripts",
            NoteKind::Replaced => "Converted",
            NoteKind::Emptied => "Missing assets",
            NoteKind::Skipped => "Not supported",
            NoteKind::Warning => "Warnings",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Note {
    pub kind: NoteKind,
    pub path: String,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Destination {
    Workspace,
    GameUI,
    Scripts,
    Modules,
    ServerScripts,
    Sounds,
    Storage,
}

pub struct ImportedRoot {
    pub instance: Instance,
    pub destination: Destination,
}

pub struct Imported {
    pub title: String,
    pub file: String,
    pub roots: Vec<ImportedRoot>,
    pub sources: Vec<(Instance, String)>,
    pub notes: Vec<Note>,
    pub count: usize,
}

const SERVICES: &[&str] = &[
    "Workspace", "StarterGui", "ServerScriptService", "ReplicatedStorage", "ReplicatedFirst", "ServerStorage", "StarterPack", "StarterPlayer", "Lighting", "SoundService", "Teams",
    "Players", "Chat", "TextChatService", "LocalizationService", "TestService", "MaterialService", "VoiceChatService", "SocialService", "CollectionService",
];

const VALUE_CLASSES: &[&str] = &["StringValue", "IntValue", "NumberValue", "BoolValue", "Vector3Value", "CFrameValue", "Color3Value", "ObjectValue", "BrickColorValue", "RayValue"];

const PART_LIKE: &[&str] = &["WedgePart", "CornerWedgePart", "TrussPart", "SpawnLocation", "Seat", "VehicleSeat", "SkateboardPlatform", "FlagStand", "Platform"];

const SOLID_MODELING: &[&str] = &["UnionOperation", "NegateOperation", "IntersectOperation", "PartOperation"];

const IGNORED: &[&str] = &["Camera", "Terrain"];

fn database() -> Result<&'static ReflectionDatabase<'static>, String> {
    rbx_reflection_database::get().map_err(|error| format!("the Roblox class database is unavailable: {error}"))
}

pub fn decode(bytes: &[u8]) -> Result<WeakDom, String> {
    if bytes.starts_with(b"<roblox!") {
        rbx_binary::from_reader(bytes).map_err(|error| format!("could not read the Roblox binary file: {error}"))
    } else if bytes.trim_ascii_start().starts_with(b"<roblox") {
        rbx_xml::from_reader_default(bytes).map_err(|error| format!("could not read the Roblox XML file: {error}"))
    } else {
        Err(String::from("this isn't a Roblox model or place (.rbxm, .rbxmx, .rbxl, .rbxlx)"))
    }
}

fn v3(value: RbxVector3) -> Vector3 {
    Vector3::new(value.x, value.y, value.z)
}

fn cframe(value: &RbxCFrame) -> CFrame {
    let m = value.orientation;
    CFrame::from_array([value.position.x, value.position.y, value.position.z, m.x.x, m.x.y, m.x.z, m.y.x, m.y.y, m.y.z, m.z.x, m.z.y, m.z.z])
}

fn rbx_cframe(value: &CFrame) -> RbxCFrame {
    let c = value.components();
    RbxCFrame::new(
        RbxVector3::new(c[0], c[1], c[2]),
        Matrix3::new(RbxVector3::new(c[3], c[4], c[5]), RbxVector3::new(c[6], c[7], c[8]), RbxVector3::new(c[9], c[10], c[11])),
    )
}

fn number_of(value: &Rbx) -> Option<f64> {
    match value {
        Rbx::Float32(number) => Some(*number as f64),
        Rbx::Float64(number) => Some(*number),
        Rbx::Int32(number) => Some(*number as f64),
        Rbx::Int64(number) => Some(*number as f64),
        _ => None,
    }
}

fn plain_variant(value: &Rbx) -> Option<Variant> {
    Some(match value {
        Rbx::Bool(flag) => Variant::Bool(*flag),
        Rbx::String(text) => Variant::String(text.clone()),
        Rbx::Vector3(vector) => Variant::Vector3(v3(*vector)),
        Rbx::Vector2(vector) => Variant::Vector2(Vector2::new(vector.x, vector.y)),
        Rbx::CFrame(value) => Variant::CFrame(cframe(value)),
        Rbx::Color3(color) => Variant::Color3(Color3::new(color.r, color.g, color.b)),
        Rbx::Color3uint8(color) => Variant::Color3(Color3::from_rgb(color.r as f32, color.g as f32, color.b as f32)),
        Rbx::UDim(value) => Variant::UDim(UDim::new(value.scale, value.offset as f32)),
        Rbx::UDim2(value) => Variant::UDim2(UDim2::from_components(value.x.scale, value.x.offset as f32, value.y.scale, value.y.offset as f32)),
        Rbx::Rect(value) => Variant::Rect(Rect::from_components(value.min.x, value.min.y, value.max.x, value.max.y)),
        Rbx::ColorSequence(sequence) => Variant::ColorSequence(
            ColorSequence::from_keypoints(sequence.keypoints.iter().map(|point| ColorSequenceKeypoint { time: point.time, value: Color3::new(point.color.r, point.color.g, point.color.b) }).collect()).ok()?,
        ),
        Rbx::NumberSequence(sequence) => Variant::NumberSequence(
            NumberSequence::from_keypoints(sequence.keypoints.iter().map(|point| NumberSequenceKeypoint { time: point.time, value: point.value, envelope: point.envelope }).collect()).ok()?,
        ),
        other => Variant::Number(number_of(other)?),
    })
}

fn to_shade(value: &Rbx, kind: PropertyKind, roblox_enum: Option<&str>) -> Option<Variant> {
    match (kind, value) {
        (PropertyKind::Enum(descriptor), Rbx::Enum(item)) => {
            let database = database().ok()?;
            let name = database.enums.get(roblox_enum?)?.items.iter().find(|(_, number)| **number == item.to_u32()).map(|(name, _)| *name)?;
            descriptor.item_by_name(name).map(Variant::Enum)
        }
        (PropertyKind::Instance(_) | PropertyKind::Asset(_) | PropertyKind::Uuid | PropertyKind::Enum(_), _) => None,
        (PropertyKind::Number, other) => number_of(other).map(Variant::Number),
        (_, other) => plain_variant(other),
    }
}

fn find_property<'a>(database: &'a ReflectionDatabase<'a>, class: &str, name: &str) -> Option<&'a rbx_reflection::PropertyDescriptor<'a>> {
    let descriptor = database.classes.get(class)?;
    database.superclasses_iter(descriptor).find_map(|class| class.properties.get(name))
}

fn roblox_enum_name<'a>(database: &'a ReflectionDatabase<'a>, class: &str, name: &str) -> Option<&'a str> {
    match &find_property(database, class, name)?.data_type {
        DataType::Enum(name) => Some(name),
        _ => None,
    }
}

struct Plan {
    target: &'static str,
    sink: bool,
    focusable: bool,
    note: Option<(NoteKind, String)>,
}

fn plan_for(class: &str, has_children: bool, properties: &rbx_dom_weak::Instance) -> Option<Plan> {
    let plan = |target: &'static str| Some(Plan { target, sink: false, focusable: false, note: None });
    let noted = |target: &'static str, kind: NoteKind, message: String| Some(Plan { target, sink: false, focusable: false, note: Some((kind, message)) });
    let has_asset = |names: &[&str]| {
        names.iter().any(|name| match properties.properties.get(&rbx_dom_weak::ustr(name)) {
            Some(Rbx::ContentId(id)) => !id.as_str().is_empty(),
            Some(Rbx::Content(content)) => content.as_uri().is_some_and(|uri| !uri.is_empty()) || content.as_object().is_some(),
            Some(Rbx::String(text)) => !text.is_empty(),
            _ => false,
        })
    };
    match class {
        "Script" | "LocalScript" => noted("Script", NoteKind::Script, format!("{class} was brought over but may not function: Roblox APIs differ from Shade's")),
        "ModuleScript" => noted("ModuleScript", NoteKind::Script, String::from("ModuleScript was brought over but may not function: Roblox APIs differ from Shade's")),
        "MeshPart" => noted("Part", NoteKind::Emptied, String::from("MeshPart became a block: Roblox meshes can't be downloaded")),
        name if SOLID_MODELING.contains(&name) => noted("Part", NoteKind::Emptied, format!("{name} became a block: Roblox solid-modeling geometry can't be read")),
        "WedgePart" => noted("Part", NoteKind::Replaced, String::from("WedgePart became a Part with Shape Wedge")),
        "CornerWedgePart" => noted("Part", NoteKind::Replaced, String::from("CornerWedgePart became a Wedge Part")),
        name if PART_LIKE.contains(&name) => noted("Part", NoteKind::Replaced, format!("{name} became a Part")),
        "TextButton" => Some(Plan { target: "TextLabel", sink: true, focusable: false, note: Some((NoteKind::Replaced, String::from("TextButton became a TextLabel with a UISink for clicks"))) }),
        "TextBox" => Some(Plan { target: "TextLabel", sink: true, focusable: true, note: Some((NoteKind::Replaced, String::from("TextBox became a TextLabel with a focusable UISink; handle typing through UISink events"))) }),
        "ImageButton" => Some(Plan {
            target: "ImageLabel",
            sink: true,
            focusable: false,
            note: Some((NoteKind::Replaced, if has_asset(&["Image", "ImageContent"]) { String::from("ImageButton became an ImageLabel with a UISink; its image is empty because Roblox images can't be downloaded") } else { String::from("ImageButton became an ImageLabel with a UISink for clicks") })),
        }),
        "ImageLabel" if has_asset(&["Image", "ImageContent"]) => noted("ImageLabel", NoteKind::Emptied, String::from("the image is empty: Roblox images can't be downloaded")),
        "Sound" if has_asset(&["SoundId", "AudioContent"]) => noted("Sound", NoteKind::Emptied, String::from("the sound is empty: Roblox audio can't be downloaded")),
        "VideoFrame" if has_asset(&["Video", "VideoContent"]) => noted("VideoFrame", NoteKind::Emptied, String::from("the video is empty: Roblox videos can't be downloaded")),
        "VideoFrame" => plan("VideoFrame"),
        "Trail" if has_asset(&["Texture"]) => noted("Trail", NoteKind::Emptied, String::from("the texture is empty: Roblox images can't be downloaded")),
        "WeldConstraint" => noted("Weld", NoteKind::Replaced, String::from("WeldConstraint became a Weld")),
        "Motor6D" | "ManualWeld" | "Snap" | "Glue" => noted("Weld", NoteKind::Replaced, format!("{class} became a Weld")),
        "ClickDetector" => noted("InputSinkDetector", NoteKind::Replaced, String::from("ClickDetector became an InputSinkDetector")),
        "Configuration" => plan("Folder"),
        name if VALUE_CLASSES.contains(&name) => noted("Folder", NoteKind::Replaced, format!("{name} became a Folder with a Value attribute")),
        "Part" | "Model" | "Folder" | "ScreenGui" | "BillboardGui" | "SurfaceGui" | "Frame" | "TextLabel" | "ImageLabel" | "ScrollingFrame" | "CanvasGroup" | "ViewportFrame" | "UIStroke"
        | "UICorner" | "UIGradient" | "UIPadding" | "UIListLayout" | "UIGridLayout" | "UIScale" | "UISizeConstraint" | "UIAspectRatioConstraint" | "UITextSizeConstraint" | "PointLight"
        | "SpotLight" | "SurfaceLight" | "Weld" | "Highlight" | "Sound" | "Animation" | "AnimationController" | "Animator" | "Trail" => plan(match class {
            "Part" => "Part",
            "Model" => "Model",
            "Folder" => "Folder",
            "ScreenGui" => "ScreenGui",
            "BillboardGui" => "BillboardGui",
            "SurfaceGui" => "SurfaceGui",
            "Frame" => "Frame",
            "TextLabel" => "TextLabel",
            "ImageLabel" => "ImageLabel",
            "ScrollingFrame" => "ScrollingFrame",
            "CanvasGroup" => "CanvasGroup",
            "ViewportFrame" => "ViewportFrame",
            "UIStroke" => "UIStroke",
            "UICorner" => "UICorner",
            "UIGradient" => "UIGradient",
            "UIPadding" => "UIPadding",
            "UIListLayout" => "UIListLayout",
            "UIGridLayout" => "UIGridLayout",
            "UIScale" => "UIScale",
            "UISizeConstraint" => "UISizeConstraint",
            "UIAspectRatioConstraint" => "UIAspectRatioConstraint",
            "UITextSizeConstraint" => "UITextSizeConstraint",
            "PointLight" => "PointLight",
            "SpotLight" => "SpotLight",
            "SurfaceLight" => "SurfaceLight",
            "Weld" => "Weld",
            "Highlight" => "Highlight",
            "Sound" => "Sound",
            "Animation" => "Animation",
            "AnimationController" => "AnimationController",
            "Trail" => "Trail",
            _ => "Animator",
        }),
        name if IGNORED.contains(&name) => None,
        name if has_children => noted("Folder", NoteKind::Skipped, format!("{name} isn't supported; it became a Folder so its children were kept")),
        _ => None,
    }
}

struct Importer<'a> {
    dom: &'a WeakDom,
    database: &'static ReflectionDatabase<'static>,
    made: HashMap<Ref, Instance>,
    references: Vec<(Instance, &'static str, Ref)>,
    welds: Vec<(Instance, Ref, Ref)>,
    trails: Vec<(Instance, Ref, Option<Ref>, Option<Ref>)>,
    attachments: Vec<Ref>,
    sources: Vec<(Instance, String)>,
    notes: Vec<Note>,
    count: usize,
}

impl Importer<'_> {
    fn path(&self, referent: Ref) -> String {
        let mut names = Vec::new();
        let mut current = self.dom.get_by_ref(referent);
        while let Some(instance) = current {
            if instance.referent() == self.dom.root_ref() {
                break;
            }
            names.push(instance.name.clone());
            current = self.dom.get_by_ref(instance.parent());
        }
        names.reverse();
        names.join(".")
    }

    fn note(&mut self, referent: Ref, kind: NoteKind, message: String) {
        let path = self.path(referent);
        self.notes.push(Note { kind, path, message });
    }

    fn convert(&mut self, referent: Ref) -> Option<Instance> {
        let source = self.dom.get_by_ref(referent)?;
        let class = source.class.as_str();
        let Some(plan) = plan_for(class, !source.children().is_empty(), source) else {
            if !IGNORED.contains(&class) {
                self.note(referent, NoteKind::Skipped, format!("{class} isn't supported in Shade and was left out"));
            }
            return None;
        };
        let instance = match Instance::new(plan.target) {
            Ok(instance) => instance,
            Err(error) => {
                self.note(referent, NoteKind::Skipped, format!("{class} could not be created: {error}"));
                return None;
            }
        };
        let _ = instance.set_name(&source.name);
        if let Some((kind, message)) = plan.note {
            self.note(referent, kind, message);
        }
        self.copy_properties(referent, &instance, class);
        if plan.sink
            && let Ok(sink) = Instance::new("UISink")
        {
            if plan.focusable {
                let _ = sink.set_property("AllowFocus", Variant::Bool(true));
            }
            let _ = sink.set_parent(Some(&instance));
        }
        self.made.insert(referent, instance.clone());
        self.count += 1;
        for child in source.children().to_vec() {
            self.adopt(child, &instance);
        }
        Some(instance)
    }

    fn adopt(&mut self, child: Ref, parent: &Instance) {
        let Some(item) = self.dom.get_by_ref(child) else {
            return;
        };
        if item.class.as_str() == "Attachment" {
            self.attachments.push(child);
            for grandchild in item.children().to_vec() {
                self.adopt(grandchild, parent);
            }
            return;
        }
        if let Some(converted) = self.convert(child)
            && let Err(error) = converted.set_parent(Some(parent))
        {
            let message = format!("could not be placed inside {}: {error}", parent.name());
            self.note(child, NoteKind::Skipped, message);
        }
    }

    fn attachment_point(&self, attachment: Option<Ref>) -> Option<(Ref, Vector3)> {
        let item = self.dom.get_by_ref(attachment?)?;
        if item.class.as_str() != "Attachment" {
            return None;
        }
        let position = match item.properties.get(&rbx_dom_weak::ustr("CFrame")) {
            Some(Rbx::CFrame(value)) => v3(value.position),
            _ => Vector3::ZERO,
        };
        Some((item.parent(), position))
    }

    fn place_trails(&mut self) {
        let mut used = std::collections::HashSet::new();
        for (trail, referent, first, second) in std::mem::take(&mut self.trails) {
            let placed = match (self.attachment_point(first), self.attachment_point(second)) {
                (Some((owner, point0)), Some((other, point1))) if owner == other => match self.made.get(&owner).filter(|part| part.is_a("BasePart")).cloned() {
                    Some(part) => {
                        if trail.parent().as_ref() != Some(&part) {
                            let _ = trail.set_parent(Some(&part));
                        }
                        let _ = trail.set_property("Point0", Variant::Vector3(point0));
                        let _ = trail.set_property("Point1", Variant::Vector3(point1));
                        used.extend(first);
                        used.extend(second);
                        true
                    }
                    None => false,
                },
                _ => false,
            };
            if !placed {
                self.note(referent, NoteKind::Replaced, String::from("the Trail's attachments aren't both on one part, so it uses the default Point0 and Point1"));
            }
        }
        for attachment in std::mem::take(&mut self.attachments) {
            if !used.contains(&attachment) {
                self.note(attachment, NoteKind::Skipped, String::from("Attachment isn't supported in Shade and was left out; its children moved to its parent"));
            }
        }
    }

    fn copy_properties(&mut self, referent: Ref, instance: &Instance, class: &str) {
        let Some(source) = self.dom.get_by_ref(referent) else {
            return;
        };
        let shade_class = instance.class();
        for (name, value) in &source.properties {
            let name = name.as_str();
            match (name, value) {
                ("Source", Rbx::String(text)) => {
                    self.sources.push((instance.clone(), text.clone()));
                    continue;
                }
                ("Disabled", Rbx::Bool(disabled)) if instance.is_a("BaseScript") => {
                    let _ = instance.set_property("Enabled", Variant::Bool(!disabled));
                    continue;
                }
                ("Tags", Rbx::Tags(tags)) => {
                    for tag in tags.iter() {
                        let _ = instance.add_tag(tag);
                    }
                    continue;
                }
                ("Attributes", Rbx::Attributes(attributes)) => {
                    for (key, value) in attributes.iter() {
                        if let Some(value) = plain_variant(value).filter(shade_core::instance::attribute_value_allowed) {
                            let _ = instance.set_attribute(key, value);
                        }
                    }
                    continue;
                }
                ("Value", value) if VALUE_CLASSES.contains(&class) => {
                    let converted = match value {
                        Rbx::BrickColor(color) => {
                            let rgb = color.to_color3uint8();
                            Some(Variant::Color3(Color3::from_rgb(rgb.r as f32, rgb.g as f32, rgb.b as f32)))
                        }
                        Rbx::Ref(_) => None,
                        other => plain_variant(other),
                    };
                    if let Some(value) = converted.filter(shade_core::instance::attribute_value_allowed) {
                        let _ = instance.set_attribute("Value", value);
                    }
                    continue;
                }
                ("WorldPivotData", Rbx::OptionalCFrame(Some(pivot))) if instance.class_name() == "Model" => {
                    let _ = instance.set_property("WorldPivot", Variant::CFrame(cframe(pivot)));
                    continue;
                }
                ("Shape", Rbx::Enum(_)) if class == "CornerWedgePart" => continue,
                _ => {}
            }
            let Some(property) = shade_class.find_property(name) else {
                continue;
            };
            if !instance.is_property_writable(property) || matches!(name, "Name" | "Parent" | "Archivable") {
                continue;
            }
            if let (PropertyKind::Instance(_), Rbx::Ref(target)) = (property.kind, value) {
                if !target.is_none() {
                    self.references.push((instance.clone(), property.name, *target));
                }
                continue;
            }
            let roblox_enum = roblox_enum_name(self.database, class, name);
            if let Some(converted) = to_shade(value, property.kind, roblox_enum) {
                let _ = instance.set_property(property.name, converted);
            }
        }
        if matches!(class, "WedgePart" | "CornerWedgePart")
            && let Some(item) = shade_core::enums::PART_SHAPE.item_by_name("Wedge")
        {
            let _ = instance.set_property("Shape", Variant::Enum(item));
        }
        if class == "Trail" {
            let reference = |name: &str| match source.properties.get(&rbx_dom_weak::ustr(name)) {
                Some(Rbx::Ref(target)) if !target.is_none() => Some(*target),
                _ => None,
            };
            self.trails.push((instance.clone(), referent, reference("Attachment0"), reference("Attachment1")));
        }
        if class == "WeldConstraint" {
            let part = |name: &str| match source.properties.get(&rbx_dom_weak::ustr(name)) {
                Some(Rbx::Ref(target)) if !target.is_none() => Some(*target),
                _ => None,
            };
            if let (Some(first), Some(second)) = (part("Part0"), part("Part1")) {
                self.welds.push((instance.clone(), first, second));
            }
        }
    }

    fn part_cframe(&self, referent: Ref) -> Option<CFrame> {
        match self.dom.get_by_ref(referent)?.properties.get(&rbx_dom_weak::ustr("CFrame"))? {
            Rbx::CFrame(value) => Some(cframe(value)),
            _ => None,
        }
    }

    fn link(&mut self) {
        self.place_trails();
        for (instance, property, target) in std::mem::take(&mut self.references) {
            if let Some(found) = self.made.get(&target) {
                let _ = instance.set_property(property, Variant::Instance(Some(found.clone())));
            }
        }
        for (weld, first, second) in std::mem::take(&mut self.welds) {
            let (Some(part0), Some(part1)) = (self.made.get(&first).cloned(), self.made.get(&second).cloned()) else {
                continue;
            };
            let _ = weld.set_property("Part0", Variant::Instance(Some(part0)));
            let _ = weld.set_property("Part1", Variant::Instance(Some(part1)));
            if let (Some(a), Some(b)) = (self.part_cframe(first), self.part_cframe(second)) {
                let _ = weld.set_property("C0", Variant::CFrame(a.to_object_space(&b)));
                let _ = weld.set_property("C1", Variant::CFrame(CFrame::from_position(0.0, 0.0, 0.0)));
            }
        }
    }
}

pub fn destination_for(instance: &Instance) -> Destination {
    match instance.class_name() {
        "ScreenGui" => Destination::GameUI,
        "Script" => Destination::Scripts,
        "ModuleScript" => Destination::Modules,
        "Sound" => Destination::Sounds,
        _ => Destination::Workspace,
    }
}

pub fn import(bytes: &[u8], file: String) -> Result<Imported, String> {
    let dom = decode(bytes)?;
    let mut importer = Importer {
        dom: &dom,
        database: database()?,
        made: HashMap::new(),
        references: Vec::new(),
        welds: Vec::new(),
        trails: Vec::new(),
        attachments: Vec::new(),
        sources: Vec::new(),
        notes: Vec::new(),
        count: 0,
    };
    let mut roots = Vec::new();
    for top in dom.root().children().to_vec() {
        let Some(item) = dom.get_by_ref(top) else {
            continue;
        };
        let class = item.class.as_str();
        if !SERVICES.contains(&class) {
            if let Some(instance) = importer.convert(top) {
                let destination = destination_for(&instance);
                roots.push(ImportedRoot { instance, destination });
            }
            continue;
        }
        let destination = match class {
            "Workspace" => Some(Destination::Workspace),
            "StarterGui" => Some(Destination::GameUI),
            "ServerScriptService" => Some(Destination::ServerScripts),
            "SoundService" => Some(Destination::Sounds),
            "ReplicatedStorage" | "ReplicatedFirst" | "ServerStorage" | "StarterPack" | "StarterPlayer" => None,
            _ => {
                if !item.children().is_empty() || class == "Lighting" {
                    importer.notes.push(Note { kind: NoteKind::Skipped, path: class.to_string(), message: format!("{class} isn't imported") });
                }
                continue;
            }
        };
        match destination {
            Some(destination) => {
                for child in item.children().to_vec() {
                    if let Some(instance) = importer.convert(child) {
                        roots.push(ImportedRoot { instance, destination });
                    }
                }
            }
            None => {
                if item.children().is_empty() {
                    continue;
                }
                let Ok(folder) = Instance::new("Folder") else {
                    continue;
                };
                let _ = folder.set_name(class);
                for child in item.children().to_vec() {
                    if let Some(instance) = importer.convert(child) {
                        let _ = instance.set_parent(Some(&folder));
                    }
                }
                let message = if class == "ServerStorage" {
                    format!("{class} became a Folder in GameStorage: Shade servers hold no instances, so its contents are on the client")
                } else {
                    format!("{class} became a Folder in GameStorage")
                };
                importer.notes.push(Note { kind: NoteKind::Replaced, path: class.to_string(), message });
                roots.push(ImportedRoot { instance: folder, destination: Destination::Storage });
            }
        }
    }
    importer.link();
    roots.retain(|root| root.instance.parent().is_none());
    importer.notes.sort_by(|a, b| a.kind.cmp(&b.kind).then_with(|| a.path.cmp(&b.path)));
    Ok(Imported { title: String::from("Roblox import"), file, roots, sources: importer.sources, notes: importer.notes, count: importer.count })
}

pub struct Exported {
    pub bytes: Vec<u8>,
    pub notes: Vec<Note>,
    pub count: usize,
}

fn rbx_value(value: &Variant, data_type: &DataType, database: &ReflectionDatabase) -> Option<Rbx> {
    match data_type {
        DataType::Enum(name) => {
            let Variant::Enum(item) = value else {
                return None;
            };
            let number = *database.enums.get(name)?.items.get(item.name())?;
            Some(Rbx::Enum(RbxEnum::from_u32(number)))
        }
        DataType::Value(kind) => Some(match (kind, value) {
            (VariantType::Bool, Variant::Bool(flag)) => Rbx::Bool(*flag),
            (VariantType::Float32, Variant::Number(number)) => Rbx::Float32(*number as f32),
            (VariantType::Float64, Variant::Number(number)) => Rbx::Float64(*number),
            (VariantType::Int32, Variant::Number(number)) => Rbx::Int32(*number as i32),
            (VariantType::Int64, Variant::Number(number)) => Rbx::Int64(*number as i64),
            (VariantType::String, Variant::String(text)) => Rbx::String(text.clone()),
            (VariantType::Vector3, Variant::Vector3(vector)) => {
                let vector = vector.to_vec3();
                Rbx::Vector3(RbxVector3::new(vector.x, vector.y, vector.z))
            }
            (VariantType::Vector2, Variant::Vector2(vector)) => {
                let vector = vector.to_vec2();
                Rbx::Vector2(RbxVector2::new(vector.x, vector.y))
            }
            (VariantType::CFrame, Variant::CFrame(value)) => Rbx::CFrame(rbx_cframe(value)),
            (VariantType::Color3, Variant::Color3(color)) => Rbx::Color3(RbxColor3::new(color.r, color.g, color.b)),
            (VariantType::Color3uint8, Variant::Color3(color)) => {
                let byte = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
                Rbx::Color3uint8(Color3uint8::new(byte(color.r), byte(color.g), byte(color.b)))
            }
            (VariantType::UDim, Variant::UDim(value)) => Rbx::UDim(RbxUDim::new(value.scale, value.offset.round() as i32)),
            (VariantType::UDim2, Variant::UDim2(value)) => {
                let [x_scale, x_offset, y_scale, y_offset] = value.components();
                Rbx::UDim2(RbxUDim2::new(RbxUDim::new(x_scale, x_offset.round() as i32), RbxUDim::new(y_scale, y_offset.round() as i32)))
            }
            (VariantType::Rect, Variant::Rect(value)) => {
                let [min_x, min_y, max_x, max_y] = value.components();
                Rbx::Rect(RbxRect::new(RbxVector2::new(min_x, min_y), RbxVector2::new(max_x, max_y)))
            }
            (VariantType::ColorSequence, Variant::ColorSequence(sequence)) => Rbx::ColorSequence(RbxColorSequence {
                keypoints: sequence.keypoints.iter().map(|point| RbxColorKeypoint::new(point.time, RbxColor3::new(point.value.r, point.value.g, point.value.b))).collect(),
            }),
            (VariantType::NumberSequence, Variant::NumberSequence(sequence)) => Rbx::NumberSequence(RbxNumberSequence {
                keypoints: sequence.keypoints.iter().map(|point| RbxNumberKeypoint::new(point.time, point.value, point.envelope)).collect(),
            }),
            _ => return None,
        }),
        _ => None,
    }
}

fn rbx_attribute(value: &Variant) -> Option<Rbx> {
    Some(match value {
        Variant::Bool(flag) => Rbx::Bool(*flag),
        Variant::Number(number) => Rbx::Float64(*number),
        Variant::String(text) => Rbx::String(text.clone()),
        Variant::Vector3(vector) => {
            let vector = vector.to_vec3();
            Rbx::Vector3(RbxVector3::new(vector.x, vector.y, vector.z))
        }
        Variant::Color3(color) => Rbx::Color3(RbxColor3::new(color.r, color.g, color.b)),
        Variant::CFrame(value) => Rbx::CFrame(rbx_cframe(value)),
        _ => return None,
    })
}

struct Exporter<'a> {
    database: &'static ReflectionDatabase<'static>,
    read_source: &'a dyn Fn(&Instance) -> Option<String>,
    referents: HashMap<usize, Ref>,
    pending: Vec<(Ref, &'static str, Instance)>,
    notes: Vec<Note>,
    count: usize,
}

fn export_class(instance: &Instance) -> (Option<&'static str>, Option<(NoteKind, String)>) {
    let has_sink = instance.children().iter().any(|child| child.class_name() == "UISink");
    let class = instance.class_name();
    match class {
        "TextLabel" if has_sink => (Some("TextButton"), Some((NoteKind::Replaced, String::from("TextLabel with a UISink became a TextButton")))),
        "ImageLabel" if has_sink => (Some("ImageButton"), Some((NoteKind::Replaced, String::from("ImageLabel with a UISink became an ImageButton")))),
        "UISink" => (None, None),
        "Script" => {
            let server = instance.ancestors().any(|ancestor| ancestor.class_name() == "ServerScriptService");
            (Some(if server { "Script" } else { "LocalScript" }), Some((NoteKind::Script, String::from("the script was brought over but may not function: Shade APIs differ from Roblox's"))))
        }
        "ModuleScript" => (Some("ModuleScript"), Some((NoteKind::Script, String::from("the module was brought over but may not function: Shade APIs differ from Roblox's")))),
        "SyncFolder" => (Some("Folder"), None),
        "NaniteGroup" => (Some("Model"), Some((NoteKind::Replaced, String::from("NaniteGroup became a Model; its detail settings aren't exported")))),
        "InputSinkDetector" => (Some("ClickDetector"), Some((NoteKind::Replaced, String::from("InputSinkDetector became a ClickDetector")))),
        "Union" => (Some("Model"), Some((NoteKind::Replaced, String::from("the Union became a Model of its parts")))),
        "MeshPart" | "EditableMesh" => (Some("MeshPart"), Some((NoteKind::Emptied, String::from("the mesh isn't exported; set MeshId in Roblox")))),
        "Sound" | "ImageLabel" | "VideoFrame" => (Some(class), None),
        _ => match rbx_reflection_database::get().ok().and_then(|database| database.classes.get(class)) {
            Some(descriptor) => (Some(descriptor.name), None),
            None => (None, None),
        },
    }
}

impl Exporter<'_> {
    fn build(&mut self, instance: &Instance, path: &str) -> Option<InstanceBuilder> {
        let (class, note) = export_class(instance);
        let path = if path.is_empty() { instance.name() } else { format!("{path}.{}", instance.name()) };
        let Some(class) = class else {
            if instance.class_name() != "UISink" {
                let has_children = !instance.children().is_empty();
                if has_children {
                    self.notes.push(Note { kind: NoteKind::Skipped, path: path.clone(), message: format!("{} doesn't exist in Roblox; it became a Folder", instance.class_name()) });
                    return self.finish(instance, InstanceBuilder::new("Folder").with_name(instance.name()), "Folder", &path);
                }
                self.notes.push(Note { kind: NoteKind::Skipped, path, message: format!("{} doesn't exist in Roblox and was left out", instance.class_name()) });
            }
            return None;
        };
        if let Some((kind, message)) = note {
            self.notes.push(Note { kind, path: path.clone(), message });
        }
        let mut builder = InstanceBuilder::new(class).with_name(instance.name());
        let shade_class = instance.class();
        for property in shade_class.all_properties() {
            let name = property.name;
            if matches!(name, "Name" | "Parent" | "Archivable" | "SourcePath") {
                continue;
            }
            let Some(descriptor) = find_property(self.database, class, name) else {
                continue;
            };
            let value = (property.get)(instance);
            if let (DataType::Value(VariantType::Ref), Variant::Instance(Some(target))) = (&descriptor.data_type, &value) {
                self.pending.push((builder.referent(), descriptor.name, target.clone()));
                continue;
            }
            if let Some(converted) = rbx_value(&value, &descriptor.data_type, self.database) {
                builder.add_property(descriptor.name, converted);
            }
        }
        if matches!(class, "Script" | "LocalScript" | "ModuleScript") {
            builder.add_property("Source", (self.read_source)(instance).unwrap_or_default());
            if let Ok(Variant::Bool(enabled)) = instance.get_property("Enabled") {
                builder.add_property("Disabled", !enabled);
            }
        }
        if class == "Model"
            && let Ok(Variant::CFrame(pivot)) = instance.get_property("WorldPivot")
        {
            builder.add_property("WorldPivotData", Rbx::OptionalCFrame(Some(rbx_cframe(&pivot))));
        }
        self.finish(instance, builder, class, &path)
    }

    fn finish(&mut self, instance: &Instance, mut builder: InstanceBuilder, _class: &str, path: &str) -> Option<InstanceBuilder> {
        let mut attributes = Attributes::new();
        for (name, value) in instance.attributes() {
            if let Some(value) = rbx_attribute(&value) {
                attributes.insert(name, value);
            }
        }
        if !attributes.is_empty() {
            builder.add_property("Attributes", attributes);
        }
        let tags = instance.tags();
        if !tags.is_empty() {
            let mut list = Tags::new();
            for tag in &tags {
                list.push(tag);
            }
            builder.add_property("Tags", list);
        }
        self.referents.insert(instance.ptr_id(), builder.referent());
        self.count += 1;
        let part = instance.is_a("BasePart");
        for child in instance.children() {
            if let Some(mut built) = self.build(&child, path) {
                if part && child.class_name() == "Trail" {
                    for (index, property) in ["Point0", "Point1"].into_iter().enumerate() {
                        let Ok(Variant::Vector3(point)) = child.get_property(property) else {
                            continue;
                        };
                        let attachment = InstanceBuilder::new("Attachment")
                            .with_name(format!("{}Attachment{index}", child.name()))
                            .with_property("CFrame", Rbx::CFrame(rbx_cframe(&CFrame::new(point))));
                        built.add_property(format!("Attachment{index}"), Rbx::Ref(attachment.referent()));
                        builder.add_child(attachment);
                    }
                }
                builder.add_child(built);
            }
        }
        Some(builder)
    }
}

pub fn export(instances: &[Instance], read_source: &dyn Fn(&Instance) -> Option<String>, xml: bool) -> Result<Exported, String> {
    let mut exporter = Exporter { database: database()?, read_source, referents: HashMap::new(), pending: Vec::new(), notes: Vec::new(), count: 0 };
    let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
    let root = dom.root_ref();
    let mut tops = Vec::new();
    for instance in instances {
        if let Some(builder) = exporter.build(instance, "") {
            tops.push(dom.insert(root, builder));
        }
    }
    if tops.is_empty() {
        return Err(String::from("nothing in the selection can be exported to Roblox"));
    }
    for (holder, property, target) in std::mem::take(&mut exporter.pending) {
        if let Some(target) = exporter.referents.get(&target.ptr_id())
            && let Some(item) = dom.get_by_ref_mut(holder)
        {
            item.properties.insert(rbx_dom_weak::ustr(property), Rbx::Ref(*target));
        }
    }
    let mut bytes = Vec::new();
    if xml {
        rbx_xml::to_writer_default(&mut bytes, &dom, &tops).map_err(|error| format!("could not write the Roblox file: {error}"))?;
    } else {
        rbx_binary::to_writer(&mut bytes, &dom, &tops).map_err(|error| format!("could not write the Roblox file: {error}"))?;
    }
    exporter.notes.sort_by(|a, b| a.kind.cmp(&b.kind).then_with(|| a.path.cmp(&b.path)));
    Ok(Exported { bytes, notes: exporter.notes, count: exporter.count })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roblox_models_round_trip() {
        let model = Instance::new("Model").unwrap();
        model.set_name("Tower").unwrap();
        let part = Instance::new("Part").unwrap();
        part.set_name("Base").unwrap();
        part.set_property("Size", Variant::Vector3(Vector3::new(4.0, 1.0, 2.0))).unwrap();
        part.set_property("Color", Variant::Color3(Color3::new(1.0, 0.0, 0.0))).unwrap();
        part.set_property("Anchored", Variant::Bool(true)).unwrap();
        part.set_attribute("Health", Variant::Number(50.0)).unwrap();
        part.add_tag("Spawn").unwrap();
        part.set_parent(Some(&model)).unwrap();
        model.set_property("PrimaryPart", Variant::Instance(Some(part.clone()))).unwrap();
        let gui = Instance::new("ScreenGui").unwrap();
        let button = Instance::new("TextLabel").unwrap();
        button.set_name("Play").unwrap();
        button.set_property("Text", Variant::String("Play".into())).unwrap();
        button.set_parent(Some(&gui)).unwrap();
        Instance::new("UISink").unwrap().set_parent(Some(&button)).unwrap();
        let script = Instance::new("Script").unwrap();
        script.set_name("Boot").unwrap();
        script.set_parent(Some(&model)).unwrap();
        let exported = export(&[model, gui], &|_| Some(String::from("print('hi')")), false).unwrap();
        assert!(exported.bytes.starts_with(b"<roblox!"));
        let dom = decode(&exported.bytes).unwrap();
        let classes: Vec<String> = dom.descendants().map(|item| item.class.to_string()).collect();
        assert!(classes.contains(&String::from("TextButton")), "{classes:?}");
        assert!(classes.contains(&String::from("LocalScript")), "{classes:?}");
        let imported = import(&exported.bytes, "test.rbxm".into()).unwrap();
        let tower = imported.roots.iter().find(|root| root.instance.name() == "Tower").unwrap();
        assert_eq!(tower.destination, Destination::Workspace);
        let base = tower.instance.find_first_child("Base", false).unwrap();
        assert_eq!(base.get_property("Size").unwrap(), Variant::Vector3(Vector3::new(4.0, 1.0, 2.0)));
        assert_eq!(base.get_property("Anchored").unwrap(), Variant::Bool(true));
        assert_eq!(base.attribute("Health"), Some(Variant::Number(50.0)));
        assert!(base.has_tag("Spawn"));
        assert_eq!(tower.instance.get_property("PrimaryPart").unwrap(), Variant::Instance(Some(base.clone())));
        let ui = imported.roots.iter().find(|root| root.instance.class_name() == "ScreenGui").unwrap();
        assert_eq!(ui.destination, Destination::GameUI);
        let play = ui.instance.find_first_child("Play", false).unwrap();
        assert_eq!(play.class_name(), "TextLabel");
        assert!(play.find_first_child_of_class("UISink").is_some());
        assert_eq!(imported.sources.len(), 1);
        assert_eq!(imported.sources[0].1, "print('hi')");
        assert!(imported.notes.iter().any(|note| note.kind == NoteKind::Script));
    }

    #[test]
    fn roblox_files_degrade_gracefully() {
        use rbx_dom_weak::types::{ContentId, Tags};
        let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
        let root = dom.root_ref();
        let workspace = dom.insert(root, InstanceBuilder::new("Workspace").with_name("Workspace"));
        let block = InstanceBuilder::new("Part").with_name("Floor").with_property("Size", RbxVector3::new(10.0, 1.0, 10.0)).with_property("CFrame", RbxCFrame::new(RbxVector3::new(0.0, 5.0, 0.0), Matrix3::identity()));
        let floor_ref = block.referent();
        let mut tags = Tags::new();
        tags.push("Ground");
        let car = InstanceBuilder::new("Model")
            .with_name("Car")
            .with_child(block.with_property("Tags", tags))
            .with_child(InstanceBuilder::new("MeshPart").with_name("Body").with_property("MeshId", ContentId::from("rbxassetid://123")))
            .with_child(InstanceBuilder::new("WedgePart").with_name("Ramp"))
            .with_child(InstanceBuilder::new("Sound").with_name("Horn").with_property("SoundId", ContentId::from("rbxassetid://456")))
            .with_child(InstanceBuilder::new("StringValue").with_name("Owner").with_property("Value", "Ann"))
            .with_child(InstanceBuilder::new("Humanoid").with_name("Humanoid"))
            .with_child(InstanceBuilder::new("Script").with_name("Drive").with_property("Source", "print('vroom')"));
        let car_ref = dom.insert(workspace, car);
        let body_ref = dom.get_by_ref(car_ref).unwrap().children()[1];
        dom.insert(car_ref, InstanceBuilder::new("WeldConstraint").with_name("Join").with_property("Part0", floor_ref).with_property("Part1", body_ref));
        dom.insert(car_ref, InstanceBuilder::new("Attachment").with_name("Holder").with_child(InstanceBuilder::new("Folder").with_name("Inside")));
        let gui = dom.insert(root, InstanceBuilder::new("StarterGui").with_name("StarterGui"));
        dom.insert(
            gui,
            InstanceBuilder::new("ScreenGui")
                .with_name("Menu")
                .with_child(InstanceBuilder::new("TextButton").with_name("Play").with_property("Text", "Play"))
                .with_child(InstanceBuilder::new("ImageLabel").with_name("Logo").with_property("Image", ContentId::from("rbxassetid://789")))
                .with_child(InstanceBuilder::new("TextBox").with_name("Name")),
        );
        let top: Vec<Ref> = dom.root().children().to_vec();
        let mut bytes = Vec::new();
        rbx_binary::to_writer(&mut bytes, &dom, &top).unwrap();
        let imported = import(&bytes, "place.rbxl".into()).unwrap();
        let car = imported.roots.iter().find(|root| root.instance.name() == "Car").unwrap();
        assert_eq!(car.destination, Destination::Workspace);
        let car = &car.instance;
        assert_eq!(car.find_first_child("Body", false).unwrap().class_name(), "Part");
        let ramp = car.find_first_child("Ramp", false).unwrap();
        assert_eq!(ramp.get_property("Shape").unwrap(), Variant::Enum(shade_core::enums::PART_SHAPE.item_by_name("Wedge").unwrap()));
        assert_eq!(car.find_first_child("Horn", false).unwrap().class_name(), "Sound");
        assert_eq!(car.find_first_child("Owner", false).unwrap().attribute("Value"), Some(Variant::String("Ann".into())));
        assert!(car.find_first_child("Humanoid", false).is_none());
        assert!(car.find_first_child("Holder", false).is_none());
        assert_eq!(car.find_first_child("Inside", false).unwrap().class_name(), "Folder");
        assert!(car.find_first_child("Floor", false).unwrap().has_tag("Ground"));
        let weld = car.find_first_child("Join", false).unwrap();
        assert_eq!(weld.class_name(), "Weld");
        assert_eq!(weld.get_property("Part1").unwrap(), Variant::Instance(car.find_first_child("Body", false)));
        let menu = imported.roots.iter().find(|root| root.instance.name() == "Menu").unwrap();
        assert_eq!(menu.destination, Destination::GameUI);
        let play = menu.instance.find_first_child("Play", false).unwrap();
        assert_eq!((play.class_name(), play.get_property("Text").unwrap()), ("TextLabel", Variant::String("Play".into())));
        assert!(play.find_first_child_of_class("UISink").is_some());
        let typing = menu.instance.find_first_child("Name", false).unwrap().find_first_child_of_class("UISink").unwrap();
        assert_eq!(typing.get_property("AllowFocus").unwrap(), Variant::Bool(true));
        let messages: Vec<String> = imported.notes.iter().map(|note| format!("{:?} {} {}", note.kind, note.path, note.message)).collect();
        let has = |needle: &str| messages.iter().any(|message| message.contains(needle));
        assert!(has("Script Workspace.Car.Drive Script was brought over but may not function"), "{messages:#?}");
        assert!(has("MeshPart became a block"), "{messages:#?}");
        assert!(has("the sound is empty"), "{messages:#?}");
        assert!(has("Logo the image is empty"), "{messages:#?}");
        assert!(has("Humanoid isn't supported"), "{messages:#?}");
        assert!(has("Workspace.Car.Holder Attachment isn't supported in Shade and was left out"), "{messages:#?}");
        assert_eq!(imported.sources[0].1, "print('vroom')");
    }

    #[test]
    fn roblox_trails_take_their_attachment_points() {
        let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
        let root = dom.root_ref();
        let workspace = dom.insert(root, InstanceBuilder::new("Workspace").with_name("Workspace"));
        let attachment = |name: &str, y: f32| InstanceBuilder::new("Attachment").with_name(name).with_property("CFrame", RbxCFrame::new(RbxVector3::new(0.0, y, 0.5), Matrix3::identity()));
        let tip = attachment("Tip", 3.0);
        let hilt = attachment("Hilt", 1.0);
        let (tip_ref, hilt_ref) = (tip.referent(), hilt.referent());
        let sword = dom.insert(workspace, InstanceBuilder::new("Part").with_name("Sword").with_child(tip).with_child(hilt));
        let fade = RbxNumberSequence { keypoints: vec![RbxNumberKeypoint::new(0.0, 0.0, 0.0), RbxNumberKeypoint::new(1.0, 1.0, 0.0)] };
        dom.insert(
            tip_ref,
            InstanceBuilder::new("Trail")
                .with_name("Swing")
                .with_property("Attachment0", tip_ref)
                .with_property("Attachment1", hilt_ref)
                .with_property("Lifetime", 0.4f32)
                .with_property("Transparency", fade)
                .with_property("FaceCamera", true),
        );
        let other = dom.insert(workspace, InstanceBuilder::new("Part").with_name("Other").with_child(attachment("Far", 0.0)));
        let far = dom.get_by_ref(other).unwrap().children()[0];
        dom.insert(workspace, InstanceBuilder::new("Trail").with_name("Split").with_property("Attachment0", tip_ref).with_property("Attachment1", far));
        let _ = sword;
        let top: Vec<Ref> = dom.root().children().to_vec();
        let mut bytes = Vec::new();
        rbx_binary::to_writer(&mut bytes, &dom, &top).unwrap();
        let imported = import(&bytes, "sword.rbxm".into()).unwrap();
        let sword = imported.roots.iter().find(|root| root.instance.name() == "Sword").unwrap().instance.clone();
        assert!(sword.find_first_child("Tip", false).is_none());
        let swing = sword.find_first_child("Swing", false).expect("the trail moves onto the attachments' part");
        assert_eq!(swing.class_name(), "Trail");
        assert_eq!(swing.get_property("Point0").unwrap(), Variant::Vector3(Vector3::new(0.0, 3.0, 0.5)));
        assert_eq!(swing.get_property("Point1").unwrap(), Variant::Vector3(Vector3::new(0.0, 1.0, 0.5)));
        assert_eq!(swing.get_property("Lifetime").unwrap(), Variant::Number(0.4f32 as f64));
        assert_eq!(swing.get_property("FaceCamera").unwrap(), Variant::Bool(true));
        assert_eq!(swing.get_property("Transparency").unwrap(), Variant::NumberSequence(NumberSequence::between(0.0, 1.0)));
        let split = imported.roots.iter().find(|root| root.instance.name() == "Split").unwrap().instance.clone();
        assert_eq!(split.get_property("Point0").unwrap(), Variant::Vector3(Vector3::new(0.0, 0.5, 0.0)));
        let messages: Vec<String> = imported.notes.iter().map(|note| format!("{:?} {} {}", note.kind, note.path, note.message)).collect();
        assert!(messages.iter().any(|message| message.contains("Workspace.Split the Trail's attachments aren't both on one part")), "{messages:#?}");
        assert!(!messages.iter().any(|message| message.contains("Sword.Tip ") || message.contains("Sword.Hilt ")), "{messages:#?}");
        assert!(messages.iter().any(|message| message.contains("Workspace.Other.Far Attachment isn't supported")), "{messages:#?}");

        let exported = export(&[sword], &|_| None, false).unwrap();
        let dom = decode(&exported.bytes).unwrap();
        let trail = dom.descendants().find(|item| item.class.as_str() == "Trail").unwrap();
        let Some(Rbx::Ref(first)) = trail.properties.get(&rbx_dom_weak::ustr("Attachment0")) else {
            panic!("the exported trail links Attachment0");
        };
        let first = dom.get_by_ref(*first).unwrap();
        assert_eq!(first.class.as_str(), "Attachment");
        assert_eq!(dom.get_by_ref(first.parent()).unwrap().class.as_str(), "Part");
        let Some(Rbx::CFrame(offset)) = first.properties.get(&rbx_dom_weak::ustr("CFrame")) else {
            panic!("the attachment carries its offset");
        };
        assert_eq!(v3(offset.position), Vector3::new(0.0, 3.0, 0.5));
        let reimported = import(&exported.bytes, "again.rbxm".into()).unwrap();
        let again = reimported.roots[0].instance.find_first_child("Swing", false).unwrap();
        assert_eq!(again.get_property("Point1").unwrap(), Variant::Vector3(Vector3::new(0.0, 1.0, 0.5)));
    }
}
