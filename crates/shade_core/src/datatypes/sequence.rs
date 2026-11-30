use std::fmt;

use super::Color3;

pub const SEQUENCE_EPSILON: f32 = 1e-4;
pub const MAX_KEYPOINTS: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorSequenceKeypoint {
    pub time: f32,
    pub value: Color3,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NumberSequenceKeypoint {
    pub time: f32,
    pub value: f32,
    pub envelope: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ColorSequence {
    pub keypoints: Vec<ColorSequenceKeypoint>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NumberSequence {
    pub keypoints: Vec<NumberSequenceKeypoint>,
}

fn validate_times(times: impl ExactSizeIterator<Item = f32> + Clone) -> Result<(), String> {
    let count = times.len();
    if count < 2 {
        return Err(String::from("a sequence needs at least two keypoints"));
    }
    if count > MAX_KEYPOINTS {
        return Err(format!("a sequence can have at most {MAX_KEYPOINTS} keypoints"));
    }
    let collected: Vec<f32> = times.collect();
    if collected[0].abs() > SEQUENCE_EPSILON {
        return Err(String::from("the first keypoint must have time 0"));
    }
    if (collected[count - 1] - 1.0).abs() > SEQUENCE_EPSILON {
        return Err(String::from("the last keypoint must have time 1"));
    }
    if collected.windows(2).any(|pair| pair[1] < pair[0]) {
        return Err(String::from("keypoints must be sorted by time"));
    }
    Ok(())
}

impl ColorSequence {
    pub fn constant(color: Color3) -> Self {
        Self::between(color, color)
    }

    pub fn between(start: Color3, end: Color3) -> Self {
        Self { keypoints: vec![ColorSequenceKeypoint { time: 0.0, value: start }, ColorSequenceKeypoint { time: 1.0, value: end }] }
    }

    pub fn from_keypoints(mut keypoints: Vec<ColorSequenceKeypoint>) -> Result<Self, String> {
        validate_times(keypoints.iter().map(|keypoint| keypoint.time))?;
        let last = keypoints.len() - 1;
        keypoints[0].time = 0.0;
        keypoints[last].time = 1.0;
        Ok(Self { keypoints })
    }

    pub fn evaluate(&self, time: f32) -> Color3 {
        let time = time.clamp(0.0, 1.0);
        for pair in self.keypoints.windows(2) {
            let (from, to) = (pair[0], pair[1]);
            if time <= to.time {
                let span = (to.time - from.time).max(SEQUENCE_EPSILON);
                return from.value.lerp(to.value, ((time - from.time) / span).clamp(0.0, 1.0));
            }
        }
        self.keypoints.last().map(|keypoint| keypoint.value).unwrap_or(Color3::WHITE)
    }
}

impl Default for ColorSequence {
    fn default() -> Self {
        Self::constant(Color3::WHITE)
    }
}

impl NumberSequence {
    pub fn constant(value: f32) -> Self {
        Self::between(value, value)
    }

    pub fn between(start: f32, end: f32) -> Self {
        Self {
            keypoints: vec![
                NumberSequenceKeypoint { time: 0.0, value: start, envelope: 0.0 },
                NumberSequenceKeypoint { time: 1.0, value: end, envelope: 0.0 },
            ],
        }
    }

    pub fn from_keypoints(mut keypoints: Vec<NumberSequenceKeypoint>) -> Result<Self, String> {
        validate_times(keypoints.iter().map(|keypoint| keypoint.time))?;
        let last = keypoints.len() - 1;
        keypoints[0].time = 0.0;
        keypoints[last].time = 1.0;
        Ok(Self { keypoints })
    }

    pub fn evaluate(&self, time: f32) -> f32 {
        let time = time.clamp(0.0, 1.0);
        for pair in self.keypoints.windows(2) {
            let (from, to) = (pair[0], pair[1]);
            if time <= to.time {
                let span = (to.time - from.time).max(SEQUENCE_EPSILON);
                let alpha = ((time - from.time) / span).clamp(0.0, 1.0);
                return from.value + (to.value - from.value) * alpha;
            }
        }
        self.keypoints.last().map(|keypoint| keypoint.value).unwrap_or(0.0)
    }
}

impl Default for NumberSequence {
    fn default() -> Self {
        Self::constant(0.0)
    }
}

impl fmt::Display for ColorSequenceKeypoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.time, self.value)
    }
}

impl fmt::Display for NumberSequenceKeypoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {} {}", self.time, self.value, self.envelope)
    }
}

impl fmt::Display for ColorSequence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let parts: Vec<String> = self.keypoints.iter().map(ToString::to_string).collect();
        f.write_str(&parts.join(" "))
    }
}

impl fmt::Display for NumberSequence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let parts: Vec<String> = self.keypoints.iter().map(ToString::to_string).collect();
        f.write_str(&parts.join(" "))
    }
}
