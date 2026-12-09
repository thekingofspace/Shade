use std::time::{Duration, Instant};

use shade_core::instance::{Instance, Variant};
use shade_core::shading::parameters::{ShaderParameter, edit_shader_data};

const LIMIT: usize = 200;
const BYTE_BUDGET: usize = 192 * 1024 * 1024;
const INSTANCE_WEIGHT: usize = 2048;
const EDIT_OVERHEAD: usize = 128;
const WEIGHT_SCAN_LIMIT: usize = 1_000_000;
const MERGE_WINDOW: Duration = Duration::from_millis(600);

pub enum Edit {
    Parent { instance: Instance, from: Option<Instance>, to: Option<Instance>, from_index: Option<usize>, to_index: Option<usize> },
    Order { parent: Instance, from: Vec<Instance>, to: Vec<Instance> },
    Property { instance: Instance, property: &'static str, from: Variant, to: Variant },
    Attribute { instance: Instance, name: String, from: Option<Variant>, to: Option<Variant> },
    Tag { instance: Instance, tag: String, added: bool },
    ScriptFile { path: std::path::PathBuf, before: String, after: String },
    ShaderParameter { instance: Instance, name: String, from: Option<ShaderParameter>, to: Option<ShaderParameter> },
    ShaderTexture { instance: Instance, name: String, from: Option<String>, to: Option<String> },
    Group { label: String, edits: Vec<Edit> },
}

impl Edit {
    pub fn parent(instance: &Instance, from: Option<Instance>, from_index: Option<usize>) -> Edit {
        Edit::Parent { instance: instance.clone(), from, to: instance.parent(), from_index, to_index: instance.child_index() }
    }

    fn describe(&self) -> String {
        match self {
            Self::Parent { instance, from: None, .. } => format!("insert {}", instance.name()),
            Self::Parent { instance, to: None, .. } => format!("delete {}", instance.name()),
            Self::Parent { instance, .. } => format!("move {}", instance.name()),
            Self::Order { parent, .. } => format!("reorder {}", parent.name()),
            Self::Property { instance, property, .. } => format!("{property} of {}", instance.name()),
            Self::Attribute { instance, name, .. } => format!("attribute {name} of {}", instance.name()),
            Self::Tag { instance, tag, added: true } => format!("add tag {tag} to {}", instance.name()),
            Self::Tag { instance, tag, added: false } => format!("remove tag {tag} from {}", instance.name()),
            Self::ScriptFile { path, .. } => format!("edit {}", path.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_default()),
            Self::ShaderParameter { instance, name, .. } => format!("shader parameter {name} of {}", instance.name()),
            Self::ShaderTexture { instance, name, .. } => format!("shader texture {name} of {}", instance.name()),
            Self::Group { label, .. } => label.clone(),
        }
    }

    fn weight(&self) -> usize {
        EDIT_OVERHEAD
            + match self {
                Self::Parent { instance, from, to, .. } if from.is_none() || to.is_none() => instance.subtree_size(WEIGHT_SCAN_LIMIT) * INSTANCE_WEIGHT,
                Self::Order { from, to, .. } => (from.len() + to.len()) * std::mem::size_of::<Instance>(),
                Self::Parent { .. } | Self::Property { .. } | Self::Attribute { .. } | Self::Tag { .. } | Self::ShaderParameter { .. } | Self::ShaderTexture { .. } => 0,
                Self::ScriptFile { before, after, .. } => before.len() + after.len(),
                Self::Group { edits, .. } => edits.iter().map(Edit::weight).sum(),
            }
    }

    fn attachments(&self, forward: bool, found: &mut Vec<(Instance, bool)>) {
        match self {
            Self::Parent { instance, from, to, .. } => {
                let (source, target) = if forward { (from, to) } else { (to, from) };
                match (source.is_some(), target.is_some()) {
                    (true, false) => found.push((instance.clone(), false)),
                    (false, true) => found.push((instance.clone(), true)),
                    _ => {}
                }
            }
            Self::Order { .. } | Self::Property { .. } | Self::Attribute { .. } | Self::Tag { .. } | Self::ScriptFile { .. } | Self::ShaderParameter { .. } | Self::ShaderTexture { .. } => {}
            Self::Group { edits, .. } => {
                for edit in edits {
                    edit.attachments(forward, found);
                }
            }
        }
    }

