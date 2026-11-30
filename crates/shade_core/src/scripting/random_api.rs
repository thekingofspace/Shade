use std::f64::consts::TAU;
use std::sync::{Arc, OnceLock};

use mlua::{Lua, MetaMethod, MultiValue, Table, UserData, UserDataFields, UserDataMethods, Value};

use crate::datatypes::{Vector2, Vector3};

const MULTIPLIER: u64 = 6_364_136_223_846_793_005;
const STREAM: u64 = 0xda3e_39cb_94b9_5bdb;

#[derive(Clone, Debug, PartialEq)]
pub struct Pcg {
    state: u64,
    increment: u64,
}

impl Pcg {
    pub fn new(seed: u64) -> Self {
        let mut generator = Self { state: 0, increment: (STREAM << 1) | 1 };
        generator.next_u32();
        generator.state = generator.state.wrapping_add(seed);
        generator.next_u32();
        generator
    }

    pub fn next_u32(&mut self) -> u32 {
        let old = self.state;
        self.state = old.wrapping_mul(MULTIPLIER).wrapping_add(self.increment);
        let shifted = (((old >> 18) ^ old) >> 27) as u32;
        shifted.rotate_right((old >> 59) as u32)
    }

    pub fn next_u64(&mut self) -> u64 {
        ((self.next_u32() as u64) << 32) | self.next_u32() as u64
    }

    pub fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
    }

    pub fn below(&mut self, bound: u64) -> u64 {
        if bound == 0 {
            return self.next_u64();
        }
        let mut product = self.next_u64() as u128 * bound as u128;
        if (product as u64) < bound {
            let threshold = bound.wrapping_neg() % bound;
            while (product as u64) < threshold {
                product = self.next_u64() as u128 * bound as u128;
            }
        }
        (product >> 64) as u64
    }
}

fn seed_bits(seed: f64) -> u64 {
    if seed.fract() == 0.0 && seed.abs() < 9.2e18 { seed as i64 as u64 } else { seed.to_bits() }
}

fn entropy() -> f64 {
    (uuid::Uuid::new_v4().as_u128() as u64 >> 11) as f64
}

pub struct Permutation([u8; 512]);

impl Permutation {
    fn new(seed: u64) -> Self {
        let mut generator = Pcg::new(seed ^ 0x5eed_0f_4015e);
        let mut table: Vec<u8> = (0..=255).collect();
        for index in (1..256).rev() {
            let other = generator.below(index as u64 + 1) as usize;
            table.swap(index, other);
        }
        let mut doubled = [0u8; 512];
        for index in 0..512 {
            doubled[index] = table[index & 255];
        }
        Self(doubled)
    }

    fn at(&self, index: i64) -> usize {
        self.0[(index & 511) as usize] as usize
    }

    pub fn noise(&self, x: f64, y: f64, z: f64) -> f64 {
        let fade = |t: f64| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
        let lerp = |a: f64, b: f64, t: f64| a + (b - a) * t;
        let gradient = |hash: usize, x: f64, y: f64, z: f64| {
            let hash = hash & 15;
            let u = if hash < 8 { x } else { y };
            let v = if hash < 4 { y } else if hash == 12 || hash == 14 { x } else { z };
            (if hash & 1 == 0 { u } else { -u }) + (if hash & 2 == 0 { v } else { -v })
        };
        let (cell_x, cell_y, cell_z) = (x.floor(), y.floor(), z.floor());
        let (xi, yi, zi) = (cell_x as i64 & 255, cell_y as i64 & 255, cell_z as i64 & 255);
        let (x, y, z) = (x - cell_x, y - cell_y, z - cell_z);
        let (u, v, w) = (fade(x), fade(y), fade(z));
        let a = self.at(xi) as i64 + yi;
        let (aa, ab) = (self.at(a) as i64 + zi, self.at(a + 1) as i64 + zi);
        let b = self.at(xi + 1) as i64 + yi;
        let (ba, bb) = (self.at(b) as i64 + zi, self.at(b + 1) as i64 + zi);
        lerp(
            lerp(
                lerp(gradient(self.at(aa), x, y, z), gradient(self.at(ba), x - 1.0, y, z), u),
                lerp(gradient(self.at(ab), x, y - 1.0, z), gradient(self.at(bb), x - 1.0, y - 1.0, z), u),
                v,
            ),
            lerp(
                lerp(gradient(self.at(aa + 1), x, y, z - 1.0), gradient(self.at(ba + 1), x - 1.0, y, z - 1.0), u),
                lerp(gradient(self.at(ab + 1), x, y - 1.0, z - 1.0), gradient(self.at(bb + 1), x - 1.0, y - 1.0, z - 1.0), u),
                v,
            ),
            w,
        )
        .clamp(-1.0, 1.0)
    }

