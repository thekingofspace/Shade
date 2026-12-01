# Rendering and frame order

Shade's instances are not Bevy entities. Each frame, systems read the instance tree and update a set of Bevy entities to match it. This page lists those systems in order, shows how the sync works, and explains the GUI layout engine.

## ShadeCorePlugin

`ShadeCorePlugin` (`crates/shade_core/src/render/mod.rs`) is the Bevy plugin shared by Studio and the player. The headless server does not use it: it calls `ScriptRuntime::step` in its own loop every 16.667 ms.

The plugin adds these resources:

| Resource | Holds |
| --- | --- |
| `ActiveGame` | `Option<Instance>`: the game tree being shown. |
| `ScriptRuntimeSlot` | `Option<ScriptRuntime>`: the running scripts, if any. |
| `CameraInputSettings` | Free camera speed and sensitivity. |
| `OutputSink` | The output log. |
| `SceneDirector` | Scene switching state. |
| `ClientNetwork` | The client's network connection. |
| `PartRenderer`, `LightRenderer`, `GuiRenderer`, `WorldGuiRenderer`, `ViewportRenderer` | The entity each instance is drawn with, keyed by instance. |
| `TextureCache`, `GuiFonts` | Loaded textures and fonts. |
| `WorldGuiJobs` | Billboard and surface GUIs to lay out this frame. |
| `InputCapture`, `InputQueue` | Input routing and this frame's input messages. |
| `DisplayControl` | Whether `RunService`'s window and render-scale settings apply. The player turns it on, Studio does not. |

It also adds `ShadePhysicsPlugin` (avian), `EnvironmentPlugin` (sky and post-processing materials), `ShadPlugin` (Shade shaders), `ShadowDitherPlugin` (the part material) and `HighlightPlugin`.

At `Startup`, `spawn_render_world` spawns the main camera, tagged `GameCamera` (HDR, TonyMcMapface tonemapping), and the sun, a `DirectionalLight` tagged `SunLight`.

## Frame order

Every frame runs three groups in `Update`, one after the other. The first two groups are chained inside: each system runs after the one above it.

### 1. Input, scripts and simulation

| System | What it does |
| --- | --- |
| `process_scene_switches` | On a switch request, drops the runtime and starts loading the scene in the background. When the load finishes, starts the new runtime and swaps `ActiveGame`. |
| `input::collect_input` | Turns Bevy input into `InputMessage`s in `InputQueue` and updates the global input snapshot. |
| `gui::input::process_gui_input` | Hit-tests the GUI, turns pointer and key input into `UISink` events and marks what the GUI consumed. |
| `detector::process_detectors` | Raycasts the mouse into the world and produces `InputSinkDetector` events. |
| `scripting::dispatch_input` | Fires `UserInputService`, GUI and detector signals. Without a runtime, GUI and detector signals still fire. |
| `physics::pull_from_physics` | Copies positions and velocities of moving bodies back into their parts. |
| `physics::dispatch_touches` | Fires `Touched` and `TouchEnded`. |
| `frame_heartbeat` | Fires `RunService.Heartbeat`. |
| `step_scripts` | `ScriptRuntime::step`: network input, the scheduler, network output. |
| `frame_pre_simulation` | Fires `RunService.PreSimulation`. |
| `physics::push_to_physics` | Sends forces, impulses and parts moved by scripts to the physics bodies. |
| `physics::sync_assemblies` | Rebuilds physics bodies when parts, welds or collision groups changed. |
| `freecam_controller` | Moves the current camera when its `CameraType` is `Freecam`. |
| `frame_pre_render` | Fires `RunService.PreRender`. |
| `scripting::step_animations` | Advances animation tracks. |
| `physics::solve_welds` | Moves welded parts with their anchor part (see `solve_kinematic_welds`). |
| `step_sounds` | Updates voices, 3D panning and sound events. |
| `sync_camera` | Copies the current `Camera`'s `CFrame` and `FieldOfView` to the `GameCamera` entity. |

Physics, animations, sounds and time of day only advance while `SimulationSettings::enabled` is true. Studio turns it on for play and off when play stops. Welds are solved either way.

### 2. Rendering