    fn apply(&self, forward: bool) -> Result<(), String> {
        match self {
            Self::Parent { instance, from, to, from_index, to_index } => {
                let (target, index) = if forward { (to, to_index) } else { (from, from_index) };
                match (target, index) {
                    _ if instance.is_service() => instance.move_service(target.as_ref(), *index),
                    (Some(target), Some(index)) => instance.set_parent_at(Some(target), *index),
                    _ => instance.set_parent(target.as_ref()),
                }
                .map_err(|error| error.to_string())
            }
            Self::Order { parent, from, to } => {
                parent.reorder_children(if forward { to } else { from });
                Ok(())
            }
            Self::Property { instance, property, from, to } => {
                let value = if forward { to } else { from };
                instance.set_property(property, value.clone()).map_err(|error| error.to_string())
            }
            Self::Attribute { instance, name, from, to } => {
                let value = if forward { to } else { from };
                instance.set_attribute(name, value.clone().unwrap_or(Variant::Nil)).map_err(|error| error.to_string())
            }
            Self::ScriptFile { path, before, after } => {
                let path = path.clone();
                let text = if forward { after.clone() } else { before.clone() };
                shade_core::tasks::spawn_blocking(move || {
                    let _ = std::fs::write(path, text);
                });
                Ok(())
            }
            Self::Tag { instance, tag, added } => {
                if *added == forward {
                    instance.add_tag(tag).map(|_| ()).map_err(|error| error.to_string())
                } else {
                    instance.remove_tag(tag);
                    Ok(())
                }
            }
            Self::ShaderParameter { instance, name, from, to } => {
                let value = if forward { to } else { from };
                edit_shader_data(instance, |parameters, _| match value {
                    Some(value) => {
                        parameters.insert(name.clone(), *value);
                    }
                    None => {
                        parameters.remove(name);
                    }
                })
                .ok_or_else(|| format!("{} has no shader parameters", instance.class_name()))
            }
            Self::ShaderTexture { instance, name, from, to } => {
                let value = if forward { to } else { from };
                edit_shader_data(instance, |_, textures| match value {
                    Some(value) => {
                        textures.insert(name.clone(), value.clone());
                    }
                    None => {
                        textures.remove(name);
                    }
                })
                .ok_or_else(|| format!("{} has no shader textures", instance.class_name()))
            }
            Self::Group { edits, .. } => {
                if forward {
                    edits.iter().try_for_each(|edit| edit.apply(true))
                } else {
                    edits.iter().rev().try_for_each(|edit| edit.apply(false))
                }
            }
        }
    }
}

#[derive(Default)]
pub struct History {
    undo: std::collections::VecDeque<(Edit, usize)>,
    redo: Vec<(Edit, usize)>,
    last_record: Option<Instant>,
    bytes: usize,
}

impl History {
    pub fn record(&mut self, edit: Edit) {
        let recent = self.last_record.is_some_and(|at| at.elapsed() < MERGE_WINDOW);
        self.last_record = Some(Instant::now());
        if recent
            && let Edit::Attribute { instance, name, to, .. } = &edit
            && let Some((Edit::Attribute { instance: last_instance, name: last_name, to: last_to, from }, _)) = self.undo.back_mut()
            && last_instance == instance
            && last_name == name
            && from.is_some() == to.is_some()
        {
            *last_to = to.clone();
            self.clear_redo();
            return;
        }
        if recent
            && let Edit::ShaderParameter { instance, name, to, .. } = &edit
            && let Some((Edit::ShaderParameter { instance: last_instance, name: last_name, to: last_to, from }, _)) = self.undo.back_mut()
            && last_instance == instance
            && last_name == name
            && from.is_some() == to.is_some()
        {
            *last_to = *to;
            self.clear_redo();
            return;
        }
        self.clear_redo();
        let weight = edit.weight();
        self.bytes += weight;
        self.undo.push_back((edit, weight));
        self.trim();
    }

