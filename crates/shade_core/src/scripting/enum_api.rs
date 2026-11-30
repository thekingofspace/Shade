use mlua::{AnyUserData, Error, Lua, MetaMethod, UserData, UserDataFields, UserDataMethods, Value};

use crate::enums::{EnumDescriptor, EnumItem, registry};

pub struct LuaEnum(pub &'static EnumDescriptor);

pub struct LuaEnums;

impl UserData for EnumItem {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "EnumItem");
        fields.add_field_method_get("Name", |_, this| Ok(this.name()));
        fields.add_field_method_get("Value", |_, this| Ok(this.value()));
        fields.add_field_method_get("EnumType", |_, this| Ok(LuaEnum(this.enum_type())));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("IsA", |_, this, enum_name: String| Ok(this.enum_type().name == enum_name));
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(this.full_name()));
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: AnyUserData| {
            Ok(other.borrow::<EnumItem>().is_ok_and(|other| *other == *this))
        });
    }
}

impl UserData for LuaEnum {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "Enum");
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("GetEnumItems", |_, this, ()| Ok(this.0.all_items().collect::<Vec<_>>()));
        methods.add_meta_method(MetaMethod::Index, |_, this, name: String| {
            this.0
                .item_by_name(&name)
                .ok_or_else(|| Error::runtime(format!("{name} is not a valid member of \"Enum.{}\"", this.0.name)))
        });
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(this.0.name));
    }
}

impl UserData for LuaEnums {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "Enums");
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("GetEnums", |_, _, ()| {
            Ok(registry().all().iter().map(|descriptor| LuaEnum(descriptor)).collect::<Vec<_>>())
        });
        methods.add_meta_method(MetaMethod::Index, |_, _, name: String| {
            registry()
                .get(&name)
                .map(LuaEnum)
                .ok_or_else(|| Error::runtime(format!("{name} is not a valid member of \"Enum\"")))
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
end
"#);
