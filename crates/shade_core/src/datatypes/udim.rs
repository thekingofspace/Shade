use std::fmt;
use std::ops::{Add, Neg, Sub};

use serde::{Deserialize, Serialize};

use super::Vector2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UDim {
    pub scale: f32,
    pub offset: f32,
}

impl UDim {
    pub const ZERO: Self = Self::new(0.0, 0.0);

    pub const fn new(scale: f32, offset: f32) -> Self {
        Self { scale, offset }
    }

    pub fn resolve(self, length: f32) -> f32 {
        self.scale * length + self.offset
    }

    pub fn lerp(self, goal: Self, alpha: f32) -> Self {
        Self::new(self.scale + (goal.scale - self.scale) * alpha, self.offset + (goal.offset - self.offset) * alpha)
    }
}

impl Add for UDim {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self::new(self.scale + other.scale, self.offset + other.offset)
    }
}

impl Sub for UDim {
    type Output = Self;

    fn sub(self, other: Self) -> Self {
        Self::new(self.scale - other.scale, self.offset - other.offset)
    }
}

impl Neg for UDim {
    type Output = Self;

    fn neg(self) -> Self {
        Self::new(-self.scale, -self.offset)
    }
}

impl fmt::Display for UDim {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}, {}", self.scale, self.offset)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UDim2 {
    pub x: UDim,
    pub y: UDim,
}

impl UDim2 {
    pub const ZERO: Self = Self::new(UDim::ZERO, UDim::ZERO);

    pub const fn new(x: UDim, y: UDim) -> Self {
        Self { x, y }
    }

    pub const fn from_components(x_scale: f32, x_offset: f32, y_scale: f32, y_offset: f32) -> Self {
        Self::new(UDim::new(x_scale, x_offset), UDim::new(y_scale, y_offset))
    }

    pub const fn from_scale(x: f32, y: f32) -> Self {
        Self::from_components(x, 0.0, y, 0.0)
    }

    pub const fn from_offset(x: f32, y: f32) -> Self {
        Self::from_components(0.0, x, 0.0, y)
    }

    pub fn resolve(self, container: Vector2) -> Vector2 {
        Vector2::new(self.x.resolve(container.x), self.y.resolve(container.y))
    }

    pub fn lerp(self, goal: Self, alpha: f32) -> Self {
        Self::new(self.x.lerp(goal.x, alpha), self.y.lerp(goal.y, alpha))
    }

    pub fn components(self) -> [f32; 4] {
        [self.x.scale, self.x.offset, self.y.scale, self.y.offset]
    }
}

impl Add for UDim2 {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y)
    }
}

impl Sub for UDim2 {
    type Output = Self;

    fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y)
    }
}

impl Neg for UDim2 {
    type Output = Self;

    fn neg(self) -> Self {
        Self::new(-self.x, -self.y)
    }
}

impl fmt::Display for UDim2 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{{{}}}, {{{}}}", self.x, self.y)
    }
}
