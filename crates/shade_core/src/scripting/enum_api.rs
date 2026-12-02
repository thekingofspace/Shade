use mlua::{AnyUserData, Error, FromLua, IntoLua, LightUserData, Lua, MetaMethod, Table, UserData, UserDataFields, UserDataMethods, Value};

use crate::enums::{EnumDescriptor, EnumItem, registry};

const ITEM_CACHE: &str = "shade.enum_items";
const ENUM_CACHE: &str = "shade.enum_types";

pub struct LuaEnum(pub &'static EnumDescriptor);

#[derive(Clone, Copy)]
pub struct LuaEnumItem(pub EnumItem);

pub struct LuaEnums;

fn cache(lua: &Lua, key: &str) -> mlua::Result<Table> {
    if let Ok(table) = lua.named_registry_value::<Table>(key) {
        return Ok(table);
    }
    let table = lua.create_table()?;
    lua.set_named_registry_value(key, &table)?;
    Ok(table)
}

pub fn enum_value(lua: &Lua, descriptor: &'static EnumDescriptor) -> mlua::Result<Value> {
    let types = cache(lua, ENUM_CACHE)?;
    let key = LightUserData(std::ptr::from_ref(descriptor).cast_mut().cast());
    if let Value::UserData(existing) = types.raw_get::<Value>(key)? {
        return Ok(Value::UserData(existing));
    }
    let value = Value::UserData(lua.create_userdata(LuaEnum(descriptor))?);
    types.raw_set(key, &value)?;
    Ok(value)
}

impl IntoLua for EnumItem {
    fn into_lua(self, lua: &Lua) -> mlua::Result<Value> {
        let items = cache(lua, ITEM_CACHE)?;
        let key = LightUserData(std::ptr::from_ref(self.descriptor()).cast_mut().cast());
        if let Value::UserData(existing) = items.raw_get::<Value>(key)? {
            return Ok(Value::UserData(existing));
        }
        let value = Value::UserData(lua.create_userdata(LuaEnumItem(self))?);
        items.raw_set(key, &value)?;
        Ok(value)
    }
}

impl FromLua for EnumItem {
    fn from_lua(value: Value, _: &Lua) -> mlua::Result<Self> {
        match &value {
            Value::UserData(data) => data.borrow::<LuaEnumItem>().map(|item| item.0),
            other => Err(Error::runtime(format!("expected an EnumItem, got {}", other.type_name()))),
        }
    }
}

impl UserData for LuaEnumItem {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "EnumItem");
        fields.add_field_method_get("Name", |_, this| Ok(this.0.name()));
        fields.add_field_method_get("Value", |_, this| Ok(this.0.value()));
        fields.add_field_method_get("EnumType", |lua, this| enum_value(lua, this.0.enum_type()));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("IsA", |_, this, enum_name: String| Ok(this.0.enum_type().name == enum_name));
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(this.0.full_name()));
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: AnyUserData| {
            Ok(other.borrow::<LuaEnumItem>().is_ok_and(|other| other.0 == this.0))
        });
    }
}

impl UserData for LuaEnum {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "Enum");
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("GetEnumItems", |_, this, ()| Ok(this.0.all_items().collect::<Vec<_>>()));
        methods.add_method("FromName", |_, this, name: String| Ok(this.0.item_by_name(&name)));
        methods.add_method("FromValue", |_, this, value: f64| {
            Ok((value >= 0.0 && value.fract() == 0.0 && value <= u32::MAX as f64).then(|| this.0.item_by_value(value as u32)).flatten())
        });
        methods.add_meta_method(MetaMethod::Index, |_, this, name: String| {
            this.0
                .item_by_name(&name)
                .ok_or_else(|| Error::runtime(format!("{name} is not a valid member of \"Enum.{}\"", this.0.name)))
        });
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(this.0.name));
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: AnyUserData| {
            Ok(other.borrow::<LuaEnum>().is_ok_and(|other| std::ptr::eq(other.0, this.0)))
        });
    }
}

impl UserData for LuaEnums {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "Enums");
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("GetEnums", |lua, _, ()| registry().all().iter().map(|descriptor| enum_value(lua, descriptor)).collect::<mlua::Result<Vec<_>>>());
        methods.add_meta_method(MetaMethod::Index, |lua, _, name: String| match registry().get(&name) {
            Some(descriptor) => enum_value(lua, descriptor),
            None => Err(Error::runtime(format!("{name} is not a valid member of \"Enum\""))),
        });
        methods.add_meta_method(MetaMethod::ToString, |_, _, ()| Ok("Enum"));
    }
}

pub fn create_enum_keyword(lua: &Lua) -> mlua::Result<Value> {
    lua.create_userdata(LuaEnums).map(Value::UserData)
}

crate::luau_types!(crate::typedefs::TypeSection::Base, 0, r#"
declare extern type EnumItem with
	Name: string
	Value: number
	EnumType: Enum
	function IsA(self, enumName: string): boolean
end

declare extern type Enum with
	function GetEnumItems(self): { any }
	function FromName(self, name: string): EnumItem?
	function FromValue(self, value: number): EnumItem?
end
"#);
