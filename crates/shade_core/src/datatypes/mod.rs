mod cframe;
mod color3;
mod rect;
mod sequence;
mod udim;
mod vector2;
mod vector3;

pub use cframe::CFrame;
pub use color3::Color3;
pub use rect::Rect;
pub use sequence::{ColorSequence, ColorSequenceKeypoint, NumberSequence, NumberSequenceKeypoint};
pub use udim::{UDim, UDim2};
pub use vector2::Vector2;
pub use vector3::Vector3;

pub fn sequence_limit() -> usize {
    sequence::MAX_KEYPOINTS
}
