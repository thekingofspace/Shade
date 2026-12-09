use std::collections::{BTreeMap, HashMap};

use shade_core::instance::{Instance, Variant};
use shade_core::shading::parameters::{ShaderParameters, ShaderTextures, read_shader_data};
use shade_core::net::NetworkRole;
use shade_core::scripting::run_api::FrameEvent;
use shade_core::scripting::scheduler::error_message;
use shade_core::scripting::{RuntimeConfig, ScriptRuntime};

use crate::history::Edit;
use crate::ui::StudioContext;

const CHUNK_NAME: &str = "CommandBar";
const COMMAND_SOURCE: &str = "Command";
const HISTORY_LIMIT: usize = 100;
const ECHO_LIMIT: usize = 160;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CommandTarget {
    #[default]
    Scene,
    Shared,
    Server,
    Custom,
}

impl CommandTarget {
    pub fn choices(playing: bool, custom: bool) -> &'static [CommandTarget] {
        match (playing, custom) {
            (true, _) => &[CommandTarget::Scene, CommandTarget::Server],
            (false, false) => &[CommandTarget::Scene, CommandTarget::Shared, CommandTarget::Server],
            (false, true) => &[CommandTarget::Scene, CommandTarget::Shared, CommandTarget::Server, CommandTarget::Custom],
        }
    }

    pub fn label(self, playing: bool) -> &'static str {
        match (self, playing) {
            (CommandTarget::Scene | CommandTarget::Shared | CommandTarget::Custom, true) => "Client",
            (CommandTarget::Scene, false) => "Scene",
            (CommandTarget::Shared, false) => "Shared",
            (CommandTarget::Custom, false) => "Custom",
            (CommandTarget::Server, _) => "Server",
        }
    }

    pub fn hint(self, playing: bool) -> &'static str {
        match (self, playing) {
            (CommandTarget::Scene | CommandTarget::Shared | CommandTarget::Custom, true) => "Runs in the playing client",
            (CommandTarget::Server, true) => "Runs in the local play server",
            (CommandTarget::Scene, false) => "Runs against the open scene; changes can be undone",
            (CommandTarget::Shared, false) => "Runs against the shared tree (GameModuleService); changes can be undone",
            (CommandTarget::Server, false) => "Runs against the server tree (ServerScriptService); changes can be undone",
            (CommandTarget::Custom, false) => "Runs against the Custom tree (`service custom` services); changes can be undone",
        }
    }
}

#[derive(Default)]
pub struct CommandBar {
    pub source: String,
    pub target: CommandTarget,
    pub history: Vec<String>,
    pub recall: Option<usize>,
    runtimes: Vec<(Instance, ScriptRuntime)>,
}

impl CommandBar {
    pub fn remember(&mut self, source: &str) {
        self.history.retain(|previous| previous != source);
        self.history.push(source.to_string());
        if self.history.len() > HISTORY_LIMIT {
            self.history.remove(0);
        }
        self.recall = None;
    }

    pub fn recall(&mut self, older: bool) {
        if self.history.is_empty() {
            return;
        }
        let last = self.history.len() - 1;
        self.recall = match (self.recall, older) {
            (None, true) => Some(last),
            (None, false) => None,
            (Some(index), true) => Some(index.saturating_sub(1)),
            (Some(index), false) if index < last => Some(index + 1),
            (Some(_), false) => None,
        };
        self.source = self.recall.map(|index| self.history[index].clone()).unwrap_or_default();
    }

    pub fn step(&mut self, delta: f64, roots: [&Instance; 4]) {
        self.runtimes.retain(|(game, _)| !game.is_destroyed() && roots.contains(&game));
        for (_, runtime) in &self.runtimes {
            runtime.step();
            runtime.fire_frame_event(FrameEvent::Heartbeat, delta);
        }
    }
}

struct Captured {
    instance: Instance,
    parent: Option<Instance>,
    index: Option<usize>,
    properties: Vec<(&'static str, Variant)>,
    attributes: Vec<(String, Variant)>,
    tags: Vec<String>,
    shader: Option<ShaderData>,
}

type ShaderData = (ShaderParameters, ShaderTextures);

fn shader_data(instance: &Instance) -> Option<ShaderData> {
    read_shader_data(instance, |parameters, textures| (parameters.clone(), textures.clone()))
}

fn changed_keys<'a, V: PartialEq>(before: &'a BTreeMap<String, V>, after: &'a BTreeMap<String, V>) -> Vec<(&'a String, Option<&'a V>, Option<&'a V>)> {
    let mut names: Vec<&String> = before.keys().chain(after.keys()).collect();
    names.sort();
    names.dedup();
    names.into_iter().map(|name| (name, before.get(name), after.get(name))).filter(|(_, from, to)| from != to).collect()
}