| System | File | What it does |
| --- | --- | --- |
| `environment::advance_time_of_day` | `render/environment.rs` | Advances each `TimeOfDay` clock by its `CycleSpeed`. |
| `environment::gather_environment` | `render/environment.rs` | Copies the `Skybox` children, `PostProcessing`, `LightManager` and `Technology` into the `Environment` resource. |
| `shad::poll_shader_graphs` | `render/shad.rs` | Picks up shader graphs compiled in the background. |
| `viewport_frames::prepare_viewport_frames` | `render/viewport_frames.rs` | Gives each `ViewportFrame` a camera, a light, a render layer and a texture. |
| `parts::render_parts` | `render/parts.rs` | Syncs every `BasePart` to a mesh entity, and every `Shadable` to an overlay. |
| `medium::render_media` | `render/medium.rs` | Syncs every `EffectMedium` to a raymarched box. |
| `gui_world::prepare_world_gui` | `render/gui_world.rs` | Places `BillboardGui` and `SurfaceGui` layers in the world and queues them as jobs. |
| `gui::render_gui` | `render/gui.rs` | Lays out every GUI layer and syncs it to `bevy_ui` nodes. |
| `highlight::render_highlights` | `render/highlight.rs` | Draws highlighted parts into a mask image, then one fullscreen pass draws the fill and outline. |
| `lights::render_lights` | `render/lights.rs` | Syncs `PointLight`, `SpotLight`, `SurfaceLight` and `PartLight` to Bevy lights. |
| `environment::apply_atmosphere`, `apply_sun`, `apply_sky`, `apply_camera_effects` | `render/environment.rs` | Apply the `Environment` resource: the atmosphere, the sun and moon, the sky dome, and the camera's fog, color grading and post effects. |
| `input::apply_mouse_behavior` | `input.rs` | Locks, centers or hides the cursor. |
| `exit_when_requested` | `scripting/mod.rs` | Exits the app if a script asked to shut down and `ExitOnShutdown` is set. |

### 3. Display

`display::measure_frame_rate`, `apply_anti_aliasing`, `apply_window_settings` and `apply_render_scale` apply `RunService`'s display properties. They are not chained to each other.

In `Last`, `close_on_exit` runs `BindToClose` handlers when the app exits, and `display::limit_frame_rate` sleeps to honour `MaxFrameRate`.

### What runs a frame late

Some systems use data from the previous frame, because the data is produced later in the order:

- GUI input hit-tests against the layout trees `render_gui` published on the previous frame (`gui::input::publish`).
- `TextScaled` text and `AutomaticSize` text use sizes Bevy measured on the previous frame.
- `ViewportFrame` textures are sized from the `AbsoluteSize` the previous layout computed.

## Syncing instances to entities

Every render system follows the same pattern:

1. Collect the instances to draw from the game tree.
2. Key each one by `Instance::ptr_id()`, a stable number for the life of the instance.
3. Look the key up in the renderer resource. If it is new, spawn an entity and store it.
4. Read the instance's state (a short read lock and a clone) and build a "look" value from it.
5. Compare the look with the one stored last frame. Only when it differs, write the Bevy components or material.
6. At the end, despawn every stored entity whose key was not seen this frame.

Step 5 matters. Writing a component every frame would trigger Bevy's change detection and re-upload materials for nothing.

Here is the pattern stripped down to positions only:

```rust
#[derive(Resource, Default)]
pub struct MarkerRenderer {
    visuals: HashMap<usize, (Entity, Option<Transform>)>,
}

pub fn render_markers(mut commands: Commands, game: Res<ActiveGame>, mut renderer: ResMut<MarkerRenderer>) {
    let parts: Vec<BasePart> = game
        .0
        .as_ref()
        .and_then(|game| game.find_first_child_of_class("Workspace"))
        .map(|workspace| workspace.descendants().iter().filter_map(BasePart::cast).collect())
        .unwrap_or_default();
    let mut seen = HashSet::new();
    for part in parts {
        let key = part.ptr_id();
        seen.insert(key);
        let target = part.read(|state| state.cframe.to_transform());
        let (entity, last) = renderer.visuals.entry(key).or_insert_with(|| (commands.spawn(Transform::default()).id(), None));
        if *last != Some(target) {
            commands.entity(*entity).insert(target);
            *last = Some(target);
        }
    }
    renderer.visuals.retain(|key, (entity, _)| {
        let keep = seen.contains(key);
        if !keep {
            commands.entity(*entity).despawn();
        }
        keep
    });
}
```

Render systems mostly read. When they write back to an instance, they use `update_state` so scripts see a normal `Changed`. Two examples: `render_parts` stores a `MeshPart`'s native mesh size once the mesh loads, and the layout engine stores `AbsolutePosition`, `AbsoluteSize` and `AbsoluteRotation`.

