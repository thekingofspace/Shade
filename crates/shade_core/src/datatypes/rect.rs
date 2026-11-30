use std::fmt;

use super::Vector2;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub min: Vector2,
    pub max: Vector2,
}

impl Rect {
    pub const ZERO: Self = Self::new(Vector2::ZERO, Vector2::ZERO);

    pub const fn new(min: Vector2, max: Vector2) -> Self {
        Self { min, max }
    }

    pub const fn from_components(min_x: f32, min_y: f32, max_x: f32, max_y: f32) -> Self {
        Self::new(Vector2::new(min_x, min_y), Vector2::new(max_x, max_y))
    }

    pub fn width(&self) -> f32 {
        self.max.x - self.min.x
    }

    pub fn height(&self) -> f32 {
        self.max.y - self.min.y
    }

    pub fn components(&self) -> [f32; 4] {
        [self.min.x, self.min.y, self.max.x, self.max.y]
    }

    pub fn is_empty(&self) -> bool {
        self.width() <= 0.0 || self.height() <= 0.0
    }
}

impl fmt::Display for Rect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}, {}, {}, {}", self.min.x, self.min.y, self.max.x, self.max.y)
    }
}
