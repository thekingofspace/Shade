use std::fmt;
use std::ops::{Add, Mul, Sub};

use bevy::math::{Mat3, Quat, Vec3};
use bevy::prelude::Transform;

use super::Vector3;

const GIMBAL_THRESHOLD: f32 = 0.999_999;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CFrame {
    pub position: Vec3,
    pub rotation: Mat3,
}

impl Default for CFrame {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl CFrame {
    pub const IDENTITY: Self = Self { position: Vec3::ZERO, rotation: Mat3::IDENTITY };

    pub fn new(position: Vector3) -> Self {
        Self { position: position.to_vec3(), rotation: Mat3::IDENTITY }
    }

    pub fn from_position(x: f32, y: f32, z: f32) -> Self {
        Self::new(Vector3::new(x, y, z))
    }

    pub fn from_parts(position: Vec3, rotation: Mat3) -> Self {
        Self { position, rotation }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn from_components(
        x: f32,
        y: f32,
        z: f32,
        r00: f32,
        r01: f32,
        r02: f32,
        r10: f32,
        r11: f32,
        r12: f32,
        r20: f32,
        r21: f32,
        r22: f32,
    ) -> Self {
        Self {
            position: Vec3::new(x, y, z),
            rotation: Mat3::from_cols(
                Vec3::new(r00, r10, r20),
                Vec3::new(r01, r11, r21),
                Vec3::new(r02, r12, r22),
            ),
        }
    }

    pub fn from_array(components: [f32; 12]) -> Self {
        let [x, y, z, r00, r01, r02, r10, r11, r12, r20, r21, r22] = components;
        Self::from_components(x, y, z, r00, r01, r02, r10, r11, r12, r20, r21, r22)
    }

    pub fn from_quaternion(position: Vector3, quaternion: Quat) -> Self {
        Self { position: position.to_vec3(), rotation: Mat3::from_quat(quaternion.normalize()) }
    }

    pub fn look_at(at: Vector3, target: Vector3, up: Vector3) -> Self {
        let position = at.to_vec3();
        let look = (target.to_vec3() - position).normalize_or_zero();
        if look == Vec3::ZERO {
            return Self { position, rotation: Mat3::IDENTITY };
        }
        let mut right = look.cross(up.to_vec3());
        if right.length_squared() < 1e-12 {
            right = look.cross(Vec3::Z);
        }
        let right = right.normalize();
        let up = right.cross(look);
        Self { position, rotation: Mat3::from_cols(right, up, -look) }
    }

    pub fn from_euler_angles_xyz(rx: f32, ry: f32, rz: f32) -> Self {
        Self {
            position: Vec3::ZERO,
            rotation: Mat3::from_rotation_x(rx) * Mat3::from_rotation_y(ry) * Mat3::from_rotation_z(rz),
        }
    }

    pub fn from_euler_angles_yxz(rx: f32, ry: f32, rz: f32) -> Self {
        Self {
            position: Vec3::ZERO,
            rotation: Mat3::from_rotation_y(ry) * Mat3::from_rotation_x(rx) * Mat3::from_rotation_z(rz),
        }
    }

    pub fn from_axis_angle(axis: Vector3, angle: f32) -> Self {
        let axis = axis.to_vec3().normalize_or_zero();
        if axis == Vec3::ZERO {
            return Self::IDENTITY;
        }
        Self { position: Vec3::ZERO, rotation: Mat3::from_axis_angle(axis, angle) }
    }

    pub fn from_matrix(position: Vector3, x_vector: Vector3, y_vector: Vector3, z_vector: Option<Vector3>) -> Self {
        let x = x_vector.to_vec3();
        let y = y_vector.to_vec3();
        let z = z_vector.map(Vector3::to_vec3).unwrap_or_else(|| x.cross(y).normalize_or_zero());
        Self { position: position.to_vec3(), rotation: Mat3::from_cols(x, y, z) }
    }

    pub fn components(&self) -> [f32; 12] {
        let m = self.rotation;
        [
            self.position.x,
            self.position.y,
            self.position.z,
            m.x_axis.x,
            m.y_axis.x,
            m.z_axis.x,
            m.x_axis.y,
            m.y_axis.y,
            m.z_axis.y,
            m.x_axis.z,
            m.y_axis.z,
            m.z_axis.z,
        ]
    }

    pub fn position(&self) -> Vector3 {
        Vector3::from_vec3(self.position)
    }

    pub fn with_position(&self, position: Vector3) -> Self {
        Self { position: position.to_vec3(), rotation: self.rotation }
    }

    pub fn rotation_only(&self) -> Self {
        Self { position: Vec3::ZERO, rotation: self.rotation }
    }

    pub fn right_vector(&self) -> Vector3 {
        Vector3::from_vec3(self.rotation.x_axis)
    }

    pub fn up_vector(&self) -> Vector3 {
        Vector3::from_vec3(self.rotation.y_axis)
    }

    pub fn look_vector(&self) -> Vector3 {
        Vector3::from_vec3(-self.rotation.z_axis)
    }

    pub fn x_vector(&self) -> Vector3 {
        self.right_vector()
    }

    pub fn y_vector(&self) -> Vector3 {
        self.up_vector()
    }

    pub fn z_vector(&self) -> Vector3 {
        Vector3::from_vec3(self.rotation.z_axis)
    }

    pub fn inverse(&self) -> Self {
        let rotation = self.rotation.transpose();
        Self { position: -(rotation * self.position), rotation }
    }

    pub fn lerp(&self, goal: &Self, alpha: f32) -> Self {
        let from = Quat::from_mat3(&self.rotation).normalize();
        let to = Quat::from_mat3(&goal.rotation).normalize();
        Self {
            position: self.position.lerp(goal.position, alpha),
            rotation: Mat3::from_quat(from.slerp(to, alpha)),
        }
    }

    pub fn to_world_space(&self, other: &Self) -> Self {
        *self * *other
    }

    pub fn to_object_space(&self, other: &Self) -> Self {
        self.inverse() * *other
    }

    pub fn point_to_world_space(&self, point: Vector3) -> Vector3 {
        *self * point
    }

    pub fn point_to_object_space(&self, point: Vector3) -> Vector3 {
        self.inverse() * point
    }

    pub fn vector_to_world_space(&self, vector: Vector3) -> Vector3 {
        Vector3::from_vec3(self.rotation * vector.to_vec3())
    }

    pub fn vector_to_object_space(&self, vector: Vector3) -> Vector3 {
        Vector3::from_vec3(self.rotation.transpose() * vector.to_vec3())
    }

    pub fn to_euler_angles_xyz(&self) -> (f32, f32, f32) {
        let m = self.rotation;
        let r02 = m.z_axis.x;
        if r02.abs() < GIMBAL_THRESHOLD {
            let rx = (-m.z_axis.y).atan2(m.z_axis.z);
            let ry = r02.asin();
            let rz = (-m.y_axis.x).atan2(m.x_axis.x);
            (rx, ry, rz)
        } else {
            let rx = m.y_axis.z.atan2(m.y_axis.y);
            let ry = r02.signum() * std::f32::consts::FRAC_PI_2;
            (rx, ry, 0.0)
        }
    }

    pub fn to_euler_angles_yxz(&self) -> (f32, f32, f32) {
        let m = self.rotation;
        let r12 = m.z_axis.y;
        if r12.abs() < GIMBAL_THRESHOLD {
            let rx = (-r12).asin();
            let ry = m.z_axis.x.atan2(m.z_axis.z);
            let rz = m.x_axis.y.atan2(m.y_axis.y);
            (rx, ry, rz)
        } else {
            let rx = -r12.signum() * std::f32::consts::FRAC_PI_2;
            let ry = (-m.x_axis.z).atan2(m.x_axis.x);
            (rx, ry, 0.0)
        }
    }

    pub fn to_orientation(&self) -> (f32, f32, f32) {
        self.to_euler_angles_yxz()
    }

    pub fn to_axis_angle(&self) -> (Vector3, f32) {
        let (axis, angle) = Quat::from_mat3(&self.rotation).normalize().to_axis_angle();
        (Vector3::from_vec3(axis), angle)
    }

    pub fn rigid(&self) -> Option<Self> {
        if !self.position.is_finite() || !self.rotation.is_finite() {
            return None;
        }
        if self.is_rigid() {
            return Some(*self);
        }
        let x = self.rotation.x_axis;
        let x_length = x.length();
        if x_length < RIGID_EPSILON {
            return None;
        }
        let x = x / x_length;
        let y = self.rotation.y_axis - x * x.dot(self.rotation.y_axis);
        let y_length = y.length();
        if y_length < RIGID_EPSILON {
            return None;
        }
        let y = y / y_length;
        Some(Self { position: self.position, rotation: Mat3::from_cols(x, y, x.cross(y)) })
    }

    pub fn is_rigid(&self) -> bool {
        let (x, y, z) = (self.rotation.x_axis, self.rotation.y_axis, self.rotation.z_axis);
        (x.length_squared() - 1.0).abs() < RIGID_TOLERANCE
            && (y.length_squared() - 1.0).abs() < RIGID_TOLERANCE
            && (z.length_squared() - 1.0).abs() < RIGID_TOLERANCE
            && x.dot(y).abs() < RIGID_TOLERANCE
            && y.dot(z).abs() < RIGID_TOLERANCE
            && x.dot(z).abs() < RIGID_TOLERANCE
            && x.cross(y).dot(z) > 0.0
    }

    pub fn orthonormalize(&self) -> Self {
        let x = self.rotation.x_axis.normalize_or_zero();
        let y = (self.rotation.y_axis - x * x.dot(self.rotation.y_axis)).normalize_or_zero();
        let z = x.cross(y);
        Self { position: self.position, rotation: Mat3::from_cols(x, y, z) }
    }

    pub fn fuzzy_eq(&self, other: &Self, epsilon: f32) -> bool {
        self.components()
            .iter()
            .zip(other.components().iter())
            .all(|(a, b)| (a - b).abs() <= epsilon)
    }

    pub fn to_transform(&self) -> Transform {
        let rigid = self.rigid().unwrap_or(Self { position: self.position, rotation: Mat3::IDENTITY });
        let rotation = Quat::from_mat3(&rigid.rotation).normalize();
        Transform {
            translation: if rigid.position.is_finite() { rigid.position } else { Vec3::ZERO },
            rotation: if rotation.is_finite() { rotation } else { Quat::IDENTITY },
            scale: Vec3::ONE,
        }
    }

    pub fn from_transform(transform: &Transform) -> Self {
        Self { position: transform.translation, rotation: Mat3::from_quat(transform.rotation) }
    }
}

const RIGID_EPSILON: f32 = 1e-6;
const RIGID_TOLERANCE: f32 = 1e-5;

impl Mul for CFrame {
    type Output = Self;
    fn mul(self, rhs: Self) -> Self {
        Self {
            position: self.rotation * rhs.position + self.position,
            rotation: self.rotation * rhs.rotation,
        }
    }
}

impl Mul<Vector3> for CFrame {
    type Output = Vector3;
    fn mul(self, rhs: Vector3) -> Vector3 {
        Vector3::from_vec3(self.rotation * rhs.to_vec3() + self.position)
    }
}

impl Add<Vector3> for CFrame {
    type Output = Self;
    fn add(self, rhs: Vector3) -> Self {
        Self { position: self.position + rhs.to_vec3(), rotation: self.rotation }
    }
}

impl Sub<Vector3> for CFrame {
    type Output = Self;
    fn sub(self, rhs: Vector3) -> Self {
        Self { position: self.position - rhs.to_vec3(), rotation: self.rotation }
    }
}

impl fmt::Display for CFrame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let parts: Vec<String> = self.components().iter().map(|value| value.to_string()).collect();
        f.write_str(&parts.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPSILON: f32 = 1e-4;

    #[test]
    fn euler_xyz_round_trip() {
        let cframe = CFrame::from_euler_angles_xyz(0.3, -0.7, 1.1);
        let (rx, ry, rz) = cframe.to_euler_angles_xyz();
        assert!(CFrame::from_euler_angles_xyz(rx, ry, rz).fuzzy_eq(&cframe, EPSILON));
        assert!((rx - 0.3).abs() < EPSILON && (ry + 0.7).abs() < EPSILON && (rz - 1.1).abs() < EPSILON);
    }

    #[test]
    fn euler_yxz_round_trip() {
        let cframe = CFrame::from_euler_angles_yxz(-0.4, 2.0, 0.25);
        let (rx, ry, rz) = cframe.to_euler_angles_yxz();
        assert!((rx + 0.4).abs() < EPSILON && (ry - 2.0).abs() < EPSILON && (rz - 0.25).abs() < EPSILON);
    }

    #[test]
    fn look_at_faces_target() {
        let cframe = CFrame::look_at(Vector3::new(0.0, 0.0, 10.0), Vector3::ZERO, Vector3::Y_AXIS);
        assert!(cframe.look_vector().fuzzy_eq(Vector3::new(0.0, 0.0, -1.0), EPSILON));
        assert!(cframe.right_vector().fuzzy_eq(Vector3::X_AXIS, EPSILON));
        let up = CFrame::look_at(Vector3::ZERO, Vector3::new(0.0, 5.0, 0.0), Vector3::Y_AXIS);
        assert!(up.look_vector().fuzzy_eq(Vector3::Y_AXIS, EPSILON));
    }

    #[test]
    fn inverse_and_spaces() {
        let cframe = CFrame::from_position(1.0, 2.0, 3.0) * CFrame::from_euler_angles_xyz(0.5, 0.2, -0.3);
        assert!((cframe * cframe.inverse()).fuzzy_eq(&CFrame::IDENTITY, EPSILON));
        let point = Vector3::new(4.0, -1.0, 2.0);
        let local = cframe.point_to_object_space(point);
        assert!(cframe.point_to_world_space(local).fuzzy_eq(point, EPSILON));
        assert_eq!(CFrame::from_array(cframe.components()), cframe);
    }

    #[test]
    fn angles_compose_like_roblox() {
        let angles = CFrame::from_euler_angles_xyz(0.0, std::f32::consts::FRAC_PI_2, 0.0);
        assert!(angles.look_vector().fuzzy_eq(Vector3::new(-1.0, 0.0, 0.0), EPSILON));
    }
}

#[cfg(test)]
mod rigid_tests {
    use super::*;

