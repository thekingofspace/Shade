use std::fmt;
use std::ops::{Add, Div, Mul, Neg, Sub};

use bevy::math::Vec3;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Vector3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vector3 {
    pub const ZERO: Self = Self::new(0.0, 0.0, 0.0);
    pub const ONE: Self = Self::new(1.0, 1.0, 1.0);
    pub const X_AXIS: Self = Self::new(1.0, 0.0, 0.0);
    pub const Y_AXIS: Self = Self::new(0.0, 1.0, 0.0);
    pub const Z_AXIS: Self = Self::new(0.0, 0.0, 1.0);

    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    pub fn to_vec3(self) -> Vec3 {
        Vec3::new(self.x, self.y, self.z)
    }

    pub fn from_vec3(value: Vec3) -> Self {
        Self::new(value.x, value.y, value.z)
    }

    pub fn magnitude(self) -> f32 {
        self.to_vec3().length()
    }

    pub fn unit(self) -> Self {
        self / self.magnitude()
    }

    pub fn dot(self, other: Self) -> f32 {
        self.to_vec3().dot(other.to_vec3())
    }

    pub fn cross(self, other: Self) -> Self {
        Self::from_vec3(self.to_vec3().cross(other.to_vec3()))
    }

    pub fn lerp(self, goal: Self, alpha: f32) -> Self {
        self + (goal - self) * alpha
    }

    pub fn abs(self) -> Self {
        Self::from_vec3(self.to_vec3().abs())
    }

    pub fn ceil(self) -> Self {
        Self::from_vec3(self.to_vec3().ceil())
    }

    pub fn floor(self) -> Self {
        Self::from_vec3(self.to_vec3().floor())
    }

    pub fn sign(self) -> Self {
        let sign = |value: f32| {
            if value > 0.0 {
                1.0
            } else if value < 0.0 {
                -1.0
            } else {
                0.0
            }
        };
        Self::new(sign(self.x), sign(self.y), sign(self.z))
    }

    pub fn max(self, other: Self) -> Self {
        Self::from_vec3(self.to_vec3().max(other.to_vec3()))
    }

    pub fn min(self, other: Self) -> Self {
        Self::from_vec3(self.to_vec3().min(other.to_vec3()))
    }

    pub fn angle(self, other: Self, axis: Option<Self>) -> f32 {
        let angle = self.to_vec3().angle_between(other.to_vec3());
        match axis {
            Some(axis) if self.cross(other).dot(axis) < 0.0 => -angle,
            _ => angle,
        }
    }

    pub fn fuzzy_eq(self, other: Self, epsilon: f32) -> bool {
        (self.x - other.x).abs() <= epsilon
            && (self.y - other.y).abs() <= epsilon
            && (self.z - other.z).abs() <= epsilon
    }
}

impl From<Vec3> for Vector3 {
    fn from(value: Vec3) -> Self {
        Self::from_vec3(value)
    }
}

impl From<Vector3> for Vec3 {
    fn from(value: Vector3) -> Self {
        value.to_vec3()
    }
}

impl Add for Vector3 {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self::new(self.x + rhs.x, self.y + rhs.y, self.z + rhs.z)
    }
}

impl Sub for Vector3 {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self::new(self.x - rhs.x, self.y - rhs.y, self.z - rhs.z)
    }
}

impl Mul for Vector3 {
    type Output = Self;
    fn mul(self, rhs: Self) -> Self {
        Self::new(self.x * rhs.x, self.y * rhs.y, self.z * rhs.z)
    }
}

impl Mul<f32> for Vector3 {
    type Output = Self;
    fn mul(self, rhs: f32) -> Self {
        Self::new(self.x * rhs, self.y * rhs, self.z * rhs)
    }
}

impl Mul<Vector3> for f32 {
    type Output = Vector3;
    fn mul(self, rhs: Vector3) -> Vector3 {
        rhs * self
    }
}

impl Div for Vector3 {
    type Output = Self;
    fn div(self, rhs: Self) -> Self {
        Self::new(self.x / rhs.x, self.y / rhs.y, self.z / rhs.z)
    }
}

impl Div<f32> for Vector3 {
    type Output = Self;
    fn div(self, rhs: f32) -> Self {
        Self::new(self.x / rhs, self.y / rhs, self.z / rhs)
    }
}

impl Neg for Vector3 {
    type Output = Self;
    fn neg(self) -> Self {
        Self::new(-self.x, -self.y, -self.z)
    }
}

impl fmt::Display for Vector3 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}, {}, {}", self.x, self.y, self.z)
    }
}
