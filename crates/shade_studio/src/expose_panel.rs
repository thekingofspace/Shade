use std::path::PathBuf;
use std::time::{Duration, Instant};

use shade_core::instance::{Instance, Variant};
use shade_core::scripting::expose;
use shade_core::scripting::expose_source::{self, ExposeField, ExposeValue};

use crate::history::Edit;
use crate::state::{ExposePanel, StudioEvent};
use crate::ui::{StudioContext, record, set_property_recorded};

const RECHECK: Duration = Duration::from_millis(1000);

fn source_path(script: &Instance) -> Option<String> {
    shade_core::ssmf::script_path(script)
}

fn modified_time(path: &std::path::Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(path).and_then(|metadata| metadata.modified()).ok()
}

fn load(context: &StudioContext, source_path: String) {
    let absolute = context.state.project.resolve(&source_path);
    let sender = context.state.emitter();
    shade_core::tasks::spawn_blocking(move || {
        let modified = modified_time(&absolute);
        let result = match std::fs::read_to_string(&absolute) {
            Err(error) => Err(format!("Could not read {source_path}: {error}")),
            Ok(source) => match shade_core::scripting::luau_compiler().compile(source.as_str()) {
                Err(error) => Err(format!("Script failed to compile: {}", shade_core::scripting::scheduler::error_message(&error))),
                Ok(_) => expose_source::parse(&source).map_err(|error| format!("Script failed to compile: {error}")),
            },
        };
        let _ = sender.send(StudioEvent::ExposeLoaded { source_path, result, modified });
    });
}

fn check(context: &StudioContext, source_path: String) {
    let absolute = context.state.project.resolve(&source_path);
    let sender = context.state.emitter();
    shade_core::tasks::spawn_blocking(move || {
        let _ = sender.send(StudioEvent::ExposeChecked { source_path, modified: modified_time(&absolute) });
    });
}

pub fn refresh(context: &mut StudioContext) {
    let Some(target) = context.state.selection.clone().filter(|instance| !instance.is_destroyed()) else {
        context.state.expose_panel = None;
        return;
    };
    let script = if target.is_a("BaseScript") { Some(target.clone()) } else { target.behaviour() };
    let Some((script, path)) = script.and_then(|script| source_path(&script).map(|path| (script, path))) else {
        context.state.expose_panel = None;
        return;
    };
    let opened = context.state.expose_panel.as_ref().is_some_and(|panel| panel.target == target && panel.source_path == path);
    if !opened {
        context.state.expose_panel =
            Some(ExposePanel { target, script, source_path: path.clone(), result: Ok(None), checked: Instant::now(), loading: true, checking: false, modified: None });
        load(context, path);
        return;
    }
    let Some(panel) = context.state.expose_panel.as_mut() else {
        return;
    };
    if panel.loading || panel.checking || panel.checked.elapsed() < RECHECK {
        return;
    }
    panel.checking = true;
    panel.checked = Instant::now();
    check(context, path);
}

pub fn checked(context: &mut StudioContext, source_path: String, modified: Option<std::time::SystemTime>) {
    let Some(panel) = context.state.expose_panel.as_mut().filter(|panel| panel.source_path == source_path) else {
        return;
    };
    panel.checking = false;
    panel.checked = Instant::now();
    if modified != panel.modified {
        panel.loading = true;
        load(context, source_path);
    }
}

pub fn loaded(context: &mut StudioContext, source_path: String, result: Result<Option<Vec<ExposeField>>, String>, modified: Option<std::time::SystemTime>) {
    let state = &mut *context.state;
    if let Some(panel) = state.expose_panel.as_mut().filter(|panel| panel.source_path == source_path) {
        if panel.result != result {
            state.expose_drafts.clear();
        }
        panel.result = result;
        panel.modified = modified;
        panel.loading = false;
        panel.checked = Instant::now();
    }
}

fn force_refresh(context: &mut StudioContext) {
    let Some(panel) = context.state.expose_panel.as_mut() else {
        return;
    };
    panel.loading = true;
    let path = panel.source_path.clone();
    load(context, path);
}

