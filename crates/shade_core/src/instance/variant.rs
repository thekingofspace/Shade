use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{Instance, InstanceError};
use crate::datatypes::{CFrame, Color3, ColorSequence, ColorSequenceKeypoint, NumberSequence, NumberSequenceKeypoint, Rect, UDim, UDim2, Vector2, Vector3};
use crate::enums::{EnumDescriptor, EnumItem};

#[derive(Clone, Debug, PartialEq)]
pub enum Variant {
    Nil,
    Bool(bool),
    Number(f64),
    String(String),
    Vector3(Vector3),
    CFrame(CFrame),
    Color3(Color3),
    Vector2(Vector2),
    UDim(UDim),
    UDim2(UDim2),
    Rect(Rect),
    ColorSequence(ColorSequence),
    NumberSequence(NumberSequence),
    Enum(EnumItem),
    Instance(Option<Instance>),
    Uuid(Uuid),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetFilter {
    Image,
    Mesh,
    Shader,
    Animation,
    Audio,
    SoundGraph,
    TerrainGraph,
    Font,
    Video,
    Any,
}

impl AssetFilter {
    pub fn name(self) -> &'static str {
        match self {
            Self::Image => "Image",
            Self::Mesh => "Mesh",
            Self::Shader => "Shader",
            Self::Animation => "Animation",
            Self::Audio => "Audio",
            Self::SoundGraph => "SoundGraph",
            Self::TerrainGraph => "TerrainGraph",
            Self::Font => "Font",
            Self::Video => "Video",
            Self::Any => "Any",
        }
    }

