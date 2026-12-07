use std::collections::VecDeque;
use std::sync::LazyLock;

use bevy::color::Srgba;
use bevy::math::Vec3;

use crate::enums::TextureMode;
use crate::instance::Instance;
use crate::instance::trail::{MIN_LIFETIME, TrailState};

pub const MAX_POINTS: usize = 1024;
const REST: f32 = 1.0e-3;
const DEGENERATE: f32 = 1.0e-5;
const SRGB_STEPS: usize = 4096;

static SRGB_TO_LINEAR: LazyLock<Box<[f32]>> = LazyLock::new(|| (0..=SRGB_STEPS).map(|step| Srgba::gamma_function(step as f32 / SRGB_STEPS as f32)).collect());

fn linear(value: f32) -> f32 {
    if !(0.0..=1.0).contains(&value) {
        return Srgba::gamma_function(value);
    }
    let table = &*SRGB_TO_LINEAR;
    let scaled = value * SRGB_STEPS as f32;
    let index = (scaled as usize).min(SRGB_STEPS - 1);
    table[index] + (table[index + 1] - table[index]) * (scaled - index as f32)
}

fn constant_number(sequence: &crate::datatypes::NumberSequence) -> Option<f32> {
    let first = sequence.keypoints.first()?.value;
    sequence.keypoints.iter().all(|keypoint| keypoint.value == first).then_some(first)
}