fn capture(root: &Instance) -> (Vec<Captured>, HashMap<Instance, usize>) {
    let items: Vec<Captured> = std::iter::once(root.clone())
        .chain(root.descendants())
        .map(|instance| {
            let properties = instance
                .class()
                .all_properties()
                .into_iter()
                .filter(|property| property.is_writable() && property.name != "Parent")
                .filter_map(|property| instance.get_property(property.name).ok().map(|value| (property.name, value)))
                .collect();
            Captured { parent: instance.parent(), index: instance.child_index(), attributes: instance.attributes(), tags: instance.tags(), shader: shader_data(&instance), instance, properties }
        })
        .collect();
    let index = items.iter().enumerate().map(|(position, item)| (item.instance.clone(), position)).collect();
    (items, index)
}

fn diff(root: &Instance, before: &[Captured], known: &HashMap<Instance, usize>) -> (Vec<Edit>, usize) {
    let mut edits = Vec::new();
    let mut destroyed = 0;
    for captured in before {
        let instance = &captured.instance;
        if instance.is_destroyed() {
            destroyed += 1;
            continue;
        }
        let parent = instance.parent();
        if parent != captured.parent {
            edits.push(Edit::parent(instance, captured.parent.clone(), captured.index));
        }
        let tags = instance.tags();
        for tag in captured.tags.iter().filter(|tag| !tags.contains(tag)) {
            edits.push(Edit::Tag { instance: instance.clone(), tag: tag.clone(), added: false });
        }
        for tag in tags.iter().filter(|tag| !captured.tags.contains(tag)) {
            edits.push(Edit::Tag { instance: instance.clone(), tag: tag.clone(), added: true });
        }
        let current = instance.attributes();
        let mut names: Vec<&String> = captured.attributes.iter().map(|(name, _)| name).chain(current.iter().map(|(name, _)| name)).collect();
        names.sort();
        names.dedup();
        for name in names {
            let from = captured.attributes.iter().find(|(existing, _)| existing == name).map(|(_, value)| value.clone());
            let to = current.iter().find(|(existing, _)| existing == name).map(|(_, value)| value.clone());
            if from != to {
                edits.push(Edit::Attribute { instance: instance.clone(), name: name.clone(), from, to });
            }
        }
        for (property, from) in &captured.properties {
            if let Ok(to) = instance.get_property(property)
                && &to != from
            {
                edits.push(Edit::Property { instance: instance.clone(), property: *property, from: from.clone(), to });
            }
        }
        if let (Some((parameters, textures)), Some((current_parameters, current_textures))) = (&captured.shader, shader_data(instance)) {
            for (name, from, to) in changed_keys(parameters, &current_parameters) {
                edits.push(Edit::ShaderParameter { instance: instance.clone(), name: name.clone(), from: from.copied(), to: to.copied() });
            }
            for (name, from, to) in changed_keys(textures, &current_textures) {
                edits.push(Edit::ShaderTexture { instance: instance.clone(), name: name.clone(), from: from.cloned(), to: to.cloned() });
            }
        }
    }
    for instance in root.descendants() {
        if known.contains_key(&instance) {
            continue;
        }
        if let Some(parent) = instance.parent()
            && known.contains_key(&parent)
        {
            edits.push(Edit::parent(&instance, None, None));
        }
    }
    (edits, destroyed)
}

fn echo(source: &str) -> String {
    let flat = source.trim().replace('\n', " ");
    if flat.chars().count() > ECHO_LIMIT {
        format!("> {}…", flat.chars().take(ECHO_LIMIT).collect::<String>())
    } else {
        format!("> {flat}")
    }
}

fn edit_root(context: &StudioContext, target: CommandTarget) -> Instance {
    match target {
        CommandTarget::Scene => context.state.edit_game.clone(),
        CommandTarget::Shared => context.state.shared_tree.clone(),
        CommandTarget::Server => context.state.server_tree.clone(),
        CommandTarget::Custom => context.state.custom_tree.clone(),
    }
}

