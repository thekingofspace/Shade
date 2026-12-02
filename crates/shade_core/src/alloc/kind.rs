use crate::enums::{Allocation, ShadeEnum};

pub type Kind = Allocation;

pub const KIND_COUNT: usize = 18;
pub const MAX_LANES: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Float64,
    Float32,
    Integer,
    Boolean,
    Data,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ValueFault {
    NotInteger,
    Range { min: f64, max: f64 },
}

#[derive(Debug)]
pub struct Component {
    pub name: &'static str,
    pub offset: usize,
    pub kind: Kind,
}

const fn component(name: &'static str, offset: usize, kind: Kind) -> Component {
    Component { name, offset, kind }
}

const VECTOR2: &[Component] = &[component("X", 0, Kind::F32), component("Y", 4, Kind::F32)];
const VECTOR3: &[Component] = &[component("X", 0, Kind::F32), component("Y", 4, Kind::F32), component("Z", 8, Kind::F32)];
const COLOR3: &[Component] = &[component("R", 0, Kind::F32), component("G", 4, Kind::F32), component("B", 8, Kind::F32)];
const UDIM: &[Component] = &[component("Scale", 0, Kind::F32), component("Offset", 4, Kind::F32)];
const UDIM2: &[Component] = &[component("X", 0, Kind::UDim), component("Y", 8, Kind::UDim)];
const RECT: &[Component] = &[component("Min", 0, Kind::Vector2), component("Max", 8, Kind::Vector2)];
const RAY: &[Component] = &[component("Origin", 0, Kind::Vector3), component("Direction", 12, Kind::Vector3)];
const CFRAME: &[Component] = &[
    component("Position", 0, Kind::Vector3),
    component("X", 0, Kind::F32),
    component("Y", 4, Kind::F32),
    component("Z", 8, Kind::F32),
    component("R00", 12, Kind::F32),
    component("R01", 16, Kind::F32),
    component("R02", 20, Kind::F32),
    component("R10", 24, Kind::F32),
    component("R11", 28, Kind::F32),
    component("R12", 32, Kind::F32),
    component("R20", 36, Kind::F32),
    component("R21", 40, Kind::F32),
    component("R22", 44, Kind::F32),
];

const CFRAME_IDENTITY: [f32; 12] = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];

#[inline]
pub fn chunk<const N: usize>(bytes: &[u8], at: usize) -> Option<[u8; N]> {
    bytes.get(at..)?.first_chunk::<N>().copied()
}

