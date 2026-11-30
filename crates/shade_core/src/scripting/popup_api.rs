use bevy::math::Vec2;
use mlua::{Error, Function, Lua, MetaMethod, Table, UserData, UserDataFields, UserDataMethods};

use super::signal_api::LuaSignal;
use crate::datatypes::Vector2;
use crate::instance::Instance;
use crate::popup::Popup;

pub struct LuaPopup(pub Popup);

impl UserData for LuaPopup {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "Popup");
        fields.add_field_method_get("Id", |_, this| Ok(this.0.name.clone()));
        fields.add_field_method_get("ScreenGui", |_, this| Ok(this.0.gui.clone()));
        fields.add_field_method_get("Lifetime", |_, this| Ok(this.0.lifetime));
        fields.add_field_method_get("Closed", |_, this| Ok(LuaSignal(this.0.closed.clone())));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("Close", |_, this, ()| Ok(crate::popup::close(this.0.id)));
        methods.add_method("IsOpen", |_, this, ()| Ok(crate::popup::is_open(this.0.id)));
        methods.add_method("IsQueued", |_, this, ()| Ok(crate::popup::is_pending(this.0.id) && !crate::popup::is_open(this.0.id)));
    }
}

fn loading_only(lua: &Lua) -> mlua::Result<()> {
    if super::runtime_handle(lua)?.loading {
        Ok(())
    } else {
        Err(Error::runtime("PopupService can only be used by LoadingService scripts; send them a message with MessagingService:PostSerial instead"))
    }
}

pub fn popup_methods(lua: &Lua) -> mlua::Result<Vec<(&'static str, Function)>> {
    Ok(vec![
        (
            "Show",
            lua.create_function(|lua, (_, gui, options): (Instance, Instance, Option<Table>)| {
                loading_only(lua)?;
                if gui.class_name() != "ScreenGui" {
                    return Err(Error::runtime(format!("PopupService:Show expects a ScreenGui, got {}", gui.class_name())));
                }
                let mut name = None;
                let mut position = None;
                let mut size = crate::popup::DEFAULT_SIZE;
                let mut lifetime = crate::popup::MAX_LIFETIME;
                if let Some(options) = options {
                    name = options.get::<Option<String>>("Id")?;
                    if let Some(value) = options.get::<Option<Vector2>>("Position")? {
                        position = Some(value.to_vec2());
                    }
                    if let Some(value) = options.get::<Option<Vector2>>("Size")? {
                        size = value.to_vec2();
                    }
                    if let Some(value) = options.get::<Option<f32>>("Lifetime")? {
                        if !(value > 0.0) {
                            return Err(Error::runtime("Lifetime must be greater than 0"));
                        }
                        lifetime = value;
                    }
                }
                Ok(LuaPopup(crate::popup::show(name, gui, position, size.max(Vec2::ONE), lifetime)))
            })?,
        ),
        (
            "CloseAll",
            lua.create_function(|lua, _: Instance| {
                loading_only(lua)?;
                crate::popup::close_all();
                Ok(())
            })?,
        ),
        ("GetOpenCount", lua.create_function(|lua, _: Instance| loading_only(lua).map(|_| crate::popup::active().len()))?),
        ("GetPopup", lua.create_function(|lua, (_, id): (Instance, String)| loading_only(lua).map(|_| crate::popup::find(&id).map(LuaPopup)))?),
        ("GetPopups", lua.create_function(|lua, _: Instance| loading_only(lua).map(|_| crate::popup::all().into_iter().map(LuaPopup).collect::<Vec<_>>()))?),
        ("ClosePopup", lua.create_function(|lua, (_, id): (Instance, String)| loading_only(lua).map(|_| crate::popup::find(&id).is_some_and(|popup| crate::popup::close(popup.id))))?),
    ])
}

crate::luau_types!(crate::typedefs::TypeSection::Declarations, 60, r#"
declare extern type Popup with
	Id: string
	ScreenGui: ScreenGui
	Lifetime: number
	Closed: GameBindableInput<()>
	function Close(self): boolean
	function IsOpen(self): boolean
	function IsQueued(self): boolean
end
"#);

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("PopupService"), 0, r#"
function Show(self, gui: ScreenGui, options: { Id: string?, Position: Vector2?, Size: Vector2?, Lifetime: number? }?): Popup
function CloseAll(self): ()
function GetOpenCount(self): number
function GetPopup(self, id: string): Popup?
function GetPopups(self): { Popup }
function ClosePopup(self, id: string): boolean
"#);
