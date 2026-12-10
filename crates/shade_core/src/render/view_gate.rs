use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use bevy::camera::CameraOutputMode;
use bevy::prelude::*;
use bevy::render::render_resource::{BlendComponent, BlendFactor, BlendOperation, BlendState, PipelineCache};
use bevy::render::{Render, RenderApp, RenderSystems};

use super::{ActiveGame, GameCamera};

pub const TIMEOUT: f64 = 2.0;
const SETTLE_FRAMES: u64 = 3;
const CLEAN_FRAMES: u64 = 2;

static REQUESTED: AtomicBool = AtomicBool::new(false);
static RENDERED: AtomicU64 = AtomicU64::new(0);
static LAST_BUSY: AtomicU64 = AtomicU64::new(0);

pub fn hold() {
    REQUESTED.store(true, Ordering::Release);
}

struct Closed {
    since: f64,
    frame: u64,
    restore: CameraOutputMode,
}

#[derive(Resource, Default)]
pub struct ViewGate {
    seen: bool,
    closed: Option<Closed>,
}

impl ViewGate {
    pub fn is_closed(&self) -> bool {
        self.closed.is_some()
    }
}

pub struct ViewGatePlugin;

impl Plugin for ViewGatePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ViewGate>();
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app.add_systems(Render, count_waiting.after(RenderSystems::Render).before(RenderSystems::Cleanup));
        }
    }
}

fn blank() -> CameraOutputMode {
    let keep = BlendComponent { src_factor: BlendFactor::Zero, dst_factor: BlendFactor::One, operation: BlendOperation::Add };
    CameraOutputMode::Write { blend_state: Some(BlendState { color: keep, alpha: keep }), clear_color: ClearColorConfig::Default }
}

fn count_waiting(cache: Res<PipelineCache>) {
    let frame = RENDERED.load(Ordering::Acquire) + 1;
    if cache.waiting_pipelines().next().is_some() {
        LAST_BUSY.store(frame, Ordering::Release);
    }
    RENDERED.store(frame, Ordering::Release);
}

pub fn rendered_frames() -> u64 {
    RENDERED.load(Ordering::Acquire)
}

pub fn ready(since_frame: u64) -> bool {
    let rendered = RENDERED.load(Ordering::Acquire);
    rendered >= since_frame + SETTLE_FRAMES && LAST_BUSY.load(Ordering::Acquire) + CLEAN_FRAMES <= rendered
}

pub fn gate_view(mut gate: ResMut<ViewGate>, game: Res<ActiveGame>, time: Res<Time<Real>>, mut cameras: Query<&mut Camera, With<GameCamera>>) {
    let first = game.0.is_some() && !gate.seen;
    gate.seen |= game.0.is_some();
    let requested = REQUESTED.swap(false, Ordering::AcqRel);
    let now = time.elapsed_secs_f64();
    if (first || requested) && gate.closed.is_none() {
        let Ok(mut camera) = cameras.single_mut() else {
            return;
        };
        let restore = std::mem::replace(&mut camera.output_mode, blank());
        gate.closed = Some(Closed { since: now, frame: RENDERED.load(Ordering::Acquire), restore });
        return;
    }
    let Some(closed) = &gate.closed else {
        return;
    };
    if now - closed.since < TIMEOUT && !ready(closed.frame) {
        return;
    }
    if let Some(closed) = gate.closed.take()
        && let Ok(mut camera) = cameras.single_mut()
    {
        camera.output_mode = closed.restore;
    }
}
