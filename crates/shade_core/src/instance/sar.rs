use super::class::{ClassMeta, ServiceScope};
use super::classes::{BASE_INSTANCE, FOLDER, SERVICE_INSTANCE, no_state_box};
use super::props::{asset_property, instance_ref_property, state_handle, text_property, tracked_fields};
use super::{ClassDescriptor, Folder, Instance, WeakInstance};

pub const CATEGORY: &str = "Modding";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SarFolderState {
    pub entry_point: WeakInstance,
    pub version: String,
    pub author: String,
    pub description: String,
}

tracked_fields!(SarFolderState {
    entry_point => "EntryPoint",
    version => "Version",
    author => "Author",
    description => "Description",
});

pub static SAR_FOLDER: ClassDescriptor = ClassDescriptor {
    name: "SarFolder",
    superclass: Some(&FOLDER),
    is_abstract: false,
    meta: ClassMeta::new("🧩").creatable(CATEGORY),
    properties: &[
        instance_ref_property!(SarFolderState, "EntryPoint", "Mod", entry_point, "Script"),
        text_property!(SarFolderState, "Version", "Mod", version),
        text_property!(SarFolderState, "Author", "Mod", author),
        text_property!(SarFolderState, "Description", "Mod", description),
    ],
    new_state: || Box::new(SarFolderState::default()),
};

state_handle!(SarFolder: Folder => SAR_FOLDER, SarFolderState, creatable);

impl SarFolder {
    pub fn entry_point(&self) -> Option<Instance> {
        self.read(|state| state.entry_point.upgrade()).filter(|entry| !entry.is_destroyed())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AssetReferenceState {
    pub asset: String,
}

tracked_fields!(AssetReferenceState {
    asset => "Asset",
});

pub static ASSET_REFERENCE: ClassDescriptor = ClassDescriptor {
    name: "AssetReference",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("🔗").creatable(CATEGORY),
    properties: &[asset_property!(AssetReferenceState, "Asset", "Data", asset, Any)],
    new_state: || Box::new(AssetReferenceState::default()),
};

state_handle!(AssetReference: Instance => ASSET_REFERENCE, AssetReferenceState, creatable);

pub static SAR_SERVICE: ClassDescriptor = ClassDescriptor {
    name: "SarService",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("🧩").scope(ServiceScope::Both).hidden(),
    properties: &[],
    new_state: no_state_box,
};

pub static SAR_CLASSES: [&ClassDescriptor; 3] = [&SAR_FOLDER, &ASSET_REFERENCE, &SAR_SERVICE];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instance::{ClassExt, ClassHandle, Script, Variant};

    #[test]
    fn sar_folders_point_at_a_script_and_asset_references_take_any_file() {
        let folder = SarFolder::new();
        assert!(folder.is_a("Folder"));
        let script = Script::new();
        script.set_parent(Some(folder.instance())).unwrap();
        folder.set_property("EntryPoint", Variant::Instance(Some(script.instance().clone()))).unwrap();
        assert_eq!(folder.entry_point().as_ref(), Some(script.instance()));
        assert!(folder.set_property("EntryPoint", Variant::Instance(Some(Folder::new().instance().clone()))).is_err());
        folder.set_property("Version", Variant::String("1.2.0".into())).unwrap();
        assert_eq!(folder.read(|state| state.version.clone()), "1.2.0");
        let reference = AssetReference::new();
        reference.set_property("Asset", Variant::String("data\\levels.json".into())).unwrap();
        assert_eq!(reference.get_property("Asset").unwrap(), Variant::String("data/levels.json".into()));
        assert!(crate::instance::class_registry().get("SarService").is_some_and(|class| class.is_service()));
    }
}
