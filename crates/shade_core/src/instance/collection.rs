use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};

use super::{Instance, InstanceError, Variant};
use crate::signal::GameBindableInput;

pub const MAX_TAG_LENGTH: usize = 100;

static USED: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
struct TagSignals(HashMap<String, (GameBindableInput, GameBindableInput)>);

pub fn validate_tag(tag: &str) -> Result<(), InstanceError> {
    if tag.is_empty() || tag.len() > MAX_TAG_LENGTH {
        return Err(InstanceError::InvalidValue(format!("tags must be 1 to {MAX_TAG_LENGTH} bytes long, got \"{tag}\"")));
    }
    USED.store(true, Ordering::Release);
    Ok(())
}

pub fn any_tagged() -> bool {
    USED.load(Ordering::Acquire)
}

fn signals_for(root: &Instance, tag: &str, create: bool) -> Option<(GameBindableInput, GameBindableInput)> {
    if !create {
        return root.existing_extra(|signals: &mut TagSignals| signals.0.get(tag).cloned()).flatten();
    }
    Some(root.with_extra(|signals: &mut TagSignals| {
        signals.0.entry(tag.to_string()).or_insert_with(|| (GameBindableInput::new("InstanceAdded"), GameBindableInput::new("InstanceRemoved"))).clone()
    }))
}

pub fn added_signal(root: &Instance, tag: &str) -> GameBindableInput {
    signals_for(root, tag, true).map(|(added, _)| added).expect("created on demand")
}

pub fn removed_signal(root: &Instance, tag: &str) -> GameBindableInput {
    signals_for(root, tag, true).map(|(_, removed)| removed).expect("created on demand")
}

fn fire(root: &Instance, instance: &Instance, tag: &str, added: bool) {
    if !root.is_data_model() {
        return;
    }
    let Some((on_added, on_removed)) = signals_for(root, tag, false) else {
        return;
    };
    let signal = if added { on_added } else { on_removed };
    if signal.has_bindings() {
        signal.fire(vec![Variant::Instance(Some(instance.clone()))]);
    }
}

pub(super) fn tagged(instance: &Instance, tag: &str, added: bool) {
    fire(&instance.root(), instance, tag, added);
}

pub(super) fn moved(instance: &Instance, old_root: Option<Instance>, new_root: Option<Instance>) {
    let old_root = old_root.unwrap_or_else(|| instance.clone());
    let new_root = new_root.unwrap_or_else(|| instance.clone());
    if old_root == new_root || (!old_root.is_data_model() && !new_root.is_data_model()) {
        return;
    }
    let mut tagged = Vec::new();
    if instance.has_any_tag() {
        tagged.push(instance.clone());
    }
    tagged.extend(instance.descendants().into_iter().filter(Instance::has_any_tag));
    for item in tagged {
        for tag in item.tags() {
            fire(&old_root, &item, &tag, false);
            fire(&new_root, &item, &tag, true);
        }
    }
}

pub fn tagged_in(root: &Instance, tag: &str) -> Vec<Instance> {
    root.descendants().into_iter().filter(|instance| instance.has_tag(tag)).collect()
}

pub fn all_tags(root: &Instance) -> Vec<String> {
    let tags: BTreeSet<String> = root.descendants().iter().flat_map(Instance::tags).collect();
    tags.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instance::{ClassHandle, DataModel, Folder};

    #[test]
    fn tags_follow_instances_in_and_out_of_the_game() {
        let game = DataModel::new(None);
        let root = game.instance().clone();
        let added = added_signal(&root, "Enemy");
        let removed = removed_signal(&root, "Enemy");
        let seen: std::sync::Arc<parking_lot::Mutex<Vec<String>>> = Default::default();
        let log = seen.clone();
        let name = |values: &[Variant]| match values.first() {
            Some(Variant::Instance(Some(instance))) => instance.name(),
            _ => String::new(),
        };
        let _added = added.bind_native(None, move |values| log.lock().push(format!("added {}", name(values))));
        let log = seen.clone();
        let _removed = removed.bind_native(None, move |values| log.lock().push(format!("removed {}", name(values))));
        let folder = Folder::new();
        folder.set_name("Goblin").unwrap();
        assert!(folder.instance().add_tag("Enemy").unwrap());
        assert!(!folder.instance().add_tag("Enemy").unwrap());
        assert!(folder.instance().add_tag("").is_err());
        folder.set_parent(Some(game.workspace().unwrap().instance())).unwrap();
        assert_eq!(tagged_in(&root, "Enemy"), vec![folder.instance().clone()]);
        assert_eq!(all_tags(&root), vec![String::from("Enemy")]);
        let copy = folder.instance().clone_instance().unwrap();
        assert!(copy.has_tag("Enemy"));
        assert!(folder.instance().remove_tag("Enemy"));
        assert!(folder.instance().add_tag("Enemy").unwrap());
        folder.instance().destroy().unwrap();
        assert!(tagged_in(&root, "Enemy").is_empty());
        assert_eq!(*seen.lock(), vec!["added Goblin", "removed Goblin", "added Goblin", "removed Goblin"]);
    }
}