fn constant_color(sequence: &crate::datatypes::ColorSequence) -> Option<crate::datatypes::Color3> {
    let first = sequence.keypoints.first()?.value;
    sequence.keypoints.iter().all(|keypoint| keypoint.value == first).then_some(first)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrailPoint {
    pub a: Vec3,
    pub b: Vec3,
    pub born: f64,
    pub travelled: f64,
    pub linked: bool,
}

impl TrailPoint {
    fn displacement(&self, a: Vec3, b: Vec3) -> f32 {
        self.a.distance(a).max(self.b.distance(b))
    }

    fn span(&self, a: Vec3, b: Vec3) -> f32 {
        (self.a.distance(a) + self.b.distance(b)) * 0.5
    }

    fn lerp(&self, older: &TrailPoint, t: f32) -> TrailPoint {
        TrailPoint {
            a: self.a.lerp(older.a, t),
            b: self.b.lerp(older.b, t),
            born: self.born + (older.born - self.born) * t as f64,
            travelled: self.travelled + (older.travelled - self.travelled) * t as f64,
            linked: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrailNode {
    pub a: Vec3,
    pub b: Vec3,
    pub age: f32,
    pub distance: f32,
    pub travelled: f64,
    pub linked: bool,
}

#[derive(Debug, Default)]
pub struct TrailPath {
    points: VecDeque<TrailPoint>,
    head: Option<TrailPoint>,
    resting: bool,
    previous: f64,
}

impl TrailPath {
    pub fn clear(&mut self) {
        self.points.clear();
        self.head = None;
        self.resting = false;
    }

    pub fn detach(&mut self) {
        self.head = None;
        self.resting = false;
    }

    pub fn point_count(&self) -> usize {
        self.points.len()
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty() && self.head.is_none()
    }

    pub fn points(&self) -> impl Iterator<Item = &TrailPoint> {
        self.points.iter()
    }

    pub fn step(&mut self, now: f64, emitter: Option<(Vec3, Vec3)>, state: &TrailState) {
        match emitter.filter(|_| state.enabled) {
            Some((a, b)) => self.emit(now, a, b, state.min_length),
            None => self.detach(),
        }
        self.previous = now;
        self.expire(now, state);
    }

    fn push(&mut self, point: TrailPoint) {
        self.points.push_back(point);
        while self.points.len() > MAX_POINTS {
            self.points.pop_front();
        }
    }

    fn start(&mut self, now: f64, a: Vec3, b: Vec3, travelled: f64) {
        let point = TrailPoint { a, b, born: now, travelled, linked: false };
        self.push(point);
        self.head = Some(TrailPoint { linked: true, ..point });
        self.resting = true;
    }

    fn emit(&mut self, now: f64, a: Vec3, b: Vec3, min_length: f32) {
        let Some(last) = self.points.back().copied() else {
            self.start(now, a, b, 0.0);
            return;
        };
        let Some(head) = self.head else {
            self.start(now, a, b, last.travelled);
            return;
        };
        let moved = last.displacement(a, b);
        if moved >= REST {
            let mut tail = last;
            if self.resting && self.previous > last.born {
                tail = TrailPoint { born: self.previous, linked: true, ..last };
                self.push(tail);
            }
            if moved >= min_length || head.displacement(a, b) < REST {
                self.push(TrailPoint { a, b, born: now, travelled: tail.travelled + tail.span(a, b) as f64, linked: true });
            }
        }
        let last = self.points.back().copied().unwrap_or(last);
        self.resting = last.displacement(a, b) < REST;
        self.head = Some(TrailPoint { a, b, born: now, travelled: last.travelled + last.span(a, b) as f64, linked: true });
    }

    fn expire(&mut self, now: f64, state: &TrailState) {
        let lifetime = lifetime(state);
        while self.points.len() >= 2 && now - self.points[1].born >= lifetime {
            self.points.pop_front();
        }
        if let Some(only) = self.points.front().copied()
            && self.points.len() == 1
            && now - only.born >= lifetime
            && self.head.is_none_or(|head| only.displacement(head.a, head.b) < REST)
        {
            self.points.clear();
            self.resting = false;
        }
        if state.max_length > 0.0 {
            self.trim(state.max_length);
        }
    }

    fn trim(&mut self, max_length: f32) {
        let mut distance = 0.0;
        let mut newer = self.head;
        for index in (0..self.points.len()).rev() {
            let point = self.points[index];
            if let Some(newer) = newer
                && newer.linked
            {
                distance += newer.span(point.a, point.b);
            }
            if distance >= max_length {
                self.points.drain(..index);
                return;
            }
            newer = Some(point);
        }
    }

    pub fn nodes(&self, now: f64, state: &TrailState, out: &mut Vec<TrailNode>) {
        out.clear();
        let lifetime = lifetime(state);
        let max_length = if state.max_length > 0.0 { state.max_length } else { f32::INFINITY };
        let node = |point: &TrailPoint, age: f32, distance: f32| TrailNode { a: point.a, b: point.b, age, distance, travelled: point.travelled, linked: point.linked };
        let mut newer: Option<(TrailPoint, f32)> = None;
        let mut distance = 0.0f32;
        for point in self.head.iter().chain(self.points.iter().rev()) {
            let age = ((now - point.born) / lifetime).max(0.0) as f32;
            let Some((previous, previous_age)) = newer.filter(|(previous, _)| previous.linked) else {
                if age >= 1.0 {
                    return;
                }
                out.push(node(point, age, distance));
                newer = Some((*point, age));
                continue;
            };
            let span = previous.span(point.a, point.b);
            let by_age = if age >= 1.0 { ((1.0 - previous_age) / (age - previous_age).max(1.0e-6)).clamp(0.0, 1.0) } else { 1.0 };
            let by_length = if distance + span > max_length { ((max_length - distance) / span.max(1.0e-6)).clamp(0.0, 1.0) } else { 1.0 };
            let t = by_age.min(by_length);
            if t < 1.0 {
                let cut = previous.lerp(point, t);
                out.push(node(&cut, previous_age + (age - previous_age) * t, distance + span * t));
                return;
            }
            distance += span;
            out.push(node(point, age, distance));
            newer = Some((*point, age));
        }
    }
}

fn lifetime(state: &TrailState) -> f64 {
    state.lifetime.max(MIN_LIFETIME) as f64
}

#[derive(Debug, Default)]
pub struct Ribbon {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub colors: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
    pub min: Vec3,
    pub max: Vec3,
    tangents: Vec<Vec3>,
}

impl Ribbon {
    pub fn clear(&mut self) {
        self.positions.clear();
        self.normals.clear();
        self.uvs.clear();
        self.colors.clear();
        self.indices.clear();
        self.tangents.clear();
        self.min = Vec3::ZERO;
        self.max = Vec3::ZERO;
    }

    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    fn compute_tangents(&mut self, nodes: &[TrailNode]) {
        self.tangents.clear();
        let center = |node: &TrailNode| (node.a + node.b) * 0.5;
        for (index, node) in nodes.iter().enumerate() {
            let newer = index.checked_sub(1).map(|newer| &nodes[newer]).filter(|newer| newer.linked).map(center).unwrap_or(center(node));
            let older = nodes.get(index + 1).filter(|_| node.linked).map(center).unwrap_or(center(node));
            self.tangents.push((newer - older).normalize_or_zero());
        }
        let mut carry = Vec3::ZERO;
        for tangent in self.tangents.iter_mut() {
            if *tangent == Vec3::ZERO {
                *tangent = carry;
            } else {
                carry = *tangent;
            }
        }
        let mut carry = Vec3::ZERO;
        for tangent in self.tangents.iter_mut().rev() {
            if *tangent == Vec3::ZERO {
                *tangent = carry;
            } else {
                carry = *tangent;
            }
        }
    }

    pub fn build(&mut self, nodes: &[TrailNode], state: &TrailState, camera: Option<Vec3>) {
        self.clear();
        if nodes.len() < 2 {
            return;
        }
        self.compute_tangents(nodes);
        let vertices = nodes.len() * 2;
        self.positions.reserve(vertices);
        self.normals.reserve(vertices);
        self.uvs.reserve(vertices);
        self.colors.reserve(vertices);
        self.indices.reserve((nodes.len() - 1) * 6);
        let length = state.texture_length.max(0.001);
        let top = (nodes[0].travelled / length as f64).ceil() * length as f64;
        let flat_width = constant_number(&state.width_scale);
        let flat_alpha = constant_number(&state.transparency);
        let flat_color = constant_color(&state.color);
        let mut previous_side: Option<Vec3> = None;
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        for (index, node) in nodes.iter().enumerate() {
            let width = flat_width.unwrap_or_else(|| state.width_scale.evaluate(node.age));
            let center = (node.a + node.b) * 0.5;
            let half = (node.b - node.a) * 0.5 * width;
            let tangent = self.tangents[index];
            let (a, b, normal) = match camera.filter(|_| state.face_camera) {
                Some(camera) => {
                    let view = (camera - center).normalize_or(Vec3::Y);
                    let mut side = tangent.cross(view).normalize_or_zero();
                    if side == Vec3::ZERO {
                        side = half.normalize_or(Vec3::X);
                    }
                    let reference = previous_side.unwrap_or(half);
                    if side.dot(reference) < 0.0 {
                        side = -side;
                    }
                    previous_side = Some(side);
                    let extent = half.length();
                    (center - side * extent, center + side * extent, view)
                }
                None => (center - half, center + half, tangent.cross(half).normalize_or(Vec3::Y)),
            };
            let u = match state.texture_mode {
                TextureMode::Stretch => node.age * length,
                TextureMode::Wrap => node.distance / length,
                TextureMode::Static => ((top - node.travelled) / length as f64) as f32,
            };
            let color = flat_color.unwrap_or_else(|| state.color.evaluate(node.age));
            let alpha = 1.0 - flat_alpha.unwrap_or_else(|| state.transparency.evaluate(node.age)).clamp(0.0, 1.0);
            let rgba = [linear(color.r), linear(color.g), linear(color.b), alpha];
            for (corner, v) in [(a, 0.0), (b, 1.0)] {
                self.positions.push(corner.to_array());
                self.normals.push(normal.to_array());
                self.uvs.push([u, v]);
                self.colors.push(rgba);
                min = min.min(corner);
                max = max.max(corner);
            }
        }
        for index in 1..nodes.len() {
            let (newer, older) = (&nodes[index - 1], &nodes[index]);
            if !newer.linked || older.a.distance(newer.a).max(older.b.distance(newer.b)) < DEGENERATE {
                continue;
            }
            let first = (index as u32 - 1) * 2;
            self.indices.extend_from_slice(&[first, first + 2, first + 1, first + 1, first + 2, first + 3]);
        }
        if !self.indices.is_empty() {
            self.min = min;
            self.max = max;
        }
    }
}

pub fn clear(instance: &Instance) {
    instance.existing_extra(|path: &mut TrailPath| path.clear());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::datatypes::{Color3, ColorSequence, NumberSequence};

    fn state() -> TrailState {
        TrailState { transparency: NumberSequence::constant(0.0), ..TrailState::default() }
    }

    fn at(x: f32) -> Option<(Vec3, Vec3)> {
        Some((Vec3::new(x, 0.5, 0.0), Vec3::new(x, -0.5, 0.0)))
    }

    fn run(path: &mut TrailPath, state: &TrailState, from: f32, to: f32, steps: usize, start: f64, dt: f64) -> f64 {
        let mut now = start;
        for step in 0..=steps {
            let x = from + (to - from) * step as f32 / steps as f32;
            path.step(now, at(x), state);
            now += dt;
        }
        now - dt
    }

    #[test]
    fn srgb_table_matches_the_exact_curve() {
        for step in 0..=1000 {
            let value = step as f32 / 1000.0;
            assert!((linear(value) - Srgba::gamma_function(value)).abs() < 1.0e-5);
        }
        assert_eq!(linear(2.0), Srgba::gamma_function(2.0));
    }

    #[test]
    fn segments_wait_for_min_length() {
        let state = TrailState { min_length: 1.0, ..state() };
        let mut path = TrailPath::default();
        for (step, x) in [0.0, 0.3, 0.6, 0.9].into_iter().enumerate() {
            path.step(step as f64 * 0.1, at(x), &state);
        }
        assert_eq!(path.point_count(), 1);
        path.step(0.4, at(1.2), &state);
        assert_eq!(path.point_count(), 2);
        let mut nodes = Vec::new();
        path.nodes(0.4, &state, &mut nodes);
        assert_eq!(nodes[0].a, Vec3::new(1.2, 0.5, 0.0));
        assert_eq!(nodes.last().unwrap().a, Vec3::new(0.0, 0.5, 0.0));
        assert!((nodes.last().unwrap().distance - 1.2).abs() < 1.0e-4);
    }

    #[test]
    fn zero_min_length_emits_every_moving_frame() {
        let state = TrailState { min_length: 0.0, ..state() };
        let mut path = TrailPath::default();
        run(&mut path, &state, 0.0, 1.0, 10, 0.0, 0.01);
        assert_eq!(path.point_count(), 11);
    }

    #[test]
    fn segments_expire_after_lifetime() {
        let state = TrailState { lifetime: 0.5, min_length: 0.0, ..state() };
        let mut path = TrailPath::default();
        let now = run(&mut path, &state, 0.0, 10.0, 100, 0.0, 0.01);
        let expired = path.points().filter(|point| now - point.born >= 0.5).count();
        assert!(expired <= 1, "only one expired anchor is kept, found {expired}");
        let mut nodes = Vec::new();
        path.nodes(now, &state, &mut nodes);
        let tail = nodes.last().unwrap();
        assert!((tail.age - 1.0).abs() < 1.0e-3, "the tail is cut where it reaches its lifetime, age {}", tail.age);
        assert!((tail.a.x - 5.0).abs() < 0.15, "half a second of travel stays visible, tail at {}", tail.a.x);
        assert!(nodes.windows(2).all(|pair| pair[0].age <= pair[1].age));
    }

    #[test]
    fn max_length_trims_the_tail() {
        let state = TrailState { max_length: 3.0, min_length: 0.0, ..state() };
        let mut path = TrailPath::default();
        let now = run(&mut path, &state, 0.0, 10.0, 100, 0.0, 0.001);
        let mut nodes = Vec::new();
        path.nodes(now, &state, &mut nodes);
        let tail = nodes.last().unwrap();
        assert!((tail.distance - 3.0).abs() < 1.0e-3, "visible length {}", tail.distance);
        assert!((tail.a.x - 7.0).abs() < 1.0e-3);
        assert!(path.point_count() <= 32, "trimmed points are dropped, {} kept", path.point_count());
    }

    #[test]
    fn resting_trails_fade_out_and_stop_costing() {
        let state = TrailState { lifetime: 0.5, ..state() };
        let mut path = TrailPath::default();
        let now = run(&mut path, &state, 0.0, 4.0, 40, 0.0, 0.01);
        let mut nodes = Vec::new();
        let mut ribbon = Ribbon::default();
        path.nodes(now, &state, &mut nodes);
        ribbon.build(&nodes, &state, None);
        assert!(!ribbon.is_empty());
        let mut later = now;
        for _ in 0..80 {
            later += 0.01;
            path.step(later, at(4.0), &state);
        }
        path.nodes(later, &state, &mut nodes);
        ribbon.build(&nodes, &state, None);
        assert!(ribbon.is_empty(), "a resting trail draws nothing once its segments expire");
        assert!(path.point_count() <= 2);
        path.step(later + 0.01, at(5.0), &state);
        path.nodes(later + 0.01, &state, &mut nodes);
        let oldest_visible = nodes
            .windows(2)
            .filter(|pair| pair[0].linked && pair[0].a.distance(pair[1].a) > 1.0e-4)
            .map(|pair| pair[1].age)
            .fold(0.0f32, f32::max);
        assert!(oldest_visible < 0.05, "moving again starts from a fresh point, age {oldest_visible}");
    }

    #[test]
    fn disabled_trails_stop_emitting_and_age_out() {
        let mut state = TrailState { lifetime: 0.5, min_length: 0.0, ..state() };
        let mut path = TrailPath::default();
        let now = run(&mut path, &state, 0.0, 2.0, 20, 0.0, 0.01);
        let count = path.point_count();
        state.enabled = false;
        path.step(now + 0.01, at(3.0), &state);
        assert_eq!(path.point_count(), count);
        path.step(now + 1.0, at(4.0), &state);
        assert!(path.is_empty());
        state.enabled = true;
        path.step(now + 1.01, at(4.0), &state);
        path.step(now + 1.02, at(4.5), &state);
        let mut nodes = Vec::new();
        path.nodes(now + 1.02, &state, &mut nodes);
        assert!(nodes.iter().all(|node| node.a.x >= 4.0));
    }

    #[test]
    fn re_enabling_starts_a_separate_strip() {
        let mut state = TrailState { lifetime: 2.0, min_length: 0.0, ..state() };
        let mut path = TrailPath::default();
        let now = run(&mut path, &state, 0.0, 1.0, 10, 0.0, 0.01);
        state.enabled = false;
        path.step(now + 0.01, at(1.0), &state);
        state.enabled = true;
        let now = run(&mut path, &state, 5.0, 6.0, 10, now + 0.02, 0.01);
        let mut nodes = Vec::new();
        let mut ribbon = Ribbon::default();
        path.nodes(now, &state, &mut nodes);
        ribbon.build(&nodes, &state, None);
        let bridged = ribbon.indices.chunks(3).any(|triangle| {
            let xs: Vec<f32> = triangle.iter().map(|index| ribbon.positions[*index as usize][0]).collect();
            xs.iter().any(|x| *x <= 1.0) && xs.iter().any(|x| *x >= 5.0)
        });
        assert!(!bridged, "no quad joins the old strip to the new one");
    }

    #[test]
    fn clear_drops_every_segment() {
        let state = state();
        let mut path = TrailPath::default();
        run(&mut path, &state, 0.0, 3.0, 30, 0.0, 0.01);
        assert!(path.point_count() > 1);
        path.clear();
        assert!(path.is_empty());
    }

    #[test]
    fn points_are_capped() {
        let state = TrailState { lifetime: 20.0, min_length: 0.0, ..state() };
        let mut path = TrailPath::default();
        run(&mut path, &state, 0.0, 3000.0, 3000, 0.0, 0.001);
        assert_eq!(path.point_count(), MAX_POINTS);
    }

    #[test]
    fn sequences_are_evaluated_along_age() {
        let state = TrailState {
            lifetime: 1.0,
            min_length: 0.0,
            color: ColorSequence::between(Color3::new(1.0, 0.0, 0.0), Color3::new(0.0, 0.0, 1.0)),
            transparency: NumberSequence::between(0.0, 1.0),
            width_scale: NumberSequence::between(1.0, 0.0),
            ..TrailState::default()
        };
        let mut path = TrailPath::default();
        let now = run(&mut path, &state, 0.0, 20.0, 200, 0.0, 0.01);
        let mut nodes = Vec::new();
        let mut ribbon = Ribbon::default();
        path.nodes(now, &state, &mut nodes);
        ribbon.build(&nodes, &state, None);
        let head = ribbon.colors[0];
        assert!(head[0] > 0.99 && head[2] < 0.01 && head[3] > 0.99);
        let tail = *ribbon.colors.last().unwrap();
        assert!(tail[2] > 0.99 && tail[0] < 0.01 && tail[3] < 0.01);
        let head_width = Vec3::from(ribbon.positions[0]).distance(Vec3::from(ribbon.positions[1]));
        let count = ribbon.positions.len();
        let tail_width = Vec3::from(ribbon.positions[count - 2]).distance(Vec3::from(ribbon.positions[count - 1]));
        assert!((head_width - 1.0).abs() < 1.0e-4);
        assert!(tail_width < 1.0e-3);
        let middle = nodes.iter().position(|node| node.age >= 0.5).unwrap();
        let half_width = Vec3::from(ribbon.positions[middle * 2]).distance(Vec3::from(ribbon.positions[middle * 2 + 1]));
        assert!((half_width - (1.0 - nodes[middle].age)).abs() < 1.0e-3);
    }

    #[test]
    fn texture_modes_map_u() {
        let base = TrailState { lifetime: 1.0, min_length: 0.5, texture_length: 2.0, ..state() };
        let mut path = TrailPath::default();
        let now = run(&mut path, &base, 0.0, 6.0, 60, 0.0, 0.01);
        let mut nodes = Vec::new();
        let mut ribbon = Ribbon::default();
        path.nodes(now, &base, &mut nodes);
        let stretch = TrailState { texture_mode: TextureMode::Stretch, ..base.clone() };
        ribbon.build(&nodes, &stretch, None);
        for (index, node) in nodes.iter().enumerate() {
            assert!((ribbon.uvs[index * 2][0] - node.age * 2.0).abs() < 1.0e-4);
        }
        let wrap = TrailState { texture_mode: TextureMode::Wrap, ..base.clone() };
        ribbon.build(&nodes, &wrap, None);
        for (index, node) in nodes.iter().enumerate() {
            assert!((ribbon.uvs[index * 2][0] - node.distance / 2.0).abs() < 1.0e-4);
            assert_eq!(ribbon.uvs[index * 2 + 1][1], 1.0);
        }
        let fixed = TrailState { texture_mode: TextureMode::Static, ..base.clone() };
        ribbon.build(&nodes, &fixed, None);
        for (index, pair) in nodes.windows(2).enumerate() {
            let step = ribbon.uvs[index * 2 + 2][0] - ribbon.uvs[index * 2][0];
            assert!((step - (pair[1].distance - pair[0].distance) / 2.0).abs() < 1.0e-3, "static textures repeat every TextureLength studs");
        }
        let anchor = nodes[3].a;
        let before = ribbon.uvs[6][0];
        let later = run(&mut path, &fixed, 6.0, 7.3, 13, now + 0.01, 0.01);
        path.nodes(later, &fixed, &mut nodes);
        ribbon.build(&nodes, &fixed, None);
        let index = nodes.iter().position(|node| node.a == anchor).unwrap();
        let after = ribbon.uvs[index * 2][0];
        let shift = after - before;
        assert!((shift - shift.round()).abs() < 1.0e-3, "static textures stay put in the world, u moved by {shift}");
    }

    #[test]
    fn face_camera_turns_the_ribbon_toward_the_viewer() {
        let state = TrailState { face_camera: true, min_length: 0.0, ..state() };
        let mut path = TrailPath::default();
        let now = run(&mut path, &state, 0.0, 5.0, 50, 0.0, 0.01);
        let mut nodes = Vec::new();
        let mut ribbon = Ribbon::default();
        path.nodes(now, &state, &mut nodes);
        let camera = Vec3::new(2.5, 0.0, 10.0);
        ribbon.build(&nodes, &state, Some(camera));
        for pair in ribbon.positions.chunks(2) {
            let (a, b) = (Vec3::from(pair[0]), Vec3::from(pair[1]));
            let center = (a + b) * 0.5;
            assert!((b - a).normalize().dot((camera - center).normalize()).abs() < 1.0e-3);
            assert!((a.distance(b) - 1.0).abs() < 1.0e-3);
        }
        let flat = TrailState { face_camera: false, ..state };
        ribbon.build(&nodes, &flat, Some(camera));
        assert!(Vec3::from(ribbon.positions[0]).distance(nodes[0].a) < 1.0e-5);
        assert!(Vec3::from(ribbon.positions[1]).distance(nodes[0].b) < 1.0e-5);
    }
}
