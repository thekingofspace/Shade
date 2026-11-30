use mlua::{Function, Lua};

use crate::instance::collision::{CollisionGroups, DEFAULT_GROUP};
use crate::instance::parts::BasePartState;
use crate::instance::{Instance, InstanceError};

fn failure(error: InstanceError) -> mlua::Error {
    mlua::Error::runtime(error.to_string())
}

fn edit(service: &Instance, action: impl FnOnce(&mut CollisionGroups) -> Result<(), InstanceError>) -> mlua::Result<()> {
    let mut groups = read(service);
    action(&mut groups).map_err(failure)?;
    service.update_state(|state: &mut CollisionGroups| *state = groups);
    Ok(())
}

fn read(service: &Instance) -> CollisionGroups {
    service.with_state(|groups: &CollisionGroups| groups.clone()).unwrap_or_default()
}

fn retag_parts(service: &Instance, from: &str, to: &str) {
    let Some(game) = service.parent() else {
        return;
    };
    for instance in game.descendants() {
        if instance.is_a("BasePart") && instance.with_state(|state: &BasePartState| state.collision_group == from).unwrap_or(false) {
            instance.update_state(|state: &mut BasePartState| state.collision_group = to.to_string());
        }
    }
}

pub fn physics_methods(lua: &Lua) -> mlua::Result<Vec<(&'static str, Function)>> {
    Ok(vec![
        ("RegisterCollisionGroup", lua.create_function(|_, (this, name): (Instance, String)| edit(&this, |groups| groups.register(&name)))?),
        (
            "UnregisterCollisionGroup",
            lua.create_function(|_, (this, name): (Instance, String)| {
                edit(&this, |groups| groups.unregister(&name))?;
                retag_parts(&this, &name, DEFAULT_GROUP);
                Ok(())
            })?,
        ),
        (
            "RenameCollisionGroup",
            lua.create_function(|_, (this, from, to): (Instance, String, String)| {
                edit(&this, |groups| groups.rename(&from, &to))?;
                retag_parts(&this, &from, &to);
                Ok(())
            })?,
        ),
        (
            "CollisionGroupSetCollidable",
            lua.create_function(|_, (this, a, b, collidable): (Instance, String, String, bool)| edit(&this, |groups| groups.set_collidable(&a, &b, collidable)))?,
        ),
        (
            "CollisionGroupsAreCollidable",
            lua.create_function(|_, (this, a, b): (Instance, String, String)| {
                let groups = read(&this);
                for name in [&a, &b] {
                    if !groups.contains(name) {
                        return Err(mlua::Error::runtime(format!("no collision group named {name}")));
                    }
                }
                Ok(groups.collidable(&a, &b))
            })?,
        ),
        ("IsCollisionGroupRegistered", lua.create_function(|_, (this, name): (Instance, String)| Ok(read(&this).contains(&name)))?),
        ("GetRegisteredCollisionGroups", lua.create_function(|_, this: Instance| Ok(read(&this).names().to_vec()))?),
    ])
}

crate::luau_types!(
    crate::typedefs::TypeSection::ClassMembers("PhysicsService"),
    0,
    r#"
function RegisterCollisionGroup(self, name: string): ()
function UnregisterCollisionGroup(self, name: string): ()
function RenameCollisionGroup(self, from: string, to: string): ()
function CollisionGroupSetCollidable(self, a: string, b: string, collidable: boolean): ()
function CollisionGroupsAreCollidable(self, a: string, b: string): boolean
function IsCollisionGroupRegistered(self, name: string): boolean
function GetRegisteredCollisionGroups(self): { string }
"#
);
