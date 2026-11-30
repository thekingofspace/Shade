#![allow(unused_macros, unused_imports)]

#[macro_export]
macro_rules! number_property {
    ($state:ty, $name:literal, $category:literal, $field:ident, $min:expr, $max:expr) => {
        $crate::instance::PropertyDescriptor {
            name: $name,
            kind: $crate::instance::PropertyKind::Number,
            category: $category,
            read_only: false,
            serialized: true,
            get: |instance| $crate::instance::Variant::Number($crate::instance::classes::read(instance, |state: &$state| state.$field) as f64),
            set: Some(|instance, value| {
                let number = (value.number_value()? as f32).clamp($min, $max);
                $crate::instance::classes::write(instance, |state: &mut $state| state.$field = number)
            }),
        }
    };
}

#[macro_export]
macro_rules! bool_property {
    ($state:ty, $name:literal, $category:literal, $field:ident) => {
        $crate::instance::PropertyDescriptor {
            name: $name,
            kind: $crate::instance::PropertyKind::Bool,
            category: $category,
            read_only: false,
            serialized: true,
            get: |instance| $crate::instance::Variant::Bool($crate::instance::classes::read(instance, |state: &$state| state.$field)),
            set: Some(|instance, value| {
                let flag = value.bool_value()?;
                $crate::instance::classes::write(instance, |state: &mut $state| state.$field = flag)
            }),
        }
    };
}

#[macro_export]
macro_rules! color_property {
    ($state:ty, $name:literal, $category:literal, $field:ident) => {
        $crate::instance::PropertyDescriptor {
            name: $name,
            kind: $crate::instance::PropertyKind::Color3,
            category: $category,
            read_only: false,
            serialized: true,
            get: |instance| $crate::instance::Variant::Color3($crate::instance::classes::read(instance, |state: &$state| state.$field)),
            set: Some(|instance, value| {
                let color = value.color3_value()?;
                $crate::instance::classes::write(instance, |state: &mut $state| state.$field = color)
            }),
        }
    };
}

#[macro_export]
macro_rules! vector3_property {
    ($state:ty, $name:literal, $category:literal, $field:ident) => {
        $crate::instance::PropertyDescriptor {
            name: $name,
            kind: $crate::instance::PropertyKind::Vector3,
            category: $category,
            read_only: false,
            serialized: true,
            get: |instance| $crate::instance::Variant::Vector3($crate::instance::classes::read(instance, |state: &$state| state.$field)),
            set: Some(|instance, value| {
                let vector = value.vector3_value()?;
                $crate::instance::classes::write(instance, |state: &mut $state| state.$field = vector)
            }),
        }
    };
}

#[macro_export]
macro_rules! cframe_property {
    ($state:ty, $name:literal, $category:literal, $field:ident) => {
        $crate::instance::PropertyDescriptor {
            name: $name,
            kind: $crate::instance::PropertyKind::CFrame,
            category: $category,
            read_only: false,
            serialized: true,
            get: |instance| $crate::instance::Variant::CFrame($crate::instance::classes::read(instance, |state: &$state| state.$field)),
            set: Some(|instance, value| {
                let cframe = value.cframe_value()?;
                $crate::instance::classes::write(instance, |state: &mut $state| state.$field = cframe)
            }),
        }
    };
}

#[macro_export]
macro_rules! path_property {
    ($state:ty, $name:literal, $category:literal, $field:ident) => {
        $crate::instance::PropertyDescriptor {
            name: $name,
            kind: $crate::instance::PropertyKind::String,
            category: $category,
            read_only: false,
            serialized: true,
            get: |instance| $crate::instance::Variant::String($crate::instance::classes::read(instance, |state: &$state| state.$field.clone())),
            set: Some(|instance, value| {
                let path = value.string_value()?.trim().replace('\\', "/");
                $crate::instance::classes::write(instance, |state: &mut $state| state.$field = path)
            }),
        }
    };
}