    pub fn fractal(&self, x: f64, y: f64, z: f64, octaves: u32, persistence: f64, lacunarity: f64) -> f64 {
        let mut total = 0.0;
        let mut amplitude = 1.0;
        let mut frequency = 1.0;
        let mut weight = 0.0;
        for octave in 0..octaves.clamp(1, 16) {
            let offset = octave as f64 * 19.19;
            total += self.noise(x * frequency + offset, y * frequency + offset, z * frequency + offset) * amplitude;
            weight += amplitude;
            amplitude *= persistence;
            frequency *= lacunarity;
        }
        if weight > 0.0 { total / weight } else { 0.0 }
    }
}

pub struct LuaRandom {
    generator: Pcg,
    seed: f64,
    permutation: Arc<OnceLock<Permutation>>,
}

impl LuaRandom {
    pub fn new(seed: Option<f64>) -> Self {
        let seed = seed.unwrap_or_else(entropy);
        Self { generator: Pcg::new(seed_bits(seed)), seed, permutation: Arc::new(OnceLock::new()) }
    }

    fn permutation(&self) -> &Permutation {
        self.permutation.get_or_init(|| Permutation::new(seed_bits(self.seed)))
    }

    pub fn uuid(&mut self, braces: bool) -> String {
        let mut bytes = [0u8; 16];
        for chunk in bytes.chunks_mut(4) {
            chunk.copy_from_slice(&self.generator.next_u32().to_le_bytes());
        }
        bytes[6] = (bytes[6] & 0x0f) | 0x40;
        bytes[8] = (bytes[8] & 0x3f) | 0x80;
        let text = uuid::Uuid::from_bytes(bytes).hyphenated().to_string().to_uppercase();
        if braces { format!("{{{text}}}") } else { text }
    }
}

fn error(message: impl Into<String>) -> mlua::Error {
    mlua::Error::runtime(message.into())
}

fn whole(value: f64, label: &str) -> mlua::Result<i64> {
    if !value.is_finite() || value.abs() >= 9.2e18 {
        return Err(error(format!("{label} must be a finite number")));
    }
    Ok(value.floor() as i64)
}

fn coordinates(args: &MultiValue) -> mlua::Result<(f64, f64, f64, usize)> {
    let values: Vec<Value> = args.iter().cloned().collect();
    match values.first() {
        Some(Value::UserData(data)) => {
            if let Ok(vector) = data.borrow::<Vector3>() {
                let vector = vector.to_vec3();
                return Ok((vector.x as f64, vector.y as f64, vector.z as f64, 1));
            }
            if let Ok(vector) = data.borrow::<Vector2>() {
                let vector = vector.to_vec2();
                return Ok((vector.x as f64, vector.y as f64, 0.0, 1));
            }
            Err(error("noise takes numbers, a Vector3 or a Vector2"))
        }
        _ => {
            let number = |index: usize| -> mlua::Result<f64> {
                match values.get(index) {
                    None | Some(Value::Nil) => Ok(0.0),
                    Some(Value::Integer(value)) => Ok(*value as f64),
                    Some(Value::Number(value)) => Ok(*value),
                    Some(other) => Err(error(format!("noise coordinates must be numbers, got {}", other.type_name()))),
                }
            };
            Ok((number(0)?, number(1)?, number(2)?, 3))
        }
    }
}

fn sortable(key: &Value) -> Option<(u8, f64, String)> {
    match key {
        Value::Integer(value) => Some((0, *value as f64, String::new())),
        Value::Number(value) => Some((0, *value, String::new())),
        Value::String(value) => Some((1, 0.0, value.to_string_lossy())),
        Value::Boolean(value) => Some((2, f64::from(u8::from(*value)), String::new())),
        _ => None,
    }
}

