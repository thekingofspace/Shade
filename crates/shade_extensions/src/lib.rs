use bevy::app::{PluginGroup, PluginGroupBuilder};
use bevy::prelude::App;

pub use shade_tween;

pub fn plugins(plugins: impl PluginGroup) -> PluginGroupBuilder {
    shade_core::extension::configure_plugins(plugins.build())
}

pub fn install(app: &mut App) {
    shade_core::extension::install_linked(app);
}

pub fn install_headless() {
    shade_core::extension::register_linked_headless();
}

#[cfg(test)]
mod tests {
    #[test]
    fn bundled_extensions_register_through_inventory() {
        super::install_headless();
        assert!(shade_core::instance::class_registry().get("TweenService").is_some());
    }
}
