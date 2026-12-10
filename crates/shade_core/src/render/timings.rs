use std::collections::HashMap;
use std::time::Instant;

use bevy::diagnostic::{Diagnostic, DiagnosticPath, Diagnostics, DiagnosticsStore, FrameTimeDiagnosticsPlugin, RegisterDiagnostic};
use bevy::prelude::*;
use bevy::render::diagnostic::RenderDiagnosticsPlugin;
use bevy::render::renderer::render_system;
use bevy::render::{Render, RenderApp, RenderSystems};

pub const ENV: &str = "SHADE_FRAME_TIMINGS";
const MAIN_CPU: DiagnosticPath = DiagnosticPath::const_new("shade/main_cpu");
const REPORT_SECONDS: f32 = 1.0;
const GPU_PREFIX: &str = "render/";
const GPU_SUFFIX: &str = "/elapsed_gpu";

pub fn enabled() -> bool {
    std::env::var_os(ENV).is_some_and(|value| !value.is_empty() && value != "0")
}

fn gpu_spans() -> bool {
    std::env::var_os(ENV).is_none_or(|value| value != "cpu")
}

pub struct FrameTimingsPlugin;

impl Plugin for FrameTimingsPlugin {
    fn build(&self, app: &mut App) {
        if !enabled() {
            return;
        }
        if !app.is_plugin_added::<FrameTimeDiagnosticsPlugin>() {
            app.add_plugins(FrameTimeDiagnosticsPlugin::default());
        }
        if gpu_spans() {
            app.add_plugins(RenderDiagnosticsPlugin);
        }
        app.register_diagnostic(Diagnostic::new(MAIN_CPU).with_suffix("ms"))
            .init_resource::<Timings>()
            .add_systems(First, mark_start)
            .add_systems(Last, (mark_end.before(super::display::limit_frame_rate), report.after(mark_end)));
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app.init_resource::<RenderClock>().add_systems(
                Render,
                (
                    render_start.in_set(RenderSystems::ExtractCommands),
                    submit_start.in_set(RenderSystems::Render).before(render_system),
                    submit_end.in_set(RenderSystems::Render).after(render_system),
                    render_end.in_set(RenderSystems::PostCleanup),
                ),
            );
        }
    }
}

#[derive(Resource, Default)]
struct RenderClock {
    start: Option<Instant>,
    submit: Option<Instant>,
}

static RENDER_SAMPLES: parking_lot::Mutex<(Vec<f64>, Vec<f64>)> = parking_lot::Mutex::new((Vec::new(), Vec::new()));

fn render_start(mut clock: ResMut<RenderClock>) {
    clock.start = Some(Instant::now());
}

fn submit_start(mut clock: ResMut<RenderClock>) {
    clock.submit = Some(Instant::now());
}

fn submit_end(mut clock: ResMut<RenderClock>) {
    if let Some(submit) = clock.submit.take() {
        RENDER_SAMPLES.lock().1.push(submit.elapsed().as_secs_f64() * 1000.0);
    }
}

fn render_end(mut clock: ResMut<RenderClock>) {
    if let Some(start) = clock.start.take() {
        RENDER_SAMPLES.lock().0.push(start.elapsed().as_secs_f64() * 1000.0);
    }
}

#[derive(Resource, Default)]
struct Timings {
    start: Option<Instant>,
    elapsed: f32,
    seen: HashMap<String, Instant>,
    samples: HashMap<String, Vec<f64>>,
}

fn mark_start(mut timings: ResMut<Timings>) {
    timings.start = Some(Instant::now());
}

fn mark_end(timings: Res<Timings>, mut diagnostics: Diagnostics) {
    if let Some(start) = timings.start {
        diagnostics.add_measurement(&MAIN_CPU, || start.elapsed().as_secs_f64() * 1000.0);
    }
}

fn median(values: &mut [f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}

fn report(store: Res<DiagnosticsStore>, time: Res<Time<Real>>, mut timings: ResMut<Timings>) {
    let timings = &mut *timings;
    for diagnostic in store.iter() {
        let path = diagnostic.path().as_str();
        let wanted = path == MAIN_CPU.as_str() || path == FrameTimeDiagnosticsPlugin::FRAME_TIME.as_str() || (path.starts_with(GPU_PREFIX) && path.ends_with(GPU_SUFFIX));
        if !wanted {
            continue;
        }
        let Some(measurement) = diagnostic.measurement() else {
            continue;
        };
        if timings.seen.get(path) == Some(&measurement.time) {
            continue;
        }
        timings.seen.insert(path.to_string(), measurement.time);
        timings.samples.entry(path.to_string()).or_default().push(measurement.value);
    }
    timings.elapsed += time.delta_secs();
    if timings.elapsed < REPORT_SECONDS {
        return;
    }
    timings.elapsed = 0.0;
    let mut frame = 0.0;
    let mut main = 0.0;
    let mut gpu_total = 0.0;
    let mut passes: Vec<(String, f64)> = Vec::new();
    for (path, values) in timings.samples.iter_mut() {
        let value = median(values);
        if path == FrameTimeDiagnosticsPlugin::FRAME_TIME.as_str() {
            frame = value;
        } else if path == MAIN_CPU.as_str() {
            main = value;
        } else {
            let name = &path[GPU_PREFIX.len()..path.len() - GPU_SUFFIX.len()];
            if !name.contains('/') {
                gpu_total += value;
            }
            passes.push((name.to_string(), value));
        }
    }
    timings.samples.clear();
    let (render, submit) = {
        let mut samples = RENDER_SAMPLES.lock();
        let render = median(&mut samples.0);
        let submit = median(&mut samples.1);
        samples.0.clear();
        samples.1.clear();
        (render, submit)
    };
    passes.sort_by(|a, b| b.1.total_cmp(&a.1));
    let detail: Vec<String> = passes.iter().filter(|(_, value)| *value >= 0.005).map(|(name, value)| format!("{name}={value:.3}")).collect();
    info!(target: "shade::timings", "TIMINGS frame={frame:.3} main_cpu={main:.3} gpu={gpu_total:.3} | {}", detail.join(" "));
    info!(target: "shade::timings", "RENDERCPU render_cpu={render:.3} submit_cpu={submit:.3}");
}