### Where an instance is drawn

`render_mode(instance)` says what the container service means for drawing:

| Container | `RenderMode` |
| --- | --- |
| `Workspace` | `Visible` |
| `RenderedStorage` | `CachedHidden`: entities exist but are hidden, so moving an instance into `Workspace` shows it at once. |
| anything else | `NotRendered` (including `GameStorage`) |

### Preloading

`preload::prepare_preloads` (`render/preload.rs`, after `render_gui`) runs `crate::preload::scan` over the active game's `RenderedStorage` and over every other RenderedStorage a script has used the preload API on. `scan` walks the storage subtree plus the targets added with `RenderedStorage:Preload`, and for each item:

- pins CPU data in `crate::preload` (`PinSet`): `MeshData` for MeshParts and mesh assets, whole `ModelData` for `.fbx` targets, decoded `Pcm` for sounds, and warms the part's mesh collider once (`physics::warm_mesh_collider`). The pin set is rebuilt each frame, so an item that leaves RenderedStorage releases its pins on the next frame;
- asks the `Preparer` (`Drawn`) for GPU readiness: `PartRenderer::prepare_part` (model mesh, `TextureId`, material and `Texture` maps, tiled mesh for the part's scale, material and Shadable shaders), GUI images as `TextureKey::Ui`, `GuiFonts::prepare` for custom fonts, compiled shaders and their textures. Calling the caches each frame keeps their entries from being evicted.

Readiness comes from `TextureCache::misses`/`failures` (a `get` that returned `None` while loading or after a failure), `ModelMeshes`/`TiledMeshes` entries, `ShaderLibrary::error_for` and `mesh::failure`. `preload::publish` stores the counts and wakes `WaitForPreload` waiters and `PreloadAsync` batches.

`PreloadAsync(items, callback?, timeout?)` adds every item as a pinned target (`preload::add`) and registers one `Batch` (`preload::wait_batch`). Each `publish` checks the batch's items against the fresh target states: an item that turned `Ready` or `Failed` queues its callback as a `Pending::call` on the caller's `SchedulerRemote`, and when every item is done the caller's resume is queued after those callbacks, guarded like other waits. Items already settled at registration are handled the same way, so callbacks always run before `PreloadAsync` returns. A timeout is a `schedule_callback` that calls `preload::expire_batch`, which fails the unfinished items and resumes the caller with `false`.

### Residency

Assets stay loaded only while something drawn, something in RenderedStorage or a preload target uses them:

- `TextureCache` evicts entries 600 frames after their last `get`, `ModelMeshes`/`TiledMeshes` after 900 frames, custom fonts (`GuiFonts::sweep`) after 1200 frames. Shared part materials (`LookMaterials`) are reference counted.
- GUI images of hidden objects (`Visible = false` on the object or an ancestor, tracked by `SyncContext::hidden`) are not fetched, and their `ImageNode` is reset so it drops its handle.
- `mesh::hold_mesh` keeps a MeshPart's `MeshData` for colliders and raycasts. `render::release_idle_meshes` (every 2 s) collects the mesh ids used under the Workspace of the active game and of every runtime's game (`memory::track_game`) and `mesh::release_idle_holds` empties holds unused for 10 s. Registering the mesh again refills them.
- Sounds request their PCM only while playing, while a voice exists, or once per `SoundId` to learn `TimeLength`, so `sound::expire_pcm` frees it 20 s later. Wired sounds load graph samples only while playing.
- `ShaderGraphs` remembers the compiled id per shader path and releases the previous id's handles when a path compiles to a new id.

A new part's entity is spawned with its final `Transform`, visibility and mesh, so a part moved or cloned out of RenderedStorage is drawn correctly on its first frame.

### Parts

`render_parts` collects every `BasePart` under `Workspace` (visible), under `RenderedStorage` (hidden) and inside `ViewportFrame`s under `GameUI`. `Union` instances are skipped; the parts inside them are drawn instead.

For each part it keeps a `Visual`: the entity, its `PartMaterial`, the last look, the shadow flag and, if the part's `Material` has a shader, a `ShadMaterial`. Each frame it:

- picks the mesh: a shared shape mesh (`Block`, `Ball`, `Cylinder`, `Wedge`), a loaded `MeshPart` mesh, or a tiled copy when the part has textures;
- sets the `Transform` from `CFrame` and `Size`, and the visibility from the container and `Transparency`;
- resolves textures from the part's `Material` or a child `Texture` through `TextureCache` (loaded in the background);
- builds a `Look` (color, transparency, textures, glow from `LightManager`, tiling) and updates the material only when it changed;
- adds or removes `NotShadowCaster` when `CastShadow` changes;
- puts the entity on a `ViewportFrame`'s render layer if the part is inside one;
- syncs each `Shadable` child to an overlay entity that draws the shader over the part's mesh, inflated by `Inflate`.

### Lights and environment

`render_lights` keeps one Bevy light per Shade light whose parent is a `BasePart`. If a light's kind changes, the old entity is despawned and a new one spawned.

`gather_environment` reads the lighting tree once per frame into the `Environment` resource. The `apply_*` systems and `render_parts` read that resource instead of walking the tree again.

### Screen GUI

`render_gui` handles all 2D GUI:

1. It collects enabled `ScreenGui` layers under `GameUI` and `PluginGUI` (`collect_layers`).
2. It lays each one out at the viewport size with `layout::layout_layer`.
3. It adds the world GUI jobs from `WorldGuiJobs` and, during a scene switch, the transition GUI on top.
4. It publishes the trees to `gui::input` for hit-testing, sorted by `DisplayOrder`.
5. It walks each tree with `sync_nodes`, creating one `bevy_ui` `Node` entity per GUI object (tagged `GuiVisual`, parented with `ChildOf`). Images, text, scroll bars, viewport textures and `Shadable` overlays get child entities.
6. It despawns elements and roots that were not seen.

Z order follows the layer's `ZIndexBehavior`. With `Sibling`, siblings are sorted by `ZIndex` under their parent. With `Global`, every element gets a `GlobalZIndex` from the layer's `DisplayOrder` and its own `ZIndex`.

### World GUI

`prepare_world_gui` handles `BillboardGui` and `SurfaceGui`: those under `GameUI` or `PluginGUI` with an `Adornee`, and those in `Workspace` whose parent is a `BasePart`.

- Most layers are drawn into a texture. Each gets a `Camera2d` that renders to an image on render layer 29, and a quad in the 3D world that shows the image. Texture sizes are rounded up to steps of 32 pixels and capped at 2048.
- A `BillboardGui` with `AlwaysOnTop` is not drawn into a texture. It is projected to the screen and drawn as screen GUI with display order -101 (`BILLBOARD_ORDER`), so the world cannot hide it and `ScreenGui`s with the default `DisplayOrder` draw above it.
- A billboard keeps its layout size until the wanted size drops below 0.8 times or grows past 1.25 times the current one, so small distance changes don't relayout it every frame.

The function only fills `WorldGuiJobs`. `render_gui`, which runs next, lays the jobs out and targets each one at its camera.

### Viewport frames

`prepare_viewport_frames` gives each `ViewportFrame` under `GameUI`:

- its own render layer, starting at 64 and reused when a frame goes away,
- a `Camera3d` that renders that layer into an image (order -20, `Msaa::Sample4`),
- a `DirectionalLight` on the same layer, from the frame's `LightDirection` and `LightColor`.

The camera copies the `CFrame` and `FieldOfView` of the frame's `CurrentCamera`. `render_parts` then puts the parts inside the frame on its layer (`viewport_frames::layer_for`), and `render_gui` shows the texture (`viewport_frames::texture_for`).

### Render layers and camera order

| Layer | Used for |
| --- | --- |
| 0 | the world |
| 28 | the Highlight mask |
| 29 | world GUI textures |
| 30 | the upscale camera when `RenderScale` is not 1 |
| 64 and up | one per `ViewportFrame` |

| Camera order | Camera |
| --- | --- |
| -30 | the Highlight mask camera |
| -20 | viewport frame cameras |
| -10 | world GUI texture cameras |
| 0 | `GameCamera` |
| 1 | the upscale camera |

## The GUI layout engine

`crates/shade_core/src/gui/layout.rs` turns a GUI tree into positions and sizes. It is plain Rust with no Bevy entities, so it is easy to test.

### Entry points

| Function | Use |
| --- | --- |
| `layout_layer(layer, size, origin)` | Lays out a `ScreenGui`, `BillboardGui`, `SurfaceGui` or plugin widget at `size`. `origin` is an `Affine2` placed in front of every transform. |
| `layout_detached(object, size)` | Lays out a lone GUI object that has no layer, like a scene transition GUI. |
| `draw_order(tree)` | The visible nodes in drawing order, following `ZIndexBehavior`. |
| `contains(node, point)` | Whether a screen point is inside a node, rotation included. |

The result is a `LayoutTree` (the layer, its state, its modifiers, its size and its top nodes). Each `LayoutNode` holds the instance, its `ElementKind`, a copy of its state, its modifiers, its local position and size, its absolute rectangle, its UI scale, its `Affine2` transform, clipping data, scroll data and its children.

### What gets laid out

Only these classes are laid out as elements (`ElementKind::of`): `Frame`, `TextLabel`, `ImageLabel`, `ScrollingFrame`, `CanvasGroup` and `ViewportFrame`. Other children are modifiers. `gather` collects them into a `Modifiers` value: the first `UIStroke`, `UICorner`, `UIGradient`, `UIPadding`, `UIListLayout` or `UIGridLayout`, `UIScale`, `UISizeConstraint`, `UIAspectRatioConstraint`, `UITextSizeConstraint` and `UISink`, plus every `Shadable`.

### How a size and position are computed

A `UDim` resolves as `scale * parent_length + offset * ui_scale`, where `ui_scale` is the product of the `UIScale` modifiers above.

For each child of a container:

1. The basis is the container's content area. `SizeConstraint` can replace it with the width on both axes (`RelativeXX`) or the height on both axes (`RelativeYY`).
2. `Size` is resolved against the basis.
3. `UISizeConstraint` clamps it, and `UIAspectRatioConstraint` fixes its ratio (`FitWithinMaxSize`, or `ScaleWithParentSize` with a `DominantAxis`).
4. The child's own `UIScale` multiplies it.
5. `Position` is resolved against the content area, and `AnchorPoint * size` is subtracted.

`UIPadding` on the container shrinks the content area first.

### Lists and grids

If the container has a `UIListLayout` or a `UIGridLayout`, its visible children are sorted by `SortOrder` (`LayoutOrder`, `Name` or `Custom`) and placed by `list_placements` or `grid_placements` instead of by `Position`. The layout's `AbsoluteContentSize` (and for grids `AbsoluteCellSize` and `AbsoluteCellCount`) is stored back on the layout instance.

### Automatic size and scrolling

With `AutomaticSize`, a `TextLabel` first grows to fit its measured `TextBounds`. Any element then lays out its children, grows to fit their extent on the chosen axes, and lays them out again if it grew.

A `ScrollingFrame` lays its children out on a canvas (`CanvasSize`, grown by `AutomaticCanvasSize`). It decides which scroll bars are needed, shrinks the window for bars that are inset, clamps `CanvasPosition` to the canvas and lays out again when the position or canvas changed. `AbsoluteCanvasSize`, `AbsoluteWindowSize` and `CanvasPosition` are stored back.

### Rotation and clipping

Each node's `Affine2` transform is its parent's transform, then a move to its position and a rotation by `Rotation` around its center. Hit-testing and drawing both use it.

`ClipsDescendants`, every `ScrollingFrame` and every `CanvasGroup` clip their children. Each clipping node gets a clip id, and each node lists the clip ids above it (`clipped_by`).

### Writing results back

The layout collects computed values in a `Context` and calls `Context::apply` at the end. That writes each value with `update_state`, and only if it differs. Scripts get `Changed` for `AbsolutePosition`, `AbsoluteSize` and `AbsoluteRotation` only when they really change, not every frame.

### Testing the layout

Build a tree with plain instances and call `layout_layer`; no Bevy app is needed. This is part of the module's own test, where `frame` is a small helper that creates a `Frame` with a size under a parent:

```rust
let gui = Instance::new("ScreenGui").unwrap();
let panel = frame(&gui, UDim2::from_components(0.5, 0.0, 0.0, 200.0));
panel.set_property("Position", Variant::UDim2(UDim2::from_scale(0.5, 0.5))).unwrap();
panel.set_property("AnchorPoint", Variant::Vector2(Vector2::new(0.5, 0.5))).unwrap();
let tree = layout_layer(&gui, Vec2::new(800.0, 600.0), Affine2::IDENTITY).unwrap();
assert_eq!(panel.get_property("AbsoluteSize").unwrap(), Variant::Vector2(Vector2::new(400.0, 200.0)));
assert_eq!(panel.get_property("AbsolutePosition").unwrap(), Variant::Vector2(Vector2::new(200.0, 200.0)));
```