    fn clear_redo(&mut self) {
        for (_, weight) in self.redo.drain(..) {
            self.bytes -= weight;
        }
    }

    fn trim(&mut self) {
        while self.undo.len() > 1 && (self.undo.len() > LIMIT || self.bytes > BYTE_BUDGET) {
            if let Some((_, weight)) = self.undo.pop_front() {
                self.bytes -= weight;
            }
        }
    }


    pub fn steps(&self) -> usize {
        self.undo.len() + self.redo.len()
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) -> Option<(Result<String, String>, Vec<(Instance, bool)>)> {
        let (edit, weight) = self.undo.pop_back()?;
        let result = edit.apply(false).map(|_| format!("Undid {}", edit.describe()));
        let mut attachments = Vec::new();
        edit.attachments(false, &mut attachments);
        self.redo.push((edit, weight));
        Some((result, attachments))
    }

    pub fn redo(&mut self) -> Option<(Result<String, String>, Vec<(Instance, bool)>)> {
        let (edit, weight) = self.redo.pop()?;
        let result = edit.apply(true).map(|_| format!("Redid {}", edit.describe()));
        let mut attachments = Vec::new();
        edit.attachments(true, &mut attachments);
        self.undo.push_back((edit, weight));
        self.trim();
        Some((result, attachments))
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.bytes = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(parent: &Instance) -> Vec<String> {
        parent.children().iter().map(Instance::name).collect()
    }

    fn folder(name: &str, parent: Option<&Instance>) -> Instance {
        let instance = Instance::new("Folder").unwrap();
        instance.set_name(name).unwrap();
        instance.set_parent(parent).unwrap();
        instance
    }

    #[test]
    fn undoing_a_delete_or_move_restores_the_child_position() {
        let parent = folder("Parent", None);
        let other = folder("Other", None);
        let [_, middle, last] = ["A", "B", "C"].map(|name| folder(name, Some(&parent)));
        let mut history = History::default();
        let index = middle.child_index();
        middle.set_parent(None).unwrap();
        history.record(Edit::parent(&middle, Some(parent.clone()), index));
        assert_eq!(names(&parent), ["A", "C"]);
        history.undo().unwrap().0.unwrap();
        assert_eq!(names(&parent), ["A", "B", "C"], "undo puts the deleted child back where it was");
        history.redo().unwrap().0.unwrap();
        history.undo().unwrap().0.unwrap();
        assert_eq!(names(&parent), ["A", "B", "C"]);
        let index = last.child_index();
        folder("Z", Some(&other));
        last.set_parent(Some(&other)).unwrap();
        history.record(Edit::Group { label: String::from("reparent"), edits: vec![Edit::parent(&last, Some(parent.clone()), index)] });
        let moved_to = last.child_index();
        history.undo().unwrap().0.unwrap();
        assert_eq!(names(&parent), ["A", "B", "C"]);
        history.redo().unwrap().0.unwrap();
        assert_eq!(last.child_index(), moved_to);
        assert_eq!(names(&other), ["Z", "C"]);
    }

    #[test]
    fn order_edits_undo_and_redo() {
        let parent = folder("Parent", None);
        let children = ["A", "B", "C"].map(|name| folder(name, Some(&parent)));
        let from = parent.children();
        let to = vec![children[2].clone(), children[0].clone(), children[1].clone()];
        assert!(parent.reorder_children(&to));
        let mut history = History::default();
        history.record(Edit::Order { parent: parent.clone(), from, to });
        history.undo().unwrap().0.unwrap();
        assert_eq!(names(&parent), ["A", "B", "C"]);
        history.redo().unwrap().0.unwrap();
        assert_eq!(names(&parent), ["C", "A", "B"]);
    }
}