#[macro_export]
macro_rules! asset_property {
    ($state:ty, $name:literal, $category:literal, $field:ident, $filter:ident) => {
        $crate::instance::PropertyDescriptor {
            name: $name,
            kind: $crate::instance::PropertyKind::Asset($crate::instance::AssetFilter::$filter),
            category: $category,
            read_only: false,
            serialized: true,
            get: |instance| $crate::instance::Variant::String($crate::instance::classes::read(instance, |state: &$state| state.$field.clone())),
            set: Some(|instance, value| {
                let path = match value {
                    $crate::instance::Variant::Nil => String::new(),
                    other => other.string_value()?.trim().replace('\\', "/"),
                };
                $crate::instance::classes::write(instance, |state: &mut $state| state.$field = path)
            }),
        }
    };
}

#[macro_export]
macro_rules! text_property {
    ($state:ty, $name:literal, $category:literal, $field:ident) => {
        $crate::instance::PropertyDescriptor {
            name: $name,
            kind: $crate::instance::PropertyKind::String,
            category: $category,
            read_only: false,
            serialized: true,
            get: |instance| $crate::instance::Variant::String($crate::instance::classes::read(instance, |state: &$state| state.$field.clone())),
            set: Some(|instance, value| {
                let text = value.string_value()?;
                $crate::instance::classes::write(instance, |state: &mut $state| state.$field = text)
            }),
        }
    };
}

#[macro_export]
macro_rules! enum_property {
    ($state:ty, $name:literal, $category:literal, $field:ident, $enum:ty, $descriptor:path) => {
        $crate::instance::PropertyDescriptor {
            name: $name,
            kind: $crate::instance::PropertyKind::Enum(&$descriptor),
            category: $category,
            read_only: false,
            serialized: true,
            get: |instance| {
                $crate::instance::Variant::Enum($crate::enums::ShadeEnum::to_item(
                    $crate::instance::classes::read(instance, |state: &$state| state.$field),
                ))
            },
            set: Some(|instance, value| {
                let item = value.enum_value()?;
                let parsed = <$enum as $crate::enums::ShadeEnum>::from_item(item).ok_or_else(|| {
                    $crate::instance::InstanceError::InvalidValue(format!("{item} is not a {}", stringify!($enum)))
                })?;
                $crate::instance::classes::write(instance, |state: &mut $state| state.$field = parsed)
            }),
        }
    };
}

#[macro_export]
macro_rules! tracked_fields {
    ($state:ty { $($field:ident => $name:literal),* $(,)? }) => {
        impl $crate::instance::TrackedState for $state {
            fn changed_properties(before: &Self, after: &Self) -> Vec<&'static str> {
                let mut changed = Vec::new();
                $(
                    if before.$field != after.$field {
                        changed.push($name);
                    }
                )*
                changed
            }
        }
    };
}

#[macro_export]
macro_rules! state_handle {
    ($handle:ident : $parent:ty => $descriptor:path, $state:ty) => {
        #[derive(Clone, Debug, PartialEq, Eq, Hash)]
        pub struct $handle($parent);

        impl $crate::instance::ClassHandle for $handle {
            fn descriptor() -> &'static $crate::instance::ClassDescriptor {
                &$descriptor
            }

            fn wrap_unchecked(instance: $crate::instance::Instance) -> Self {
                Self(<$parent as $crate::instance::ClassHandle>::wrap_unchecked(instance))
            }

            fn instance(&self) -> &$crate::instance::Instance {
                $crate::instance::ClassHandle::instance(&self.0)
            }
        }

        impl std::ops::Deref for $handle {
            type Target = $parent;

            fn deref(&self) -> &$parent {
                &self.0
            }
        }

        impl $handle {
            pub fn read<R>(&self, reader: impl FnOnce(&$state) -> R) -> R {
                self.with_state(reader).expect(concat!(stringify!($handle), " carries ", stringify!($state)))
            }

            pub fn update<R>(&self, update: impl FnOnce(&mut $state) -> R) -> R {
                self.update_state(update).expect(concat!(stringify!($handle), " carries ", stringify!($state)))
            }
        }
    };
    ($handle:ident : $parent:ty => $descriptor:path, $state:ty, creatable) => {
        $crate::state_handle!($handle: $parent => $descriptor, $state);

        impl $handle {
            pub fn new() -> Self {
                <Self as $crate::instance::ClassHandle>::wrap_unchecked($crate::instance::Instance::new_of(&$descriptor))
            }
        }

        impl Default for $handle {
            fn default() -> Self {
                Self::new()
            }
        }
    };
}