impl UserData for LuaRandom {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "Random");
        fields.add_field_method_get("Seed", |_, this| Ok(this.seed));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method_mut("NextInteger", |_, this, (min, max): (f64, f64)| {
            let (min, max) = (whole(min, "min")?, whole(max, "max")?);
            if min > max {
                return Err(error("NextInteger: the interval is empty (min is greater than max)"));
            }
            let span = (max as i128 - min as i128 + 1) as u128;
            let offset = if span > u64::MAX as u128 { this.generator.next_u64() } else { this.generator.below(span as u64) };
            Ok((min as i128 + offset as i128) as f64)
        });
        methods.add_method_mut("NextNumber", |_, this, (min, max): (Option<f64>, Option<f64>)| {
            let (min, max) = (min.unwrap_or(0.0), max.unwrap_or(1.0));
            if !min.is_finite() || !max.is_finite() {
                return Err(error("NextNumber: min and max must be finite"));
            }
            Ok(min + (max - min) * this.generator.next_f64())
        });
        methods.add_method_mut("NextBool", |_, this, chance: Option<f64>| Ok(this.generator.next_f64() < chance.unwrap_or(0.5).clamp(0.0, 1.0)));
        methods.add_method_mut("NextUnitVector", |_, this, ()| {
            let z = this.generator.next_f64() * 2.0 - 1.0;
            let angle = this.generator.next_f64() * TAU;
            let radius = (1.0 - z * z).max(0.0).sqrt();
            Ok(Vector3::new((radius * angle.cos()) as f32, (radius * angle.sin()) as f32, z as f32))
        });
        methods.add_method_mut("NextPointInSphere", |_, this, radius: Option<f64>| {
            let radius = radius.unwrap_or(1.0);
            let z = this.generator.next_f64() * 2.0 - 1.0;
            let angle = this.generator.next_f64() * TAU;
            let ring = (1.0 - z * z).max(0.0).sqrt();
            let distance = radius * this.generator.next_f64().cbrt();
            Ok(Vector3::new((distance * ring * angle.cos()) as f32, (distance * ring * angle.sin()) as f32, (distance * z) as f32))
        });
        methods.add_method_mut("NextPointInCircle", |_, this, radius: Option<f64>| {
            let radius = radius.unwrap_or(1.0);
            let angle = this.generator.next_f64() * TAU;
            let distance = radius * this.generator.next_f64().sqrt();
            Ok(Vector2::new((distance * angle.cos()) as f32, (distance * angle.sin()) as f32))
        });
        methods.add_method_mut("NextGaussian", |_, this, (mean, deviation): (Option<f64>, Option<f64>)| {
            let first = 1.0 - this.generator.next_f64();
            let second = this.generator.next_f64();
            let normal = (-2.0 * first.ln()).sqrt() * (TAU * second).cos();
            Ok(mean.unwrap_or(0.0) + deviation.unwrap_or(1.0) * normal)
        });
        methods.add_method_mut("NextChoice", |_, this, items: Table| {
            let items = super::unproxy(&items);
            let length = items.raw_len();
            if length == 0 {
                return Ok(Value::Nil);
            }
            items.raw_get::<Value>(this.generator.below(length as u64) as usize + 1)
        });
        methods.add_method_mut("NextWeighted", |_, this, choices: Table| {
            let choices = super::unproxy(&choices);
            let mut entries: Vec<(Value, f64)> = Vec::new();
            for pair in choices.pairs::<Value, Value>() {
                let (key, weight) = pair?;
                let weight = match weight {
                    Value::Integer(value) => value as f64,
                    Value::Number(value) => value,
                    other => return Err(error(format!("NextWeighted: weights must be numbers, got {}", other.type_name()))),
                };
                if !(weight.is_finite() && weight >= 0.0) {
                    return Err(error("NextWeighted: weights must be finite and 0 or more"));
                }
                if weight > 0.0 {
                    entries.push((key, weight));
                }
            }
            entries.sort_by(|(a, _), (b, _)| match (sortable(a), sortable(b)) {
                (Some(a), Some(b)) => a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2)),
                _ => std::cmp::Ordering::Equal,
            });
            let total: f64 = entries.iter().map(|(_, weight)| weight).sum();
            if total <= 0.0 {
                return Ok(Value::Nil);
            }
            let mut target = this.generator.next_f64() * total;
            for (key, weight) in &entries {
                if target < *weight {
                    return Ok(key.clone());
                }
                target -= weight;
            }
            Ok(entries.last().map(|(key, _)| key.clone()).unwrap_or(Value::Nil))
        });
        methods.add_method_mut("Shuffle", |_, this, items: Table| {
            let items = super::unproxy(&items);
            let length = items.raw_len();
            let count = items.clone().pairs::<Value, Value>().count();
            if count != length {
                return Err(error("Shuffle: the table must be an array with no gaps"));
            }
            for index in (2..=length).rev() {
                let other = this.generator.below(index as u64) as usize + 1;
                if other != index {
                    let (a, b): (Value, Value) = (items.raw_get(index)?, items.raw_get(other)?);
                    items.raw_set(index, b)?;
                    items.raw_set(other, a)?;
                }
            }
            Ok(())
        });
        methods.add_method_mut("NextUUID", |_, this, braces: Option<bool>| Ok(this.uuid(braces.unwrap_or(false))));
        methods.add_method("Noise", |_, this, args: MultiValue| {
            let (x, y, z, _) = coordinates(&args)?;
            Ok(this.permutation().noise(x, y, z))
        });
        methods.add_method("FractalNoise", |_, this, args: MultiValue| {
            let (x, y, z, used) = coordinates(&args)?;
            let rest: Vec<Value> = args.into_iter().skip(used).collect();
            let number = |index: usize, default: f64| match rest.get(index) {
                Some(Value::Integer(value)) => *value as f64,
                Some(Value::Number(value)) => *value,
                _ => default,
            };
            let octaves = number(0, 4.0).clamp(1.0, 16.0) as u32;
            Ok(this.permutation().fractal(x, y, z, octaves, number(1, 0.5), number(2, 2.0)))
        });
        methods.add_method("Clone", |_, this, ()| Ok(LuaRandom { generator: this.generator.clone(), seed: this.seed, permutation: this.permutation.clone() }));
        methods.add_meta_method(MetaMethod::ToString, |_, _, ()| Ok("Random"));
    }
}

