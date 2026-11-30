use std::sync::atomic::{AtomicU64, Ordering};

use bevy::camera::Exposure;
use bevy::light::AmbientLight;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use crossbeam_channel::{Receiver, Sender, bounded};
use parking_lot::Mutex;

use super::GameCamera;

#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct CameraOffset(pub Transform);

#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct GameCameraRig(pub Transform);

#[derive(Component, Clone, Copy, Debug, PartialEq)]
#[require(Camera3d, Exposure, AmbientLight, bevy::camera::Hdr)]
pub struct GameView {
    pub offset: Transform,
    pub follow: bool,
}

impl Default for GameView {
    fn default() -> Self {
        Self { offset: Transform::IDENTITY, follow: true }
    }
}

pub type GameViews = Or<(With<GameCamera>, With<GameView>)>;

pub fn follow_game_views(rig: Res<GameCameraRig>, main: Query<&Projection, (With<GameCamera>, Without<GameView>)>, mut views: Query<(&GameView, &mut Transform, &mut Projection), Without<GameCamera>>) {
    let field_of_view = main.iter().next().and_then(|projection| match projection {
        Projection::Perspective(perspective) => Some(perspective.fov),
        _ => None,
    });
    for (view, mut transform, mut projection) in &mut views {
        if !view.follow {
            continue;
        }
        let desired = rig.0 * view.offset;
        if *transform != desired {
            *transform = desired;
        }
        if let (Some(fov), Projection::Perspective(perspective)) = (field_of_view, projection.as_mut())
            && perspective.fov != fov
        {
            perspective.fov = fov;
        }
    }
}

#[derive(Clone, Debug)]
pub struct CapturedFrame {
    pub frame: u64,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

struct FrameTapSlot {
    id: u64,
    every: u64,
    sender: Sender<CapturedFrame>,
}

static FRAME_TAPS: Mutex<Vec<FrameTapSlot>> = Mutex::new(Vec::new());
static NEXT_TAP: AtomicU64 = AtomicU64::new(1);

pub struct FrameTap {
    id: u64,
    receiver: Receiver<CapturedFrame>,
}

impl FrameTap {
    pub fn receiver(&self) -> &Receiver<CapturedFrame> {
        &self.receiver
    }

    pub fn drain(&self) -> Vec<CapturedFrame> {
        self.receiver.try_iter().collect()
    }
}

impl Drop for FrameTap {
    fn drop(&mut self) {
        FRAME_TAPS.lock().retain(|tap| tap.id != self.id);
    }
}

pub fn capture_frames(every: u32, capacity: usize) -> FrameTap {
    let (sender, receiver) = bounded(capacity.max(1));
    let id = NEXT_TAP.fetch_add(1, Ordering::Relaxed);
    FRAME_TAPS.lock().push(FrameTapSlot { id, every: every.max(1) as u64, sender });
    FrameTap { id, receiver }
}

pub fn request_frame_captures(mut commands: Commands, mut frame: Local<u64>) {
    *frame += 1;
    let number = *frame;
    let due: Vec<Sender<CapturedFrame>> = FRAME_TAPS.lock().iter().filter(|tap| number % tap.every == 0 && !tap.sender.is_full()).map(|tap| tap.sender.clone()).collect();
    if due.is_empty() {
        return;
    }
    commands.spawn(Screenshot::primary_window()).observe(move |captured: On<ScreenshotCaptured>| {
        let image = captured.image.clone();
        let due = due.clone();
        crate::tasks::spawn_blocking(move || {
            let Ok(image) = image.try_into_dynamic() else {
                return;
            };
            let rgba = image.to_rgba8();
            let frame = CapturedFrame { frame: number, width: rgba.width(), height: rgba.height(), rgba: rgba.into_raw() };
            for sender in &due {
                let _ = sender.try_send(frame.clone());
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_views_follow_the_camera_rig() {
        let mut app = App::new();
        let rig = Transform::from_xyz(10.0, 2.0, -4.0).looking_at(Vec3::ZERO, Vec3::Y);
        app.insert_resource(GameCameraRig(rig)).add_systems(Update, follow_game_views);
        app.world_mut().spawn((GameCamera, Transform::default(), Projection::Perspective(PerspectiveProjection { fov: 1.1, ..Default::default() })));
        let eye = Transform::from_xyz(-0.032, 1.6, 0.0);
        let view = app.world_mut().spawn((GameView { offset: eye, follow: true }, Transform::default(), Projection::Perspective(PerspectiveProjection::default()))).id();
        let fixed = app.world_mut().spawn((GameView { offset: eye, follow: false }, Transform::from_xyz(1.0, 1.0, 1.0), Projection::Perspective(PerspectiveProjection::default()))).id();
        app.update();
        let transform = *app.world().get::<Transform>(view).unwrap();
        assert!(transform.translation.distance((rig * eye).translation) < 1e-5);
        match app.world().get::<Projection>(view).unwrap() {
            Projection::Perspective(perspective) => assert_eq!(perspective.fov, 1.1),
            _ => panic!("expected a perspective projection"),
        }
        assert_eq!(app.world().get::<Transform>(fixed).unwrap().translation, Vec3::ONE);
    }
}

