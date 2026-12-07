use std::collections::{HashMap, HashSet};

use bevy::asset::{Handle, RenderAssetUsages, uuid_handle};
use bevy::camera::primitives::Aabb;
use bevy::camera::visibility::NoAutoAabb;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::pbr::{ExtendedMaterial, MaterialExtension, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::{Shader, ShaderRef};
use rayon::prelude::*;

use super::ActiveGame;
use super::parts::map_path;
use super::textures::{TextureCache, TextureKey};
use crate::instance::Instance;
use crate::instance::trail::{TRAIL, TrailState, world_points};
use crate::scene::ActiveProject;
use crate::trail::{Ribbon, TrailNode, TrailPath};

const SHADER: Handle<Shader> = uuid_handle!("6c3f8a21-9d54-4e7b-a1c0-5b2e7d9f4a38");
const PARALLEL_CHUNK: usize = 4;
const PARALLEL_MIN: usize = 16;

pub type TrailMaterial = ExtendedMaterial<StandardMaterial, TrailShading>;

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug, Default)]
pub struct TrailShading {
    #[uniform(100)]
    pub settings: Vec4,
}

impl MaterialExtension for TrailShading {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Handle(SHADER)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct TrailLook {
    texture: Option<AssetId<Image>>,
    emission: u32,
    influence: u32,
    brightness: u32,
}

impl TrailLook {
    fn new(state: &TrailState, texture: Option<&Handle<Image>>) -> Self {
        Self {
            texture: texture.map(Handle::id),
            emission: state.light_emission.clamp(0.0, 1.0).to_bits(),
            influence: state.light_influence.clamp(0.0, 1.0).to_bits(),
            brightness: state.brightness.max(0.0).to_bits(),
        }
    }

    fn material(&self, texture: Option<Handle<Image>>) -> TrailMaterial {
        ExtendedMaterial {
            base: StandardMaterial {
                base_color: Color::WHITE,
                base_color_texture: texture,
                alpha_mode: AlphaMode::Premultiplied,
                double_sided: true,
                cull_mode: None,
                perceptual_roughness: 0.9,
                reflectance: 0.1,
                ..default()
            },
            extension: TrailShading {
                settings: Vec4::new(f32::from_bits(self.emission), f32::from_bits(self.influence), f32::from_bits(self.brightness), 0.0),
            },
        }
    }
}

#[derive(Component)]
pub struct TrailVisual;

struct Visual {
    entity: Entity,
    mesh: Handle<Mesh>,
    look: TrailLook,
    shown: bool,
}

#[derive(Resource, Default)]
pub struct TrailRenderer {
    visuals: HashMap<usize, Visual>,
    looks: HashMap<TrailLook, (Handle<TrailMaterial>, usize)>,
    stepped: HashSet<usize>,
}

struct Job {
    instance: Instance,
    key: usize,
    continuing: bool,
    emitter: Option<(Vec3, Vec3)>,
    state: TrailState,
    ribbon: Ribbon,
    center: Vec3,
}

impl Job {
    fn run(&mut self, now: f64, camera: Option<Vec3>) {
        let mut nodes: Vec<TrailNode> = Vec::new();
        self.instance.with_extra(|path: &mut TrailPath| {
            if !self.continuing {
                path.detach();
            }
            path.step(now, self.emitter, &self.state);
            path.nodes(now, &self.state, &mut nodes);
        });
        self.ribbon.build(&nodes, &self.state, camera);
        if self.ribbon.is_empty() {
            return;
        }
        self.center = (self.ribbon.min + self.ribbon.max) * 0.5;
        for position in self.ribbon.positions.iter_mut() {
            *position = (Vec3::from(*position) - self.center).to_array();
        }
        self.ribbon.min -= self.center;
        self.ribbon.max -= self.center;
    }
}

impl TrailRenderer {
    pub fn shown(&self) -> usize {
        self.visuals.values().filter(|visual| visual.shown).count()
    }