    #[test]
    fn rigid_repairs_drift_and_refuses_broken_frames() {
        let drifted = CFrame { position: Vec3::new(1.0, 2.0, 3.0), rotation: Mat3::from_cols(Vec3::new(1.01, 0.02, 0.0), Vec3::new(0.0, 0.98, 0.01), Vec3::new(0.0, 0.0, 1.03)) };
        let fixed = drifted.rigid().unwrap();
        assert!((fixed.rotation.determinant() - 1.0).abs() < 1e-5);
        assert!(fixed.rotation.x_axis.dot(fixed.rotation.y_axis).abs() < 1e-5);
        assert_eq!(fixed.position, drifted.position);
        assert_eq!(fixed.rigid().unwrap(), fixed);
        let turned = CFrame { position: Vec3::ONE, rotation: Mat3::from_quat(Quat::from_euler(bevy::math::EulerRot::XYZ, 0.3, 1.1, -0.7)) };
        assert_eq!(turned.rigid().unwrap(), turned, "well-formed frames pass through bit for bit");
        let mirrored = CFrame { position: Vec3::ZERO, rotation: Mat3::from_cols(Vec3::X, Vec3::Y, -Vec3::Z) };
        assert!(mirrored.rigid().unwrap().rotation.determinant() > 0.99);
        assert!(CFrame { position: Vec3::new(f32::NAN, 0.0, 0.0), rotation: Mat3::IDENTITY }.rigid().is_none());
        assert!(CFrame { position: Vec3::ZERO, rotation: Mat3::from_cols(Vec3::ZERO, Vec3::Y, Vec3::Z) }.rigid().is_none());
        assert!(CFrame { position: Vec3::ZERO, rotation: Mat3::from_cols(Vec3::X, Vec3::X, Vec3::Z) }.rigid().is_none());
        let transform = CFrame { position: Vec3::new(f32::INFINITY, 0.0, 0.0), rotation: Mat3::from_cols(Vec3::ZERO, Vec3::ZERO, Vec3::ZERO) }.to_transform();
        assert!(transform.translation.is_finite() && transform.rotation.is_finite());
    }
}