fn edit_runtime(context: &mut StudioContext, root: &Instance, target: CommandTarget) -> Option<usize> {
    let bar = &mut context.state.command_bar;
    bar.runtimes.retain(|(game, _)| !game.is_destroyed());
    if let Some(index) = bar.runtimes.iter().position(|(game, _)| game == root) {
        return Some(index);
    }
    let role = if target == CommandTarget::Server { NetworkRole::Server } else { NetworkRole::Client };
    let config = RuntimeConfig::new(context.state.project.root(), context.output.with_source(COMMAND_SOURCE), context.director.clone())
        .with_role(role)
        .with_environment(Some(context.state.environment.clone()))
        .in_studio(true)
        .without_behaviours();
    match ScriptRuntime::new(root.clone(), config) {
        Ok(runtime) => {
            let bar = &mut context.state.command_bar;
            bar.runtimes.push((root.clone(), runtime));
            Some(bar.runtimes.len() - 1)
        }
        Err(error) => {
            context.output.error(format!("Command bar could not start Luau: {}", error_message(&error)));
            None
        }
    }
}

impl CommandTarget {
    pub fn parse(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "scene" | "client" => Some(CommandTarget::Scene),
            "shared" => Some(CommandTarget::Shared),
            "server" => Some(CommandTarget::Server),
            "custom" => Some(CommandTarget::Custom),
            _ => None,
        }
    }
}

pub fn run(context: &mut StudioContext) {
    let source = context.state.command_bar.source.trim().to_string();
    if source.is_empty() {
        return;
    }
    context.state.command_bar.remember(&source);
    context.state.command_bar.source.clear();
    let target = context.state.command_bar.target;
    execute(context, target, &source);
}

pub fn execute(context: &mut StudioContext, target: CommandTarget, source: &str) {
    context.output.with_source(COMMAND_SOURCE).info(echo(source));
    if context.state.is_playing() {
        let runtime = match target {
            CommandTarget::Server => context.state.play.as_ref().and_then(|play| play.server.as_ref()),
            _ => context.runtime.0.as_ref(),
        };
        match runtime {
            Some(runtime) => {
                if let Err(error) = runtime.execute(CHUNK_NAME, source) {
                    context.output.error(error_message(&error));
                }
            }
            None => context.output.warn(format!("The {} is not running", target.label(true).to_lowercase())),
        }
        return;
    }
    let root = edit_root(context, target);
    let Some(index) = edit_runtime(context, &root, target) else {
        return;
    };
    let (before, known) = capture(&root);
    if !context.state.command_bar.runtimes[index].1.setup_finished() {
        context.output.with_source(COMMAND_SOURCE).warn("Shade Script setup is still running in this runtime, so the command runs when it finishes and its changes can't be undone");
    }
    let failure = {
        let runtime = &context.state.command_bar.runtimes[index].1;
        let failure = runtime.execute(CHUNK_NAME, source).err().map(|error| error_message(&error));
        runtime.step();
        failure
    };
    if let Some(message) = failure {
        context.output.with_source(COMMAND_SOURCE).error(message);
    }
    let (edits, destroyed) = diff(&root, &before, &known);
    if destroyed > 0 {
        context.output.warn(format!("{destroyed} destroyed instance(s) cannot be restored with undo; set Parent to nil to make removals undoable"));
    }
    if !edits.is_empty() {
        crate::ui::record_group(context, "Command", edits);
        context.state.mark_dirty();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shade_core::instance::{ClassHandle, DataModel, game};
    use shade_core::output::OutputSink;
    use shade_core::scene::SceneDirector;

    fn runtime(root: &Instance) -> ScriptRuntime {
        let config = RuntimeConfig::new(std::env::temp_dir(), OutputSink::new(), SceneDirector::default()).in_studio(true).without_behaviours();
        ScriptRuntime::new(root.clone(), config).expect("runtime")
    }

    #[test]
    fn runtimes_of_trees_that_are_no_longer_edited_are_dropped() {
        let old_scene = DataModel::new(None).into_instance();
        let scene = DataModel::new(None).into_instance();
        let shared = game::new_shared_tree();
        let server = game::new_server_game();
        let mut bar = CommandBar::default();
        for root in [&old_scene, &scene, &shared] {
            bar.runtimes.push((root.clone(), runtime(root)));
        }
        let old = old_scene.downgrade();
        drop(old_scene);
        bar.step(0.016, [&scene, &shared, &server, &game::new_custom_tree()]);
        assert_eq!(bar.runtimes.len(), 2);
        assert!(bar.runtimes.iter().all(|(root, _)| *root == scene || *root == shared));
        assert!(old.upgrade().is_none(), "the previous scene is freed once its command runtime is dropped");
    }
}