    pub fn materials(&self) -> usize {
        self.looks.len()
    }
}

fn acquire(looks: &mut HashMap<TrailLook, (Handle<TrailMaterial>, usize)>, look: TrailLook, texture: Option<Handle<Image>>, materials: &mut Assets<TrailMaterial>) -> Handle<TrailMaterial> {
    let entry = looks.entry(look).or_insert_with(|| (materials.add(look.material(texture)), 0));
    entry.1 += 1;
    entry.0.clone()
}

fn release(looks: &mut HashMap<TrailLook, (Handle<TrailMaterial>, usize)>, look: &TrailLook, materials: &mut Assets<TrailMaterial>) {
    let Some(entry) = looks.get_mut(look) else {
        return;
    };
    entry.1 = entry.1.saturating_sub(1);
    if entry.1 == 0
        && let Some((handle, _)) = looks.remove(look)
    {
        materials.remove(&handle);
    }
}

fn ribbon_mesh(ribbon: &mut Ribbon) -> Mesh {
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, std::mem::take(&mut ribbon.positions))
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, std::mem::take(&mut ribbon.normals))
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, std::mem::take(&mut ribbon.uvs))
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, std::mem::take(&mut ribbon.colors))
        .with_inserted_indices(Indices::U32(std::mem::take(&mut ribbon.indices)))
}

