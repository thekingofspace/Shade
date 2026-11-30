use std::fmt;
use std::ops::{Add, Div, Mul, Neg, Sub};

use bevy::math::Vec2;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Vector2 {
    pub x: f32,
    pub y: f32,
}

impl Vector2 {
    pub const ZERO: Self = Self::new(0.0, 0.0);
    pub const ONE: Self = Self::new(1.0, 1.0);
    pub const X_AXIS: Self = Self::new(1.0, 0.0);
    pub const Y_AXIS: Self = Self::new(0.0, 1.0);

    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn to_vec2(self) -> Vec2 {
        Vec2::new(self.x, self.y)
    }

    pub fn from_vec2(value: Vec2) -> Self {
        Self::new(value.x, value.y)
    }

    pub fn magnitude(self) -> f32 {
        self.to_vec2().length()
    }

    pub fn unit(self) -> Self {
        Self::from_vec2(self.to_vec2().normalize_or_zero())
    }

    pub fn dot(self, other: Self) -> f32 {
        self.to_vec2().dot(other.to_vec2())
    }

    pub fn cross(self, other: Self) -> f32 {
        self.x * other.y - self.y * other.x
    }

    pub fn lerp(self, goal: Self, alpha: f32) -> Self {
        self + (goal - self) * alpha
    }

    pub fn abs(self) -> Self {
        Self::from_vec2(self.to_vec2().abs())
    }

    pub fn floor(self) -> Self {
        Self::from_vec2(self.to_vec2().floor())
    }

    pub fn ceil(self) -> Self {
        Self::from_vec2(self.to_vec2().ceil())
    }

    pub fn max(self, other: Self) -> Self {
        Self::from_vec2(self.to_vec2().max(other.to_vec2()))
    }

    pub fn min(self, other: Self) -> Self {
        Self::from_vec2(self.to_vec2().min(other.to_vec2()))
    }

    pub fn fuzzy_eq(self, other: Self, epsilon: f32) -> bool {
        (self.x - other.x).abs() <= epsilon && (self.y - other.y).abs() <= epsilon
    }
}

impl Add for Vector2 {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y)
    }
}

impl Sub for Vector2 {
    type Output = Self;

    fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y)
    }
}

impl Mul for Vector2 {
    type Output = Self;

    fn mul(self, other: Self) -> Self {
        Self::new(self.x * other.x, self.y * other.y)
    }
}

impl Mul<f32> for Vector2 {
    type Output = Self;

    fn mul(self, scalar: f32) -> Self {
        Self::new(self.x * scalar, self.y * scalar)
    }
}

impl Div for Vector2 {
    type Output = Self;

    fn div(self, other: Self) -> Self {
        Self::new(self.x / other.x, self.y / other.y)
    }
}

impl Neg for Vector2 {
    type Output = Self;

    fn neg(self) -> Self {
        Self::new(-self.x, -self.y)
    }
}

impl fmt::Display for Vector2 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}, {}", self.x, self.y)
    }
}
