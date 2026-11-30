use super::class::ClassMeta;
use super::classes::BASE_INSTANCE;
use super::props::{bool_property, number_property, state_handle, tracked_fields};
use super::{ClassDescriptor, Instance, Variant};

#[derive(Clone, Debug, PartialEq)]
pub struct PhysicsObjectState {
    pub enabled: bool,
    pub mass: f32,
    pub weight: f32,
    pub bounciness: f32,
    pub friction: f32,
    pub drag: f32,
    pub wind_influence: f32,
    pub buoyancy: f32,
    pub in_water: bool,
}

impl Default for PhysicsObjectState {
    fn default() -> Self {
        Self { enabled: true, mass: 0.0, weight: 1.0, bounciness: 0.3, friction: 0.5, drag: 0.05, wind_influence: 1.0, buoyancy: 1.5, in_water: false }
    }
}

tracked_fields!(PhysicsObjectState {
    enabled => "Enabled",
    mass => "Mass",
    weight => "Weight",
    bounciness => "Bounciness",
    friction => "Friction",
    drag => "Drag",
    wind_influence => "WindInfluence",
    buoyancy => "Buoyancy",
    in_water => "InWater",
});

pub static PHYSICS_OBJECT: ClassDescriptor = ClassDescriptor {
    name: "PhysicsObject",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("🪶").creatable("Physics").parents(&["BasePart"]),
    properties: &[
        bool_property!(PhysicsObjectState, "Enabled", "Physics", enabled),
        number_property!(PhysicsObjectState, "Mass", "Physics", mass, 0.0, 1000000.0),
        number_property!(PhysicsObjectState, "Weight", "Physics", weight, 0.0, 100.0),
        number_property!(PhysicsObjectState, "Bounciness", "Physics", bounciness, 0.0, 1.0),
        number_property!(PhysicsObjectState, "Friction", "Physics", friction, 0.0, 2.0),
        number_property!(PhysicsObjectState, "Drag", "Physics", drag, 0.0, 100.0),
        number_property!(PhysicsObjectState, "WindInfluence", "Physics", wind_influence, 0.0, 100.0),
        number_property!(PhysicsObjectState, "Buoyancy", "Physics", buoyancy, 0.0, 100.0),
        super::props::readonly_property!(PhysicsObjectState, "InWater", "Physics", Bool, |state| Variant::Bool(state.in_water)),
    ],
    new_state: || Box::new(PhysicsObjectState::default()),
};

state_handle!(PhysicsObject: Instance => PHYSICS_OBJECT, PhysicsObjectState, creatable);

pub static PHYSICS_OBJECT_CLASSES: [&ClassDescriptor; 1] = [&PHYSICS_OBJECT];

pub fn physics_object_of(part: &Instance) -> Option<PhysicsObjectState> {
    part.children().iter().find_map(|child| child.with_state(|state: &PhysicsObjectState| state.clone())).filter(|state| state.enabled)
}

pub fn physics_object_instance(part: &Instance) -> Option<Instance> {
    part.children().into_iter().find(|child| child.with_state(|state: &PhysicsObjectState| state.enabled).unwrap_or(false))
}