fn collect(game: &Instance) -> std::sync::Arc<Vec<Instance>> {
    match game.find_first_child_of_class("Workspace") {
        Some(workspace) => workspace.cached_class_matching("trails", &["Trail"], |instance| instance.class_name() == "Trail"),
        None => std::sync::Arc::new(Vec::new()),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_trails(
    mut commands: Commands,
    game: Res<ActiveGame>,
    environment: Res<super::environment::Environment>,
    project: Option<Res<ActiveProject>>,
    time: Res<Time>,
    mut renderer: ResMut<TrailRenderer>,
    mut textures: ResMut<TextureCache>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<TrailMaterial>>,
    cameras: Query<&Transform, (With<super::GameCamera>, Without<TrailVisual>)>,
    mut visuals: Query<(&mut Transform, &mut Visibility, &mut Aabb, &mut MeshMaterial3d<TrailMaterial>), With<TrailVisual>>,
) {
    if TRAIL.meta.live() == 0 && renderer.visuals.is_empty() && renderer.stepped.is_empty() {
        return;
    }
    let trails = game.0.as_ref().filter(|_| environment.manager.trails_enabled).map(collect).unwrap_or_default();
    let TrailRenderer { visuals: known, looks, stepped } = &mut *renderer;
    if trails.is_empty() && known.is_empty() && stepped.is_empty() {
        return;
    }
    let now = time.elapsed_secs_f64();
    let camera = cameras.iter().next().map(|transform| transform.translation);
    let mut seen = HashSet::with_capacity(trails.len());
    let mut jobs: Vec<Job> = Vec::with_capacity(trails.len());
    for instance in trails.iter() {
        let enabled = instance.with_state(|state: &TrailState| state.enabled).unwrap_or(false);
        if !enabled && instance.existing_extra(|path: &mut TrailPath| path.is_empty()).unwrap_or(true) {
            continue;
        }
        let Some(state) = instance.with_state(|state: &TrailState| state.clone()) else {
            continue;
        };
        let key = instance.ptr_id();
        seen.insert(key);
        let emitter = world_points(instance).map(|(a, b)| (a.to_vec3(), b.to_vec3()));
        jobs.push(Job { instance: instance.clone(), key, continuing: stepped.contains(&key), emitter, state, ribbon: Ribbon::default(), center: Vec3::ZERO });
    }
    if jobs.len() >= PARALLEL_MIN {
        jobs.par_iter_mut().with_min_len(PARALLEL_CHUNK).for_each(|job| job.run(now, camera));
    } else {
        jobs.iter_mut().for_each(|job| job.run(now, camera));
    }
    let root = project.as_ref().map(|project| project.vfs.root().to_path_buf());
    for mut job in jobs {
        if job.ribbon.is_empty() {
            if let Some(visual) = known.get_mut(&job.key)
                && visual.shown
                && let Ok((_, mut visibility, _, _)) = visuals.get_mut(visual.entity)
            {
                *visibility = Visibility::Hidden;
                visual.shown = false;
            }
            continue;
        }
        let texture = root
            .as_deref()
            .filter(|_| !job.state.texture.is_empty())
            .and_then(|root| map_path(root, &job.state.texture))
            .and_then(|path| textures.get(TextureKey::Image { path, srgb: true }));
        let look = TrailLook::new(&job.state, texture.as_ref());
        let aabb = Aabb::from_min_max(job.ribbon.min, job.ribbon.max);
        let center = job.center;
        match known.get_mut(&job.key) {
            Some(visual) => {
                let _ = meshes.insert(visual.mesh.id(), ribbon_mesh(&mut job.ribbon));
                let Ok((mut transform, mut visibility, mut bounds, mut material)) = visuals.get_mut(visual.entity) else {
                    continue;
                };
                transform.translation = center;
                *bounds = aabb;
                if !visual.shown {
                    *visibility = Visibility::Inherited;
                    visual.shown = true;
                }
                if visual.look != look {
                    release(looks, &visual.look, &mut materials);
                    material.0 = acquire(looks, look, texture, &mut materials);
                    visual.look = look;
                }
            }
            None => {
                let mesh = meshes.add(ribbon_mesh(&mut job.ribbon));
                let material = acquire(looks, look, texture, &mut materials);
                let entity = commands
                    .spawn((TrailVisual, Mesh3d(mesh.clone()), MeshMaterial3d(material), Transform::from_translation(center), Visibility::Inherited, NotShadowCaster, aabb, NoAutoAabb))
                    .id();
                known.insert(job.key, Visual { entity, mesh, look, shown: true });
            }
        }
    }
    known.retain(|key, visual| {
        let keep = seen.contains(key);
        if !keep {
            commands.entity(visual.entity).despawn();
            meshes.remove(&visual.mesh);
            release(looks, &visual.look, &mut materials);
        }
        keep
    });
    *stepped = seen;
}

pub struct TrailPlugin;

impl Plugin for TrailPlugin {
    fn build(&self, app: &mut App) {
        app.world_mut()
            .resource_mut::<Assets<Shader>>()
            .insert(SHADER.id(), Shader::from_wesl(include_str!("trail.wesl"), "shade/trail.wesl"))
            .expect("trail shader handle is free");
        app.init_resource::<TrailRenderer>().add_plugins(MaterialPlugin::<TrailMaterial>::default());
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::time::TimeUpdateStrategy;

    use super::*;
    use crate::datatypes::{CFrame, Vector3};
    use crate::instance::{ClassHandle, DataModel, Part, Trail};

    fn app(game: &DataModel) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<Image>()
            .init_asset::<TrailMaterial>()
            .init_resource::<TextureCache>()
            .init_resource::<TrailRenderer>()
            .init_resource::<crate::render::environment::Environment>()
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(16)))
            .insert_resource(ActiveGame(Some(game.instance().clone())))
            .add_systems(Update, render_trails);
        app
    }

    fn spinner(game: &DataModel, emission: f32) -> (Part, Trail) {
        let part = Part::new();
        part.set_parent(Some(game.workspace().unwrap().instance())).unwrap();
        let trail = Trail::new();
        trail.update(|state| {
            state.point0 = Vector3::new(0.0, 0.0, 2.0);
            state.point1 = Vector3::new(0.0, 0.0, 3.0);
            state.lifetime = 0.5;
            state.light_emission = emission;
        });
        trail.set_parent(Some(part.instance())).unwrap();
        (part, trail)
    }

    fn spin(app: &mut App, parts: &[&Part], frames: usize) {
        for _ in 0..frames {
            for part in parts {
                part.update(|state| state.cframe = state.cframe * CFrame::from_euler_angles_xyz(0.0, 0.2, 0.0));
            }
            app.update();
        }
    }

    fn visuals(app: &mut App) -> Vec<(Entity, Visibility, AssetId<Mesh>)> {
        let mut query = app.world_mut().query_filtered::<(Entity, &Visibility, &Mesh3d), With<TrailVisual>>();
        query.iter(app.world()).map(|(entity, visibility, mesh)| (entity, *visibility, mesh.0.id())).collect()
    }

    #[test]
    fn trails_reuse_meshes_share_materials_and_clean_up() {
        let game = DataModel::new(None);
        let mut app = app(&game);
        app.update();
        assert!(visuals(&mut app).is_empty());

        let (first, first_trail) = spinner(&game, 0.0);
        let (still, _) = spinner(&game, 0.0);
        let (glowing, _) = spinner(&game, 1.0);
        spin(&mut app, &[&first, &glowing], 3);
        let shown = visuals(&mut app);
        assert_eq!(shown.len(), 2, "the still part draws nothing");
        let meshes: HashSet<AssetId<Mesh>> = shown.iter().map(|(_, _, mesh)| *mesh).collect();
        assert_eq!(app.world().resource::<Assets<Mesh>>().len(), 2);
        spin(&mut app, &[&first, &glowing], 10);
        let again: HashSet<AssetId<Mesh>> = visuals(&mut app).iter().map(|(_, _, mesh)| *mesh).collect();
        assert_eq!(meshes, again, "meshes are updated in place");
        assert_eq!(app.world().resource::<Assets<Mesh>>().len(), 2);
        assert_eq!(app.world().resource::<TrailRenderer>().materials(), 2);

        still.update(|state| state.cframe = CFrame::from_position(4.0, 0.0, 0.0));
        spin(&mut app, &[&first, &glowing, &still], 3);
        assert_eq!(visuals(&mut app).len(), 3);
        assert_eq!(app.world().resource::<TrailRenderer>().materials(), 2, "equal looks share one material");

        first_trail.update(|state| state.enabled = false);
        spin(&mut app, &[&first, &glowing, &still], 60);
        assert_eq!(app.world().resource::<TrailRenderer>().shown(), 2, "a disabled trail fades out and hides");

        first_trail.instance().destroy().unwrap();
        glowing.instance().destroy().unwrap();
        still.instance().destroy().unwrap();
        app.update();
        app.update();
        assert!(visuals(&mut app).is_empty());
        assert_eq!(app.world().resource::<Assets<Mesh>>().len(), 0);
        assert_eq!(app.world().resource::<Assets<TrailMaterial>>().len(), 0);
        assert_eq!(app.world().resource::<TrailRenderer>().materials(), 0);
    }

    #[test]
    fn trails_switch_frees_everything_and_comes_back() {
        let game = DataModel::new(None);
        let mut app = app(&game);
        let (part, _) = spinner(&game, 0.0);
        spin(&mut app, &[&part], 3);
        assert_eq!(visuals(&mut app).len(), 1);
        app.world_mut().resource_mut::<crate::render::environment::Environment>().manager.trails_enabled = false;
        spin(&mut app, &[&part], 2);
        assert!(visuals(&mut app).is_empty(), "no trail entity while switched off");
        assert_eq!(app.world().resource::<Assets<Mesh>>().len(), 0);
        assert_eq!(app.world().resource::<Assets<TrailMaterial>>().len(), 0);
        app.world_mut().resource_mut::<crate::render::environment::Environment>().manager.trails_enabled = true;
        spin(&mut app, &[&part], 3);
        assert_eq!(visuals(&mut app).len(), 1, "trails come back when switched on");
    }
}
