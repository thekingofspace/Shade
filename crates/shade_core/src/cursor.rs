use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};

use bevy::asset::RenderAssetUsages;
use bevy::ecs::change_detection::Tick;
use bevy::ecs::system::SystemChangeTick;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::window::{CursorIcon, CustomCursor, CustomCursorImage, PrimaryWindow, SystemCursorIcon};

use crate::enums::{CursorType, ShadeEnum};
use crate::input::InputCapture;
use crate::instance::classes::InputServiceState;
use crate::output::OutputSink;
use crate::render::ActiveGame;

pub const MAX_ICON_SIZE: u32 = 128;
const MAX_CACHED_ICONS: usize = 8;

static SINK_CURSOR: AtomicU32 = AtomicU32::new(0);
static DETECTOR_CURSOR: AtomicU32 = AtomicU32::new(0);

fn load(slot: &AtomicU32) -> CursorType {
    CursorType::from_value(slot.load(Ordering::Acquire)).unwrap_or_default()
}

pub fn set_sink_cursor(cursor: CursorType) {
    SINK_CURSOR.store(cursor.value(), Ordering::Release);
}

pub fn set_detector_cursor(cursor: CursorType) {
    DETECTOR_CURSOR.store(cursor.value(), Ordering::Release);
}

pub fn sink_cursor() -> CursorType {
    load(&SINK_CURSOR)
}