pub fn create_library(lua: &Lua) -> mlua::Result<Table> {
    let library = lua.create_table()?;
    library.set(
        "new",
        lua.create_function(|_, seed: Option<f64>| {
            if seed.is_some_and(|seed| !seed.is_finite()) {
                return Err(error("Random.new: the seed must be a finite number"));
            }
            Ok(LuaRandom::new(seed))
        })?,
    )?;
    library.set_readonly(true);
    Ok(library)
}

crate::luau_types!(
    crate::typedefs::TypeSection::Declarations,
    42,
    r#"
declare extern type Random with
	Seed: number
	function NextInteger(self, min: number, max: number): number
	function NextNumber(self, min: number?, max: number?): number
	function NextBool(self, chance: number?): boolean
	function NextUnitVector(self): Vector3
	function NextPointInSphere(self, radius: number?): Vector3
	function NextPointInCircle(self, radius: number?): Vector2
	function NextGaussian(self, mean: number?, deviation: number?): number
	function NextChoice(self, items: { any }): any
	function NextWeighted(self, choices: { [any]: number }): any
	function Shuffle(self, items: { any }): ()
	function NextUUID(self, wrapInCurlyBraces: boolean?): string
	function Noise(self, x: number | Vector3 | Vector2, y: number?, z: number?): number
	function FractalNoise(self, x: number | Vector3 | Vector2, ...: number): number
	function Clone(self): Random
end
declare Random: {
	new: (seed: number?) -> Random,
}
"#
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeded_generators_repeat_and_stay_in_range() {
        let mut a = LuaRandom::new(Some(42.0));
        let mut b = LuaRandom::new(Some(42.0));
        for _ in 0..1000 {
            assert_eq!(a.generator.next_u64(), b.generator.next_u64());
        }
        let mut generator = Pcg::new(7);
        let mut seen = [0u32; 6];
        for _ in 0..60_000 {
            seen[generator.below(6) as usize] += 1;
        }
        assert!(seen.iter().all(|count| (9_000..11_000).contains(count)), "{seen:?}");
        let uuid = a.uuid(true);
        assert_eq!(uuid.len(), 38);
        assert_eq!(&uuid[15..16], "4");
        assert_ne!(a.uuid(false), a.uuid(false));
        assert_eq!(b.uuid(true).len(), 38);
        let permutation = Permutation::new(3);
        for index in 0..500 {
            let value = permutation.noise(index as f64 * 0.37, index as f64 * 0.11, 0.5);
            assert!((-1.0..=1.0).contains(&value));
        }
        assert_eq!(permutation.noise(1.0, 2.0, 3.0), 0.0);
        assert_ne!(Permutation::new(3).noise(0.31, 0.72, 0.13), Permutation::new(4).noise(0.31, 0.72, 0.13));
    }
}