fn live(context: &StudioContext, apply: impl Fn(&shade_core::scripting::ScriptRuntime)) {
    if let Some(runtime) = context.runtime.0.as_ref() {
        apply(runtime);
    }
    if let Some(server) = context.state.play.as_ref().and_then(|session| session.server.as_ref()) {
        apply(server);
    }
}

pub fn set_literal(context: &mut StudioContext, script: Instance, key: String, value: ExposeValue) {
    let Some(source_path) = source_path(&script) else {
        return;
    };
    let path = context.state.project.resolve(&source_path);
    let sender = context.state.emitter();
    let literal = expose_source::format_value(&value);
    shade_core::tasks::spawn_blocking(move || {
        let outcome = std::fs::read_to_string(&path)
            .map_err(|error| format!("Could not read {source_path}: {error}"))
            .and_then(|before| expose_source::replace(&before, &key, &value).map(|after| (before, after)))
            .and_then(|(before, after)| std::fs::write(&path, &after).map(|_| (before, after)).map_err(|error| format!("Could not write {source_path}: {error}")));
        let _ = match outcome {
            Ok((before, after)) => sender.send(StudioEvent::ExposeWritten { path, before, after, source_path, key, literal }),
            Err(message) => sender.send(StudioEvent::Status(message)),
        };
    });
}

pub fn written(context: &mut StudioContext, path: PathBuf, before: String, after: String, source_path: String, key: String, literal: String) {
    if before != after {
        record(context, Edit::ScriptFile { path, before, after });
    }
    force_refresh(context);
    if context.state.is_playing() {
        live(context, |runtime| runtime.set_exposed(&source_path, &key, &literal));
    }
    context.state.status = format!("Set {} in {source_path}", key.replace('/', "."));
}

pub fn set_override(context: &mut StudioContext, instance: Instance, key: String, literal: Option<String>) {
    let mut overrides = expose::overrides(&instance);
    match &literal {
        Some(literal) => {
            overrides.insert(key.clone(), literal.clone());
        }
        None => {
            overrides.remove(&key);
        }
    }
    set_property_recorded(context, instance.clone(), "BehaviourExpose", Variant::String(expose::encode_overrides(&overrides)));
    if context.state.is_playing() {
        let default = context
            .state
            .expose_panel
            .as_ref()
            .and_then(|panel| panel.result.as_ref().ok().cloned().flatten())
            .and_then(|fields| fields.into_iter().find(|field| field.key() == key))
            .map(|field| expose_source::format_value(&field.value));
        live(context, |runtime| runtime.refresh_container(&instance, &key, default.as_deref()));
    }
}

pub fn set_instance(context: &mut StudioContext, target: Instance, key: String, picked: Option<Instance>) {
    let path = picked.as_ref().map(expose::path_of);
    if target.is_a("BaseScript") {
        let mut references = expose::references(&target);
        let dotted = key.replace('/', ".");
        match &path {
            Some(path) => {
                references.insert(dotted, path.clone());
            }
            None => {
                references.remove(&dotted);
            }
        }
        set_property_recorded(context, target.clone(), "ExposeInstances", Variant::String(expose::encode(&references)));
        if context.state.is_playing()
            && let Some(source_path) = source_path(&target)
        {
            let literal = path.as_ref().map(|path| format!("@{path}")).unwrap_or_else(|| String::from("nil"));
            live(context, |runtime| runtime.set_exposed(&source_path, &key, &literal));
        }
    } else {
        set_override(context, target, key, path.map(|path| format!("@{path}")));
    }
}

pub fn override_value(literal: &str) -> Option<ExposeValue> {
    if literal.starts_with('@') {
        return Some(ExposeValue::Instance(None));
    }
    let wrapped = format!("script.Expose = {{ Value = {literal} }}");
    expose_source::parse(&wrapped).ok().flatten().and_then(|fields| fields.into_iter().next()).map(|field| field.value)
}