pub fn detector_cursor() -> CursorType {
    load(&DETECTOR_CURSOR)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CursorChoice {
    System(CursorType),
    Image(String),
}

pub fn resolve(sink: CursorType, detector: CursorType, icon: &str, global: CursorType) -> CursorChoice {
    if sink != CursorType::Default {
        return CursorChoice::System(sink);
    }
    if detector != CursorType::Default {
        return CursorChoice::System(detector);
    }
    if !icon.is_empty() {
        return CursorChoice::Image(icon.to_string());
    }
    CursorChoice::System(match global {
        CursorType::Default => CursorType::Arrow,
        other => other,
    })
}

pub fn system_icon(cursor: CursorType) -> SystemCursorIcon {
    match cursor {
        CursorType::Default | CursorType::Arrow => SystemCursorIcon::Default,
        CursorType::Pointer => SystemCursorIcon::Pointer,
        CursorType::Text => SystemCursorIcon::Text,
        CursorType::VerticalText => SystemCursorIcon::VerticalText,
        CursorType::Crosshair => SystemCursorIcon::Crosshair,
        CursorType::Move => SystemCursorIcon::Move,
        CursorType::Grab => SystemCursorIcon::Grab,
        CursorType::Grabbing => SystemCursorIcon::Grabbing,
        CursorType::Wait => SystemCursorIcon::Wait,
        CursorType::Progress => SystemCursorIcon::Progress,
        CursorType::NotAllowed => SystemCursorIcon::NotAllowed,
        CursorType::NoDrop => SystemCursorIcon::NoDrop,
        CursorType::Help => SystemCursorIcon::Help,
        CursorType::ContextMenu => SystemCursorIcon::ContextMenu,
        CursorType::Cell => SystemCursorIcon::Cell,
        CursorType::Alias => SystemCursorIcon::Alias,
        CursorType::Copy => SystemCursorIcon::Copy,
        CursorType::AllScroll => SystemCursorIcon::AllScroll,
        CursorType::ZoomIn => SystemCursorIcon::ZoomIn,
        CursorType::ZoomOut => SystemCursorIcon::ZoomOut,
        CursorType::EResize => SystemCursorIcon::EResize,
        CursorType::NResize => SystemCursorIcon::NResize,
        CursorType::NeResize => SystemCursorIcon::NeResize,
        CursorType::NwResize => SystemCursorIcon::NwResize,
        CursorType::SResize => SystemCursorIcon::SResize,
        CursorType::SeResize => SystemCursorIcon::SeResize,
        CursorType::SwResize => SystemCursorIcon::SwResize,
        CursorType::WResize => SystemCursorIcon::WResize,
        CursorType::EwResize => SystemCursorIcon::EwResize,
        CursorType::NsResize => SystemCursorIcon::NsResize,
        CursorType::NeswResize => SystemCursorIcon::NeswResize,
        CursorType::NwseResize => SystemCursorIcon::NwseResize,
        CursorType::ColResize => SystemCursorIcon::ColResize,
        CursorType::RowResize => SystemCursorIcon::RowResize,
    }
}

pub struct DecodedIcon {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

pub fn decode_icon(bytes: &[u8]) -> Option<DecodedIcon> {
    let image = image::load_from_memory(bytes).ok()?;
    let image = if image.width() > MAX_ICON_SIZE || image.height() > MAX_ICON_SIZE {
        image.resize(MAX_ICON_SIZE, MAX_ICON_SIZE, image::imageops::FilterType::Triangle)
    } else {
        image
    };
    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    (width > 0 && height > 0).then(|| DecodedIcon { rgba: rgba.into_raw(), width, height })
}

enum IconSlot {
    Loading(crossbeam_channel::Receiver<Option<DecodedIcon>>),
    Ready(Handle<Image>, (u16, u16)),
    Failed,
}

#[derive(Default)]
pub struct CursorState {
    applied: Option<CursorIcon>,
    written: Option<Tick>,
    icons: HashMap<String, IconSlot>,
    order: Vec<String>,
}

impl CursorState {
    fn icon(&mut self, path: &str, project: Option<&crate::scene::ActiveProject>, images: &mut Assets<Image>, output: Option<&OutputSink>) -> Option<CursorIcon> {
        if !self.icons.contains_key(path) {
            let Some(project) = project else {
                return None;
            };
            let file = project.vfs.root().join(path);
            let (sender, receiver) = crossbeam_channel::bounded(1);
            crate::tasks::spawn_blocking(move || {
                let decoded = crate::pack::read(&file).ok().and_then(|bytes| decode_icon(&bytes));
                let _ = sender.send(decoded);
            });
            self.icons.insert(path.to_string(), IconSlot::Loading(receiver));
            self.order.push(path.to_string());
            while self.order.len() > MAX_CACHED_ICONS {
                let evicted = self.order.remove(0);
                self.icons.remove(&evicted);
            }
        }
        let slot = self.icons.get_mut(path)?;
        if let IconSlot::Loading(receiver) = slot {
            match receiver.try_recv() {
                Ok(Some(decoded)) => {
                    let hotspot = ((decoded.width / 2) as u16, (decoded.height / 2) as u16);
                    let image = Image::new(
                        Extent3d { width: decoded.width, height: decoded.height, depth_or_array_layers: 1 },
                        TextureDimension::D2,
                        decoded.rgba,
                        TextureFormat::Rgba8UnormSrgb,
                        RenderAssetUsages::MAIN_WORLD,
                    );
                    *slot = IconSlot::Ready(images.add(image), hotspot);
                }
                Ok(None) | Err(crossbeam_channel::TryRecvError::Disconnected) => {
                    if let Some(output) = output {
                        output.warn(format!("UserInputService.MouseIcon: {path} could not be loaded as an image"));
                    }
                    *slot = IconSlot::Failed;
                }
                Err(crossbeam_channel::TryRecvError::Empty) => {}
            }
        }
        match slot {
            IconSlot::Ready(handle, hotspot) => {
                Some(CursorIcon::Custom(CustomCursor::Image(CustomCursorImage { handle: handle.clone(), hotspot: *hotspot, ..default() })))
            }
            _ => None,
        }
    }
}

fn service_cursor(game: &ActiveGame) -> (CursorType, String) {
    game.0
        .as_ref()
        .and_then(|game| crate::instance::game::get_service(game, "UserInputService"))
        .and_then(|service| service.with_state(|state: &InputServiceState| (state.mouse_cursor, state.mouse_icon.clone())))
        .unwrap_or_default()
}

pub fn apply_cursor(
    mut commands: Commands,
    game: Res<ActiveGame>,
    capture: Res<InputCapture>,
    project: Option<Res<crate::scene::ActiveProject>>,
    output: Option<Res<OutputSink>>,
    mut images: ResMut<Assets<Image>>,
    mut windows: Query<(Entity, Option<&mut CursorIcon>), With<PrimaryWindow>>,
    ticks: SystemChangeTick,
    mut state: Local<CursorState>,
) {
    let Ok((entity, current)) = windows.single_mut() else {
        return;
    };
    let active = capture.enabled && (capture.viewport.is_none() || capture.gui) && game.0.is_some();
    if !active {
        let written = state.written.take();
        if let Some(applied) = state.applied.take()
            && let Some(mut current) = current
            && *current == applied
            && written.is_none_or(|tick| current.last_changed() == tick)
        {
            *current = CursorIcon::System(SystemCursorIcon::Default);
        }
        return;
    }
    let (global, icon) = service_cursor(&game);
    let wanted = match resolve(sink_cursor(), detector_cursor(), &icon, global) {
        CursorChoice::System(cursor) => CursorIcon::System(system_icon(cursor)),
        CursorChoice::Image(path) => state
            .icon(&path, project.as_deref(), &mut images, output.as_deref())
            .unwrap_or_else(|| CursorIcon::System(system_icon(if global == CursorType::Default { CursorType::Arrow } else { global }))),
    };
    match current {
        Some(mut current) => {
            if *current != wanted {
                *current = wanted.clone();
                state.written = Some(ticks.this_run());
            } else if state.written.is_none() {
                state.written = Some(current.last_changed());
            }
        }
        None => {
            commands.entity(entity).insert(wanted.clone());
            state.written = None;
        }
    }
    state.applied = Some(wanted);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hovered_sink_wins_over_detector_icon_and_global() {
        assert_eq!(resolve(CursorType::Pointer, CursorType::Grab, "cursor.png", CursorType::Crosshair), CursorChoice::System(CursorType::Pointer));
        assert_eq!(resolve(CursorType::Default, CursorType::Grab, "cursor.png", CursorType::Crosshair), CursorChoice::System(CursorType::Grab));
        assert_eq!(resolve(CursorType::Default, CursorType::Default, "cursor.png", CursorType::Crosshair), CursorChoice::Image(String::from("cursor.png")));
        assert_eq!(resolve(CursorType::Default, CursorType::Default, "", CursorType::Crosshair), CursorChoice::System(CursorType::Crosshair));
        assert_eq!(resolve(CursorType::Default, CursorType::Default, "", CursorType::Default), CursorChoice::System(CursorType::Arrow));
        assert_eq!(resolve(CursorType::Arrow, CursorType::Default, "", CursorType::Text), CursorChoice::System(CursorType::Arrow));
    }

    #[test]
    fn every_cursor_type_maps_to_a_system_cursor() {
        for item in crate::enums::CURSOR_TYPE.all_items() {
            let cursor = CursorType::from_item(item).unwrap();
            let icon = system_icon(cursor);
            if !matches!(cursor, CursorType::Default | CursorType::Arrow) {
                assert_ne!(icon, SystemCursorIcon::Default, "{item}");
            }
        }
    }

    fn window_cursor(app: &mut App) -> Option<CursorIcon> {
        let mut query = app.world_mut().query_filtered::<&CursorIcon, With<PrimaryWindow>>();
        query.iter(app.world()).next().cloned()
    }

    #[test]
    fn hovered_sink_overrides_the_global_cursor_on_the_window() {
        use crate::datatypes::UDim2;
        use crate::instance::{ClassHandle, DataModel, Instance, Variant};
        use bevy::input::keyboard::KeyboardInput;
        use bevy::math::Affine2;

        let _serial = crate::gui::input::TEST_LOCK.lock();
        crate::gui::input::reset_for_tests();
        let game = DataModel::new(None);
        let service = crate::instance::game::get_service(game.instance(), "UserInputService").unwrap();
        service.set_property("MouseCursor", Variant::Enum(CursorType::Crosshair.to_item())).unwrap();
        let gui = Instance::new("ScreenGui").unwrap();
        let frame = Instance::new("Frame").unwrap();
        frame.set_property("Size", Variant::UDim2(UDim2::from_offset(100.0, 50.0))).unwrap();
        frame.set_property("Position", Variant::UDim2(UDim2::from_offset(10.0, 10.0))).unwrap();
        frame.set_parent(Some(&gui)).unwrap();
        let sink = Instance::new("UISink").unwrap();
        sink.set_property("HoverCursor", Variant::Enum(CursorType::Pointer.to_item())).unwrap();
        sink.set_parent(Some(&frame)).unwrap();
        let tree = crate::gui::layout::layout_layer(&gui, Vec2::new(800.0, 600.0), Affine2::IDENTITY).unwrap();
        crate::gui::input::publish([&tree]);
        let mut app = App::new();
        app.insert_resource(ActiveGame(Some(game.instance().clone())))
            .insert_resource(InputCapture::default())
            .init_resource::<crate::input::InputQueue>()
            .init_resource::<Assets<Image>>()
            .add_message::<KeyboardInput>()
            .add_systems(Update, (crate::gui::input::process_gui_input, apply_cursor).chain());
        app.world_mut().spawn((Window::default(), PrimaryWindow));
        crate::input::update_snapshot(|snapshot| snapshot.mouse_position = Vec2::new(400.0, 300.0));
        app.update();
        assert_eq!(window_cursor(&mut app), Some(CursorIcon::System(SystemCursorIcon::Crosshair)));
        crate::input::update_snapshot(|snapshot| snapshot.mouse_position = Vec2::new(40.0, 30.0));
        app.update();
        assert_eq!(sink_cursor(), CursorType::Pointer);
        assert_eq!(window_cursor(&mut app), Some(CursorIcon::System(SystemCursorIcon::Pointer)));
        sink.set_property("HoverCursor", Variant::Enum(CursorType::Default.to_item())).unwrap();
        app.update();
        assert_eq!(window_cursor(&mut app), Some(CursorIcon::System(SystemCursorIcon::Crosshair)));
        sink.set_property("HoverCursor", Variant::Enum(CursorType::Pointer.to_item())).unwrap();
        app.update();
        app.world_mut().resource_mut::<InputCapture>().enabled = false;
        app.world_mut().resource_mut::<InputCapture>().gui = true;
        app.update();
        assert_eq!(sink_cursor(), CursorType::Default);
        assert_eq!(window_cursor(&mut app), Some(CursorIcon::System(SystemCursorIcon::Default)));
        crate::gui::input::reset_for_tests();
    }

    #[test]
    fn large_icons_are_scaled_down() {
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(image::RgbaImage::new(512, 256)).write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png).unwrap();
        let decoded = decode_icon(&bytes).unwrap();
        assert_eq!((decoded.width, decoded.height), (MAX_ICON_SIZE, MAX_ICON_SIZE / 2));
        assert_eq!(decoded.rgba.len(), (decoded.width * decoded.height * 4) as usize);
        assert!(decode_icon(b"not an image").is_none());
    }
}