pub fn number_text(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

impl Allocation {
    pub const ALL: [Allocation; KIND_COUNT] = [
        Kind::Number,
        Kind::F64,
        Kind::F32,
        Kind::I8,
        Kind::I16,
        Kind::I32,
        Kind::U8,
        Kind::U16,
        Kind::U32,
        Kind::Boolean,
        Kind::Vector2,
        Kind::Vector3,
        Kind::Color3,
        Kind::CFrame,
        Kind::UDim,
        Kind::UDim2,
        Kind::Rect,
        Kind::Ray,
    ];

    #[inline]
    pub fn index(self) -> usize {
        self.value() as usize
    }

    pub fn from_index(index: usize) -> Option<Self> {
        Self::ALL.get(index).copied()
    }

    #[inline]
    pub fn size(self) -> usize {
        match self {
            Kind::Number | Kind::F64 => 8,
            Kind::F32 | Kind::I32 | Kind::U32 => 4,
            Kind::I16 | Kind::U16 => 2,
            Kind::I8 | Kind::U8 | Kind::Boolean => 1,
            other => other.lanes() * 4,
        }
    }

    #[inline]
    pub fn lanes(self) -> usize {
        match self {
            Kind::Vector2 | Kind::UDim => 2,
            Kind::Vector3 | Kind::Color3 => 3,
            Kind::UDim2 | Kind::Rect => 4,
            Kind::Ray => 6,
            Kind::CFrame => 12,
            _ => 0,
        }
    }

    #[inline]
    pub fn class(self) -> Class {
        match self {
            Kind::Number | Kind::F64 => Class::Float64,
            Kind::F32 => Class::Float32,
            Kind::I8 | Kind::I16 | Kind::I32 | Kind::U8 | Kind::U16 | Kind::U32 => Class::Integer,
            Kind::Boolean => Class::Boolean,
            _ => Class::Data,
        }
    }

    #[inline]
    pub fn is_number(self) -> bool {
        matches!(self.class(), Class::Float64 | Class::Float32 | Class::Integer)
    }

    pub fn components(self) -> &'static [Component] {
        match self {
            Kind::Vector2 => VECTOR2,
            Kind::Vector3 => VECTOR3,
            Kind::Color3 => COLOR3,
            Kind::UDim => UDIM,
            Kind::UDim2 => UDIM2,
            Kind::Rect => RECT,
            Kind::Ray => RAY,
            Kind::CFrame => CFRAME,
            _ => &[],
        }
    }

    pub fn name(self) -> &'static str {
        <Self as ShadeEnum>::descriptor().items.get(self.index()).map_or("Number", |item| item.name)
    }

    pub fn value_type(self) -> &'static str {
        match self.class() {
            Class::Boolean => "boolean",
            Class::Data => self.name(),
            _ => "number",
        }
    }

    pub fn item_name(self) -> String {
        format!("Enum.Allocation.{}", self.name())
    }

    pub fn integer_range(self) -> (f64, f64) {
        match self {
            Kind::I8 => (i8::MIN as f64, i8::MAX as f64),
            Kind::I16 => (i16::MIN as f64, i16::MAX as f64),
            Kind::I32 => (i32::MIN as f64, i32::MAX as f64),
            Kind::U8 => (0.0, u8::MAX as f64),
            Kind::U16 => (0.0, u16::MAX as f64),
            Kind::U32 => (0.0, u32::MAX as f64),
            _ => (f64::NEG_INFINITY, f64::INFINITY),
        }
    }

    #[inline]
    pub fn encode_number(self, value: f64) -> Result<([u8; 8], usize), ValueFault> {
        let mut out = [0u8; 8];
        let size = self.size();
        match self.class() {
            Class::Float64 => out = value.to_ne_bytes(),
            Class::Float32 => {
                let narrow = value as f32;
                if narrow.is_infinite() && value.is_finite() {
                    return Err(ValueFault::Range { min: -(f32::MAX as f64), max: f32::MAX as f64 });
                }
                out[..4].copy_from_slice(&narrow.to_ne_bytes());
            }
            Class::Integer => {
                if value.fract() != 0.0 || value.is_nan() {
                    return Err(ValueFault::NotInteger);
                }
                let (min, max) = self.integer_range();
                if value < min || value > max {
                    return Err(ValueFault::Range { min, max });
                }
                match self {
                    Kind::I8 => out[..1].copy_from_slice(&(value as i8).to_ne_bytes()),
                    Kind::I16 => out[..2].copy_from_slice(&(value as i16).to_ne_bytes()),
                    Kind::I32 => out[..4].copy_from_slice(&(value as i32).to_ne_bytes()),
                    Kind::U8 => out[0] = value as u8,
                    Kind::U16 => out[..2].copy_from_slice(&(value as u16).to_ne_bytes()),
                    _ => out[..4].copy_from_slice(&(value as u32).to_ne_bytes()),
                }
            }
            _ => return Err(ValueFault::NotInteger),
        }
        Ok((out, size))
    }

    #[inline]
    pub fn decode_number(self, bytes: &[u8], at: usize) -> Option<f64> {
        Some(match self {
            Kind::Number | Kind::F64 => f64::from_ne_bytes(chunk::<8>(bytes, at)?),
            Kind::F32 => f32::from_ne_bytes(chunk::<4>(bytes, at)?) as f64,
            Kind::I8 => *bytes.get(at)? as i8 as f64,
            Kind::U8 => *bytes.get(at)? as f64,
            Kind::I16 => i16::from_ne_bytes(chunk::<2>(bytes, at)?) as f64,
            Kind::U16 => u16::from_ne_bytes(chunk::<2>(bytes, at)?) as f64,
            Kind::I32 => i32::from_ne_bytes(chunk::<4>(bytes, at)?) as f64,
            Kind::U32 => u32::from_ne_bytes(chunk::<4>(bytes, at)?) as f64,
            _ => return None,
        })
    }

    #[inline]
    pub fn decode_lanes(self, bytes: &[u8], at: usize) -> Option<[f32; MAX_LANES]> {
        let lanes = self.lanes();
        let slice = bytes.get(at..)?.get(..lanes * 4)?;
        let mut out = [0f32; MAX_LANES];
        for (lane, raw) in out.iter_mut().zip(slice.chunks_exact(4)) {
            *lane = f32::from_ne_bytes([raw[0], raw[1], raw[2], raw[3]]);
        }
        Some(out)
    }

    #[inline]
    pub fn encode_lanes(self, lanes: &[f32], out: &mut [u8]) -> bool {
        let count = self.lanes();
        let (Some(lanes), Some(out)) = (lanes.get(..count), out.get_mut(..count * 4)) else {
            return false;
        };
        for (lane, raw) in lanes.iter().zip(out.chunks_exact_mut(4)) {
            raw.copy_from_slice(&lane.to_ne_bytes());
        }
        true
    }

    pub fn write_default(self, out: &mut [u8]) {
        let size = self.size();
        let Some(out) = out.get_mut(..size) else {
            return;
        };
        if self == Kind::CFrame {
            self.encode_lanes(&CFRAME_IDENTITY, out);
        } else {
            out.fill(0);
        }
    }

    pub fn zero_default(self) -> bool {
        self != Kind::CFrame
    }
}
