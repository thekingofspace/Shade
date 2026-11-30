use super::class::{ClassMeta, ServiceScope, no_state};
use super::classes::SERVICE_INSTANCE;
use super::gui::{LAYER_COLLECTOR, LayerState};
use super::props::{bool_property, text_property, vector2_property};
use super::{ClassDescriptor, Instance};

pub static SELECTION_SERVICE: ClassDescriptor = ClassDescriptor {
    name: "SelectionService",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("☑").scope(ServiceScope::Studio).hidden(),
    properties: &[],
    new_state: no_state,
};

pub static PLUGIN_GUI: ClassDescriptor = ClassDescriptor {
    name: "PluginGUI",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("🧩").scope(ServiceScope::Studio).hidden(),
    properties: &[],
    new_state: no_state,
};

pub static PLUGIN_WIDGET: ClassDescriptor = ClassDescriptor {
    name: "PluginWidget",
    superclass: Some(&LAYER_COLLECTOR),
    is_abstract: false,
    meta: ClassMeta::new("🗔").parents(&["PluginGUI"]),
    properties: &[
        text_property!(LayerState, "Title", "Window", title),
        vector2_property!(LayerState, "FloatingSize", "Window", floating_size),
        vector2_property!(LayerState, "MinimumSize", "Window", minimum_size),
        bool_property!(LayerState, "Resizable", "Window", resizable),
    ],
    new_state: || Box::new(LayerState { enabled: false, ..LayerState::default() }),
};

pub static PLUGIN_CLASSES: [&ClassDescriptor; 3] = [&SELECTION_SERVICE, &PLUGIN_GUI, &PLUGIN_WIDGET];

pub fn attach_studio_services(game: &Instance) -> (Instance, Instance) {
    let ensure = |class: &'static ClassDescriptor| {
        super::game::get_service(game, class.name).unwrap_or_else(|| {
            let service = Instance::new_of(class);
            service.set_archivable_raw(false);
            service.attach_unchecked(game);
            service
        })
    };
    (ensure(&PLUGIN_GUI), ensure(&SELECTION_SERVICE))
}