#[macro_export]
macro_rules! typed_property {
    ($state:ty, $name:literal, $category:literal, $field:ident, $kind:ident, $variant:ident, $accessor:ident) => {
        $crate::instance::PropertyDescriptor {
            name: $name,
            kind: $crate::instance::PropertyKind::$kind,
            category: $category,
            read_only: false,
            serialized: true,
            get: |instance| $crate::instance::Variant::$variant($crate::instance::classes::read(instance, |state: &$state| state.$field.clone())),
            set: Some(|instance, value| {
                let parsed = value.$accessor()?;
                $crate::instance::classes::write(instance, |state: &mut $state| state.$field = parsed)
            }),
        }
    };
}

#[macro_export]
macro_rules! vector2_property {
    ($state:ty, $name:literal, $category:literal, $field:ident) => {
        $crate::typed_property!($state, $name, $category, $field, Vector2, Vector2, vector2_value)
    };
}

#[macro_export]
macro_rules! udim_property {
    ($state:ty, $name:literal, $category:literal, $field:ident) => {
        $crate::typed_property!($state, $name, $category, $field, UDim, UDim, udim_value)
    };
}

#[macro_export]
macro_rules! udim2_property {
    ($state:ty, $name:literal, $category:literal, $field:ident) => {
        $crate::typed_property!($state, $name, $category, $field, UDim2, UDim2, udim2_value)
    };
}

#[macro_export]
macro_rules! rect_property {
    ($state:ty, $name:literal, $category:literal, $field:ident) => {
        $crate::typed_property!($state, $name, $category, $field, Rect, Rect, rect_value)
    };
}

#[macro_export]
macro_rules! color_sequence_property {
    ($state:ty, $name:literal, $category:literal, $field:ident) => {
        $crate::typed_property!($state, $name, $category, $field, ColorSequence, ColorSequence, color_sequence_value)
    };
}

#[macro_export]
macro_rules! number_sequence_property {
    ($state:ty, $name:literal, $category:literal, $field:ident) => {
        $crate::typed_property!($state, $name, $category, $field, NumberSequence, NumberSequence, number_sequence_value)
    };
}

#[macro_export]
macro_rules! int_property {
    ($state:ty, $name:literal, $category:literal, $field:ident, $min:expr, $max:expr) => {
        $crate::instance::PropertyDescriptor {
            name: $name,
            kind: $crate::instance::PropertyKind::Number,
            category: $category,
            read_only: false,
            serialized: true,
            get: |instance| $crate::instance::Variant::Number($crate::instance::classes::read(instance, |state: &$state| state.$field) as f64),
            set: Some(|instance, value| {
                let number = value.number_value()?;
                let number = if number.is_finite() { number.round().clamp($min as f64, $max as f64) as i32 } else { 0 };
                $crate::instance::classes::write(instance, |state: &mut $state| state.$field = number)
            }),
        }
    };
}

#[macro_export]
macro_rules! instance_ref_property {
    ($state:ty, $name:literal, $category:literal, $field:ident, $class:literal) => {
        $crate::instance::PropertyDescriptor {
            name: $name,
            kind: $crate::instance::PropertyKind::Instance($class),
            category: $category,
            read_only: false,
            serialized: true,
            get: |instance| {
                $crate::instance::Variant::Instance(
                    $crate::instance::classes::read(instance, |state: &$state| state.$field.upgrade()).filter(|target| !target.is_destroyed()),
                )
            },
            set: Some(|instance, value| {
                let target = value.instance_value()?;
                $crate::instance::classes::write(instance, |state: &mut $state| state.$field = target.as_ref().into())
            }),
        }
    };
}

#[macro_export]
macro_rules! readonly_property {
    ($state:ty, $name:literal, $category:literal, $kind:ident, |$bound:ident| $body:expr) => {
        $crate::instance::PropertyDescriptor {
            name: $name,
            kind: $crate::instance::PropertyKind::$kind,
            category: $category,
            read_only: true,
            serialized: false,
            get: |instance| $crate::instance::classes::read(instance, |$bound: &$state| $body),
            set: None,
        }
    };
}

pub(crate) use {
    asset_property, bool_property, cframe_property, color_property, color_sequence_property, enum_property, instance_ref_property, int_property,
    number_property, number_sequence_property, path_property, readonly_property, rect_property, state_handle, text_property, tracked_fields,
    typed_property, udim_property, udim2_property, vector2_property, vector3_property,
};
