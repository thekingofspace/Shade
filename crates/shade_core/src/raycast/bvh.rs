use bevy::math::Vec3;

pub(crate) const LOOSE: u32 = 1 << 31;
const LEAF_SIZE: usize = 4;
const BINS: usize = 12;
pub(crate) const MAX_DEPTH: usize = 40;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
}

impl Aabb {
    pub(crate) const EMPTY: Self = Self { min: Vec3::splat(f32::INFINITY), max: Vec3::splat(f32::NEG_INFINITY) };

    pub(crate) fn around(center: Vec3, reach: f32) -> Self {
        Self { min: center - Vec3::splat(reach), max: center + Vec3::splat(reach) }
    }

    pub(crate) fn union(self, other: Self) -> Self {
        Self { min: self.min.min(other.min), max: self.max.max(other.max) }
    }

    pub(crate) fn contains(&self, other: &Self) -> bool {
        self.min.cmple(other.min).all() && other.max.cmple(self.max).all()
    }

    pub(crate) fn is_finite(&self) -> bool {
        self.min.is_finite() && self.max.is_finite()
    }

    fn area(&self) -> f32 {
        let size = (self.max - self.min).max(Vec3::ZERO);
        size.x * size.y + size.y * size.z + size.z * size.x
    }

    fn center(&self) -> Vec3 {
        (self.min + self.max) * 0.5
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Node {
    pub min: Vec3,
    pub first: u32,
    pub max: Vec3,
    pub count: u32,
}

impl Node {
    const EMPTY: Self = Self { min: Vec3::ZERO, first: 0, max: Vec3::ZERO, count: 0 };

    pub(crate) fn len(&self) -> u32 {
        self.count & !LOOSE
    }

    pub(crate) fn is_leaf(&self) -> bool {
        self.len() != 0
    }

    pub(crate) fn loose(&self) -> bool {
        self.count & LOOSE != 0
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Leaf {
    pub slot: u32,
    pub bounds: Aabb,
    pub loose: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Bvh {
    pub nodes: Vec<Node>,
    pub items: Vec<u32>,
    boxes: Vec<Aabb>,
    loose: Vec<bool>,
}

impl Bvh {
    pub(crate) fn holds(&self, slot: u32, bounds: &Aabb, loose: bool) -> bool {
        let slot = slot as usize;
        self.boxes.get(slot).is_some_and(|held| held.contains(bounds)) && self.loose.get(slot) == Some(&loose)
    }

    pub(crate) fn remap(&self, remap: &[u32], slots: usize) -> Self {
        let mut boxes = vec![Aabb::EMPTY; slots];
        let mut loose = vec![false; slots];
        for (old, &new) in remap.iter().enumerate() {
            if let (Some(held), Some(target)) = (self.boxes.get(old), boxes.get_mut(new as usize)) {
                *target = *held;
                loose[new as usize] = self.loose[old];
            }
        }
        let items = self.items.iter().map(|slot| remap.get(*slot as usize).copied().unwrap_or(u32::MAX)).collect();
        Self { nodes: self.nodes.clone(), items, boxes, loose }
    }

    pub(crate) fn build(mut leaves: Vec<Leaf>, slots: usize) -> Self {
        let mut boxes = vec![Aabb::EMPTY; slots];
        let mut loose = vec![false; slots];
        for leaf in &leaves {
            if let Some(held) = boxes.get_mut(leaf.slot as usize) {
                *held = leaf.bounds;
                loose[leaf.slot as usize] = leaf.loose;
            }
        }
        if leaves.is_empty() {
            return Self { nodes: Vec::new(), items: Vec::new(), boxes, loose };
        }
        let mut nodes = Vec::with_capacity(leaves.len() / 2 + 1);
        nodes.push(Node::EMPTY);
        let mut work = vec![(0usize, 0usize, leaves.len(), 0usize)];
        while let Some((index, start, end, depth)) = work.pop() {
            let range = &mut leaves[start..end];
            let bounds = range.iter().fold(Aabb::EMPTY, |bounds, leaf| bounds.union(leaf.bounds));
            let flag = if range.iter().any(|leaf| leaf.loose) { LOOSE } else { 0 };
            if range.len() <= LEAF_SIZE || depth >= MAX_DEPTH {
                nodes[index] = Node { min: bounds.min, first: start as u32, max: bounds.max, count: range.len() as u32 | flag };
                continue;
            }
            let middle = start + split(range);
            let first = nodes.len();
            nodes.push(Node::EMPTY);
            nodes.push(Node::EMPTY);
            nodes[index] = Node { min: bounds.min, first: first as u32, max: bounds.max, count: flag };
            work.push((first, start, middle, depth + 1));
            work.push((first + 1, middle, end, depth + 1));
        }
        let items = leaves.iter().map(|leaf| leaf.slot).collect();
        Self { nodes, items, boxes, loose }
    }
}

fn median(leaves: &mut [Leaf], axis: usize) -> usize {
    let half = leaves.len() / 2;
    leaves.select_nth_unstable_by(half, |a, b| a.bounds.center()[axis].total_cmp(&b.bounds.center()[axis]));
    half
}

fn split(leaves: &mut [Leaf]) -> usize {
    let centroids = leaves.iter().fold(Aabb::EMPTY, |bounds, leaf| {
        let center = leaf.bounds.center();
        Aabb { min: bounds.min.min(center), max: bounds.max.max(center) }
    });
    let extent = centroids.max - centroids.min;
    let axis = if extent.x >= extent.y && extent.x >= extent.z {
        0
    } else if extent.y >= extent.z {
        1
    } else {
        2
    };
    let low = centroids.min[axis];
    let span = extent[axis];
    if !(span > 1e-12 && span.is_finite()) {
        return leaves.len() / 2;
    }
    let scale = BINS as f32 / span;
    let bin_of = |leaf: &Leaf| (((leaf.bounds.center()[axis] - low) * scale) as usize).min(BINS - 1);
    let mut bins = [(Aabb::EMPTY, 0usize); BINS];
    for leaf in leaves.iter() {
        let bin = &mut bins[bin_of(leaf)];
        bin.0 = bin.0.union(leaf.bounds);
        bin.1 += 1;
    }
    let mut right_area = [0.0f32; BINS];
    let mut right_count = [0usize; BINS];
    let mut bounds = Aabb::EMPTY;
    let mut count = 0;
    for index in (1..BINS).rev() {
        bounds = bounds.union(bins[index].0);
        count += bins[index].1;
        right_area[index] = bounds.area();
        right_count[index] = count;
    }
    let mut best: Option<(f32, usize)> = None;
    let mut bounds = Aabb::EMPTY;
    let mut count = 0;
    for index in 0..BINS - 1 {
        bounds = bounds.union(bins[index].0);
        count += bins[index].1;
        if count == 0 || right_count[index + 1] == 0 {
            continue;
        }
        let cost = bounds.area() * count as f32 + right_area[index + 1] * right_count[index + 1] as f32;
        if cost.is_finite() && best.is_none_or(|(lowest, _)| cost < lowest) {
            best = Some((cost, index));
        }
    }
    let Some((_, split_bin)) = best else {
        return median(leaves, axis);
    };
    let mut left = 0;
    for index in 0..leaves.len() {
        if bin_of(&leaves[index]) <= split_bin {
            leaves.swap(index, left);
            left += 1;
        }
    }
    if left == 0 || left == leaves.len() { median(leaves, axis) } else { left }
}