    pub fn accepts(self, path: &str) -> bool {
        let file = path.split('#').next().unwrap_or(path);
        let extension = std::path::Path::new(file).extension().and_then(|extension| extension.to_str()).unwrap_or("").to_ascii_lowercase();
        match self {
            Self::Image => matches!(extension.as_str(), "png" | "jpg" | "jpeg" | "webp" | "bmp" | "tga" | "gif" | "hdr" | "exr"),
            Self::Mesh => crate::mesh::is_model_path(file),
            Self::Shader => matches!(extension.as_str(), "shad" | "shadcode"),
            Self::Animation => crate::animation::is_animation_path(path),
            Self::Audio => matches!(extension.as_str(), "wav" | "ogg" | "mp3" | "flac"),
            Self::SoundGraph => extension == crate::sound::graph::SOUND_GRAPH_EXTENSION,
            Self::TerrainGraph => extension == crate::voxel::terrain::TERRAIN_GRAPH_EXTENSION,
            Self::Font => matches!(extension.as_str(), "ttf" | "otf" | "ttc"),
            Self::Video => crate::video::media::is_video_path(file),
            Self::Any => true,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum PropertyKind {
    Bool,
    Number,
    String,
    Vector3,
    CFrame,
    Color3,
    Vector2,
    UDim,
    UDim2,
    Rect,
    ColorSequence,
    NumberSequence,
    Enum(&'static EnumDescriptor),
    Instance(&'static str),
    Uuid,
    Asset(AssetFilter),
}

impl PropertyKind {
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Bool => "bool",
            Self::Number => "number",
            Self::String => "string",
            Self::Vector3 => "Vector3",
            Self::CFrame => "CFrame",
            Self::Color3 => "Color3",
            Self::Vector2 => "Vector2",
            Self::UDim => "UDim",
            Self::UDim2 => "UDim2",
            Self::Rect => "Rect",
            Self::ColorSequence => "ColorSequence",
            Self::NumberSequence => "NumberSequence",
            Self::Enum(descriptor) => descriptor.name,
            Self::Instance(class) => class,
            Self::Uuid => "UUID",
            Self::Asset(_) => "AssetRef",
        }
    }
}

impl Variant {
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Nil => "nil",
            Self::Bool(_) => "bool",
            Self::Number(_) => "number",
            Self::String(_) => "string",
            Self::Vector3(_) => "Vector3",
            Self::CFrame(_) => "CFrame",
            Self::Color3(_) => "Color3",
            Self::Vector2(_) => "Vector2",
            Self::UDim(_) => "UDim",
            Self::UDim2(_) => "UDim2",
            Self::Rect(_) => "Rect",
            Self::ColorSequence(_) => "ColorSequence",
            Self::NumberSequence(_) => "NumberSequence",
            Self::Enum(_) => "EnumItem",
            Self::Instance(_) => "Instance",
            Self::Uuid(_) => "UUID",
        }
    }

    pub fn coerce(self, kind: PropertyKind) -> Result<Variant, String> {
        let mismatch = |value: &Variant| format!("{} expected, got {}", kind.type_name(), value.type_name());
        match (kind, self) {
            (PropertyKind::Bool, value @ Variant::Bool(_)) => Ok(value),
            (PropertyKind::Number, value @ Variant::Number(_)) => Ok(value),
            (PropertyKind::String, value @ Variant::String(_)) => Ok(value),
            (PropertyKind::Asset(_), value @ Variant::String(_)) => Ok(value),
            (PropertyKind::Asset(_), Variant::Nil) => Ok(Variant::String(String::new())),
            (PropertyKind::String, Variant::Number(number)) => Ok(Variant::String(number.to_string())),
            (PropertyKind::Vector3, value @ Variant::Vector3(_)) => Ok(value),
            (PropertyKind::CFrame, value @ Variant::CFrame(_)) => Ok(value),
            (PropertyKind::Color3, value @ Variant::Color3(_)) => Ok(value),
            (PropertyKind::Vector2, value @ Variant::Vector2(_)) => Ok(value),
            (PropertyKind::UDim, value @ Variant::UDim(_)) => Ok(value),
            (PropertyKind::UDim2, value @ Variant::UDim2(_)) => Ok(value),
            (PropertyKind::Rect, value @ Variant::Rect(_)) => Ok(value),
            (PropertyKind::ColorSequence, value @ Variant::ColorSequence(_)) => Ok(value),
            (PropertyKind::ColorSequence, Variant::Color3(color)) => Ok(Variant::ColorSequence(ColorSequence::constant(color))),
            (PropertyKind::NumberSequence, value @ Variant::NumberSequence(_)) => Ok(value),
            (PropertyKind::NumberSequence, Variant::Number(number)) => Ok(Variant::NumberSequence(NumberSequence::constant(number as f32))),
            (PropertyKind::Color3, Variant::String(hex)) => {
                Color3::from_hex(&hex).map(Variant::Color3).ok_or_else(|| format!("{hex} is not a hex color"))
            }
            (PropertyKind::Enum(descriptor), Variant::Enum(item)) if std::ptr::eq(item.enum_type(), descriptor) => {
                Ok(Variant::Enum(item))
            }
            (PropertyKind::Enum(descriptor), Variant::Enum(item)) if item.enum_type().name == descriptor.name => descriptor
                .item_by_name(item.name())
                .map(Variant::Enum)
                .ok_or_else(|| format!("{} is not a valid member of Enum.{}", item.name(), descriptor.name)),
            (PropertyKind::Enum(descriptor), Variant::Enum(item)) => Err(format!("Enum.{} expected, got {}", descriptor.name, item.full_name())),
            (PropertyKind::Enum(descriptor), Variant::String(name)) => descriptor
                .item_by_name(&name)
                .map(Variant::Enum)
                .ok_or_else(|| format!("{name} is not a valid member of Enum.{}", descriptor.name)),
            (PropertyKind::Enum(descriptor), Variant::Number(number)) => descriptor
                .item_by_value(number as u32)
                .map(Variant::Enum)
                .ok_or_else(|| format!("{number} is not a valid value of Enum.{}", descriptor.name)),
            (PropertyKind::Instance(_), Variant::Nil) => Ok(Variant::Instance(None)),
            (PropertyKind::Instance(_), Variant::Instance(None)) => Ok(Variant::Instance(None)),
            (PropertyKind::Instance(class), Variant::Instance(Some(instance))) => {
                if instance.is_a(class) {
                    Ok(Variant::Instance(Some(instance)))
                } else {
                    Err(format!("{class} expected, got {}", instance.class_name()))
                }
            }
            (PropertyKind::Uuid, value @ Variant::Uuid(_)) => Ok(value),
            (PropertyKind::Uuid, Variant::String(text)) => {
                Uuid::parse_str(&text).map(Variant::Uuid).map_err(|error| error.to_string())
            }
            (_, value) => Err(mismatch(&value)),
        }
    }

    pub fn bool_value(&self) -> Result<bool, InstanceError> {
        match self {
            Self::Bool(value) => Ok(*value),
            other => Err(InstanceError::invalid_value("bool", other)),
        }
    }

    pub fn number_value(&self) -> Result<f64, InstanceError> {
        match self {
            Self::Number(value) => Ok(*value),
            other => Err(InstanceError::invalid_value("number", other)),
        }
    }

    pub fn string_value(&self) -> Result<String, InstanceError> {
        match self {
            Self::String(value) => Ok(value.clone()),
            other => Err(InstanceError::invalid_value("string", other)),
        }
    }

    pub fn vector3_value(&self) -> Result<Vector3, InstanceError> {
        match self {
            Self::Vector3(value) => Ok(*value),
            other => Err(InstanceError::invalid_value("Vector3", other)),
        }
    }

    pub fn cframe_value(&self) -> Result<CFrame, InstanceError> {
        match self {
            Self::CFrame(value) => value.rigid().ok_or_else(|| {
                InstanceError::InvalidValue(String::from("CFrame has NaN or infinite components, or a rotation that has collapsed"))
            }),
            other => Err(InstanceError::invalid_value("CFrame", other)),
        }
    }

    pub fn color3_value(&self) -> Result<Color3, InstanceError> {
        match self {
            Self::Color3(value) => Ok(*value),
            other => Err(InstanceError::invalid_value("Color3", other)),
        }
    }

    pub fn vector2_value(&self) -> Result<Vector2, InstanceError> {
        match self {
            Self::Vector2(value) => Ok(*value),
            other => Err(InstanceError::invalid_value("Vector2", other)),
        }
    }

    pub fn udim_value(&self) -> Result<UDim, InstanceError> {
        match self {
            Self::UDim(value) => Ok(*value),
            other => Err(InstanceError::invalid_value("UDim", other)),
        }
    }

    pub fn udim2_value(&self) -> Result<UDim2, InstanceError> {
        match self {
            Self::UDim2(value) => Ok(*value),
            other => Err(InstanceError::invalid_value("UDim2", other)),
        }
    }

    pub fn rect_value(&self) -> Result<Rect, InstanceError> {
        match self {
            Self::Rect(value) => Ok(*value),
            other => Err(InstanceError::invalid_value("Rect", other)),
        }
    }

    pub fn color_sequence_value(&self) -> Result<ColorSequence, InstanceError> {
        match self {
            Self::ColorSequence(value) => Ok(value.clone()),
            Self::Color3(color) => Ok(ColorSequence::constant(*color)),
            other => Err(InstanceError::invalid_value("ColorSequence", other)),
        }
    }

    pub fn number_sequence_value(&self) -> Result<NumberSequence, InstanceError> {
        match self {
            Self::NumberSequence(value) => Ok(value.clone()),
            Self::Number(number) => Ok(NumberSequence::constant(*number as f32)),
            other => Err(InstanceError::invalid_value("NumberSequence", other)),
        }
    }

    pub fn enum_value(&self) -> Result<EnumItem, InstanceError> {
        match self {
            Self::Enum(value) => Ok(*value),
            other => Err(InstanceError::invalid_value("EnumItem", other)),
        }
    }

    pub fn instance_value(&self) -> Result<Option<Instance>, InstanceError> {
        match self {
            Self::Instance(value) => Ok(value.clone()),
            Self::Nil => Ok(None),
            other => Err(InstanceError::invalid_value("Instance", other)),
        }
    }

    pub fn lerp(&self, goal: &Variant, alpha: f64) -> Variant {
        match (self, goal) {
            (Self::Number(from), Self::Number(to)) => Self::Number(from + (to - from) * alpha),
            (Self::Vector3(from), Self::Vector3(to)) => Self::Vector3(from.lerp(*to, alpha as f32)),
            (Self::CFrame(from), Self::CFrame(to)) => Self::CFrame(from.lerp(to, alpha as f32)),
            (Self::Color3(from), Self::Color3(to)) => Self::Color3(from.lerp(*to, alpha as f32)),
            (Self::Vector2(from), Self::Vector2(to)) => Self::Vector2(from.lerp(*to, alpha as f32)),
            (Self::UDim(from), Self::UDim(to)) => Self::UDim(from.lerp(*to, alpha as f32)),
            (Self::UDim2(from), Self::UDim2(to)) => Self::UDim2(from.lerp(*to, alpha as f32)),
            (Self::Rect(from), Self::Rect(to)) => Self::Rect(Rect::new(from.min.lerp(to.min, alpha as f32), from.max.lerp(to.max, alpha as f32))),
            _ if alpha >= 1.0 => goal.clone(),
            _ => self.clone(),
        }
    }

    pub fn display(&self) -> String {
        match self {
            Self::Nil => "nil".into(),
            Self::Bool(value) => value.to_string(),
            Self::Number(value) => value.to_string(),
            Self::String(value) => value.clone(),
            Self::Vector3(value) => value.to_string(),
            Self::CFrame(value) => value.to_string(),
            Self::Color3(value) => value.to_string(),
            Self::Vector2(value) => value.to_string(),
            Self::UDim(value) => value.to_string(),
            Self::UDim2(value) => value.to_string(),
            Self::Rect(value) => value.to_string(),
            Self::ColorSequence(value) => value.to_string(),
            Self::NumberSequence(value) => value.to_string(),
            Self::Enum(value) => value.full_name(),
            Self::Instance(Some(instance)) => instance.full_name(),
            Self::Instance(None) => "nil".into(),
            Self::Uuid(value) => value.to_string(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value")]
pub enum SerializedValue {
    Bool(bool),
    Number(f64),
    String(String),
    Vector3([f32; 3]),
    CFrame([f32; 12]),
    Color3([f32; 3]),
    Vector2([f32; 2]),
    UDim([f32; 2]),
    UDim2([f32; 4]),
    Rect([f32; 4]),
    ColorSequence(Vec<[f32; 4]>),
    NumberSequence(Vec<[f32; 3]>),
    Enum(String),
    Instance(Option<Uuid>),
    Uuid(Uuid),
}

impl SerializedValue {
    pub fn from_variant(value: &Variant) -> Option<Self> {
        Some(match value {
            Variant::Nil => return None,
            Variant::Bool(value) => Self::Bool(*value),
            Variant::Number(value) => Self::Number(*value),
            Variant::String(value) => Self::String(value.clone()),
            Variant::Vector3(value) => Self::Vector3([value.x, value.y, value.z]),
            Variant::CFrame(value) => Self::CFrame(value.components()),
            Variant::Color3(value) => Self::Color3([value.r, value.g, value.b]),
            Variant::Vector2(value) => Self::Vector2([value.x, value.y]),
            Variant::UDim(value) => Self::UDim([value.scale, value.offset]),
            Variant::UDim2(value) => Self::UDim2(value.components()),
            Variant::Rect(value) => Self::Rect(value.components()),
            Variant::ColorSequence(value) => Self::ColorSequence(value.keypoints.iter().map(|keypoint| [keypoint.time, keypoint.value.r, keypoint.value.g, keypoint.value.b]).collect()),
            Variant::NumberSequence(value) => Self::NumberSequence(value.keypoints.iter().map(|keypoint| [keypoint.time, keypoint.value, keypoint.envelope]).collect()),
            Variant::Enum(value) => Self::Enum(value.name().to_string()),
            Variant::Instance(value) => Self::Instance(value.as_ref().map(Instance::uuid)),
            Variant::Uuid(value) => Self::Uuid(*value),
        })
    }

    pub fn into_variant(self, resolve: impl Fn(Uuid) -> Option<Instance>) -> Variant {
        match self {
            Self::Bool(value) => Variant::Bool(value),
            Self::Number(value) => Variant::Number(value),
            Self::String(value) => Variant::String(value),
            Self::Vector3([x, y, z]) => Variant::Vector3(Vector3::new(x, y, z)),
            Self::CFrame(components) => Variant::CFrame(CFrame::from_array(components)),
            Self::Color3([r, g, b]) => Variant::Color3(Color3::new(r, g, b)),
            Self::Vector2([x, y]) => Variant::Vector2(Vector2::new(x, y)),
            Self::UDim([scale, offset]) => Variant::UDim(UDim::new(scale, offset)),
            Self::UDim2([xs, xo, ys, yo]) => Variant::UDim2(UDim2::from_components(xs, xo, ys, yo)),
            Self::Rect([min_x, min_y, max_x, max_y]) => Variant::Rect(Rect::from_components(min_x, min_y, max_x, max_y)),
            Self::ColorSequence(keypoints) => {
                let keypoints = keypoints.into_iter().map(|[time, r, g, b]| ColorSequenceKeypoint { time, value: Color3::new(r, g, b) }).collect();
                ColorSequence::from_keypoints(keypoints).map(Variant::ColorSequence).unwrap_or_else(|_| Variant::ColorSequence(ColorSequence::default()))
            }
            Self::NumberSequence(keypoints) => {
                let keypoints = keypoints.into_iter().map(|[time, value, envelope]| NumberSequenceKeypoint { time, value, envelope }).collect();
                NumberSequence::from_keypoints(keypoints).map(Variant::NumberSequence).unwrap_or_else(|_| Variant::NumberSequence(NumberSequence::default()))
            }
            Self::Enum(name) => Variant::String(name),
            Self::Instance(uuid) => Variant::Instance(uuid.and_then(resolve)),
            Self::Uuid(value) => Variant::Uuid(value),
        }
    }
}
