use super::class::ClassMeta;
use super::gui::{GUI_CATEGORY, GuiObjectState, IMAGE_LABEL};
use super::parts::{BasePartState, MESH_PART};
use super::{ClassDescriptor, Instance, PropertyDescriptor, PropertyKind, Variant};
use crate::datatypes::Vector2;

pub static EDITABLE_MESH: ClassDescriptor = ClassDescriptor {
    name: "EditableMesh",
    superclass: Some(&MESH_PART),
    is_abstract: false,
    meta: ClassMeta::new("🛠").creatable("Parts"),
    properties: &[],
    new_state: || Box::new(BasePartState::default()),
};

pub fn image_pixels(instance: &Instance) -> std::sync::Arc<parking_lot::RwLock<crate::editable::image::Pixels>> {
    let current = instance.with_state(|state: &GuiObjectState| state.image.clone()).unwrap_or_default();
    let pixels = crate::editable::image::pixels(instance, &current);
    let path = crate::editable::image::path_for(instance.uuid());
    if current != path {
        instance.update_state(|state: &mut GuiObjectState| state.image = path.clone());
    }
    pixels
}

pub static EDITABLE_IMAGE: ClassDescriptor = ClassDescriptor {
    name: "EditableImage",
    superclass: Some(&IMAGE_LABEL),
    is_abstract: false,
    meta: ClassMeta::new("🎨").creatable(GUI_CATEGORY),
    properties: &[PropertyDescriptor {
        name: "Resolution",
        kind: PropertyKind::Vector2,
        category: "Image",
        read_only: false,
        serialized: false,
        get: |instance| {
            let pixels = image_pixels(instance);
            let pixels = pixels.read();
            Variant::Vector2(Vector2::new(pixels.width as f32, pixels.height as f32))
        },
        set: Some(|instance, value| {
            let size = value.vector2_value()?;
            let pixels = image_pixels(instance);
            let mut pixels = pixels.write();
            pixels.resize(size.x.max(1.0) as u32, size.y.max(1.0) as u32);
            pixels.revision += 1;
            Ok(())
        }),
    }],
    new_state: || Box::new(GuiObjectState { background_transparency: 1.0, size: crate::datatypes::UDim2::from_offset(256.0, 256.0), ..GuiObjectState::default() }),
};

pub static EDITABLE_CLASSES: [&ClassDescriptor; 2] = [&EDITABLE_MESH, &EDITABLE_IMAGE];
