use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, unbounded};
use serde_json::{Map, Value, json};
use shade_core::datatypes::{CFrame, Color3, Vector3};
use shade_core::instance::{ClassExt, Instance, PropertyKind, SerializedValue, Variant, class_registry};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;

use crate::history::Edit;
use crate::ui::{Action, StudioContext};

pub const INFO_FILE: &str = "ipc.json";
const REPLY_TIMEOUT: Duration = Duration::from_secs(30);
const DEFAULT_DEPTH: usize = 4;
const DEFAULT_OUTPUT: usize = 100;
const SHARED_PREFIX: &str = "Shared";
const SERVER_PREFIX: &str = "Server";
const CUSTOM_PREFIX: &str = "Custom";

pub const ACTIONS: &[(&str, &str)] = &[
    ("ping", "{} -> project, scene, playing, dirty, pid, extensions { linked, fingerprint, phase }"),
    ("help", "{} -> every action and its arguments"),
    ("scenes", "{} -> scene names, current and start scene"),
    ("open_scene", "{ name } -> switches the edited scene"),
    ("save", "{} -> saves the current scene"),
    ("play", "{} -> starts a play session"),
    ("stop", "{} -> stops the play session"),
    ("undo", "{} -> undoes the last edit"),
    ("redo", "{} -> redoes the last undone edit"),
    ("tree", "{ path?, depth? } -> instance tree with names and classes; paths start in the scene, or with Shared., Server. or Custom. (the Custom panel's `service custom` services)"),
    ("find", "{ name?, className?, under?, limit? } -> matching instance paths"),
    ("get", "{ path, property? } -> one property or every property"),
    ("set", "{ path, property, value } -> sets a property (plain JSON or {type, value})"),
    ("create", "{ className, parent?, name?, properties? } -> path of the new instance"),
    ("delete", "{ path } -> removes the instance"),
    ("rename", "{ path, name } -> renames the instance"),
    ("move", "{ path, parent } -> reparents the instance"),
    ("select", "{ paths } -> replaces the Studio selection"),
    ("selection", "{} -> selected instance paths"),
    ("output", "{ limit? } -> recent output lines"),
    ("classes", "{} -> creatable class names"),
    ("sourcemap", "{} -> rewrites sourcemap.json now"),
    ("run", "{ source, target? } -> runs Luau like the command bar (target scene, shared, server, custom or client)"),
    ("screenshot", "{ path, viewport? } -> saves a PNG of the Studio window, or only the 3D viewport with viewport = true"),
    ("compile", "{} -> compiles the project with Settings > Compile, in the background; watch ping's compile field"),
    ("compile_cancel", "{} -> cancels the running compile: stops cargo and its child processes and keeps the previous build output"),
    ("import_model", "{ file } -> imports a .ssmf, .rbxm, .rbxmx, .rbxl or .rbxlx file in the background; output gets an \"Imported ...\" or \"Import failed\" line"),
    ("export_model", "{ paths, file } -> exports instances to .ssmf (with scripts and assets), .rbxm or .rbxmx in the background; output gets an \"Exported ...\" or \"Export failed\" line"),
    ("export_sar", "{ path, file } -> exports a SarFolder as a .sar mod archive (scripts, assets and the files they reference) in the background; output gets an \"Exported ...\" or \"Export failed\" line"),
    ("open_window", "{ name, tab? } -> opens a Studio window (collision_groups, settings, support, packages)"),
    ("packages_list", "{ refresh? } -> packages in the index (Settings > Studio > Package index or SHADE_PACKAGES_INDEX) with installed version, local changes and compatibility"),
    ("packages_install", "{ name, version?, overwrite?, prompt? } -> downloads, verifies and installs a package into extensions/<name>, answering when done; prompt = true opens the Packages window's confirmation instead"),
    ("packages_remove", "{ name } -> moves extensions/<name> to .shade/trash/packages and drops it from extensions/packages.lock.json"),
    ("reload_extensions", "{ force? } -> rebuilds Studio with the crates in extensions/ in the background and restarts into it, keeping unsaved edits; watch ping's extensions.phase and pid"),
];

const RESTART_SAFE: &[&str] = &["ping", "help", "scenes", "tree", "find", "get", "selection", "output", "classes", "screenshot", "compile_cancel"];

pub struct Request {
    pub action: String,
    pub args: Value,
    pub reply: oneshot::Sender<Result<Value, String>>,
}

pub struct IpcServer {
    requests: Receiver<Request>,
    task: tokio::task::JoinHandle<()>,
    info: PathBuf,
    token: String,
    published: Arc<AtomicBool>,
}

impl IpcServer {
    pub fn start(project_root: &Path) -> Self {
        let (sender, requests) = unbounded();
        let token = hex::encode(shade_core::pack::random_key());
        let info = project_root.join(".shade").join(INFO_FILE);
        let published = Arc::new(AtomicBool::new(false));
        let task = shade_core::tasks::spawn(serve(sender, token.clone(), info.clone(), project_root.to_path_buf(), published.clone()));
        Self { requests, task, info, token, published }
    }

    pub fn next(&self) -> Option<Request> {
        self.requests.try_recv().ok()
    }

    pub fn published(&self) -> bool {
        self.published.load(Ordering::Acquire)
    }
}

fn owns_info(info: &Path, token: &str) -> bool {
    std::fs::read(info)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .is_some_and(|details| details.get("token").and_then(Value::as_str) == Some(token))
}

impl Drop for IpcServer {
    fn drop(&mut self) {
        self.task.abort();
        let info = self.info.clone();
        let token = std::mem::take(&mut self.token);
        shade_core::tasks::spawn_blocking(move || {
            if owns_info(&info, &token) {
                let _ = std::fs::remove_file(&info);
            }
        });
    }
}

async fn serve(sender: Sender<Request>, token: String, info: PathBuf, root: PathBuf, published: Arc<AtomicBool>) {
    let listener = match TcpListener::bind(("127.0.0.1", 0)).await {
        Ok(listener) => listener,
        Err(error) => {
            bevy::log::warn!("Studio IPC could not start: {error}");
            return;
        }
    };
    let port = listener.local_addr().map(|address| address.port()).unwrap_or_default();
    let details = json!({ "port": port, "token": token, "pid": std::process::id(), "project": root });
    if let Some(parent) = info.parent() {
        let _ = tokio::fs::create_dir_all(parent).await;
    }
    let temporary = info.with_extension(format!("{}.tmp", std::process::id()));
    let written = tokio::fs::write(&temporary, serde_json::to_vec_pretty(&details).unwrap_or_default()).await.and(tokio::fs::rename(&temporary, &info).await);
    match written {
        Ok(()) => published.store(true, Ordering::Release),
        Err(error) => bevy::log::warn!("Studio IPC could not write {}: {error}", info.display()),
    }
    loop {
        let Ok((stream, _)) = listener.accept().await else {
            continue;
        };
        tokio::spawn(connection(stream, sender.clone(), token.clone()));
    }
}

async fn connection(stream: TcpStream, sender: Sender<Request>, token: String) {
    let (read, mut write) = stream.into_split();
    let mut lines = BufReader::new(read).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        if line.trim().is_empty() {
            continue;
        }
        let mut text = respond(&line, &sender, &token).await.to_string();
        text.push('\n');
        if write.write_all(text.as_bytes()).await.is_err() {
            break;
        }
    }
}

async fn respond(line: &str, sender: &Sender<Request>, token: &str) -> Value {
    let request: Value = match serde_json::from_str(line) {
        Ok(request) => request,
        Err(error) => return json!({ "ok": false, "error": format!("invalid JSON: {error}") }),
    };
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    if request.get("token").and_then(Value::as_str) != Some(token) {
        return json!({ "id": id, "ok": false, "error": "invalid token" });
    }
    let Some(action) = request.get("action").and_then(Value::as_str) else {
        return json!({ "id": id, "ok": false, "error": "missing action" });
    };
    let args = request.get("args").cloned().unwrap_or_else(|| json!({}));
    let (reply, answer) = oneshot::channel();
    if sender.send(Request { action: action.to_string(), args, reply }).is_err() {
        return json!({ "id": id, "ok": false, "error": "Studio is closing" });
    }
    match tokio::time::timeout(REPLY_TIMEOUT, answer).await {
        Ok(Ok(Ok(result))) => json!({ "id": id, "ok": true, "result": result }),
        Ok(Ok(Err(error))) => json!({ "id": id, "ok": false, "error": error }),
        _ => json!({ "id": id, "ok": false, "error": "Studio did not answer" }),
    }
}

pub fn client(project: &Path, action: &str, args: Option<&str>) -> Result<String, String> {
    use std::io::{BufRead, Write};
    let info_path = project.join(".shade").join(INFO_FILE);
    let info: Value = std::fs::read(&info_path)
        .map_err(|error| format!("{}: {error} (is Studio open on this project?)", info_path.display()))
        .and_then(|bytes| serde_json::from_slice(&bytes).map_err(|error| error.to_string()))?;
    let port = info.get("port").and_then(Value::as_u64).ok_or("ipc.json has no port")?;
    let token = info.get("token").and_then(Value::as_str).ok_or("ipc.json has no token")?;
    let args: Value = match args {
        Some(text) => serde_json::from_str(text).map_err(|error| format!("arguments are not JSON: {error}"))?,
        None => json!({}),
    };
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port as u16)).map_err(|error| format!("could not reach Studio: {error}"))?;
    stream.set_read_timeout(Some(REPLY_TIMEOUT + Duration::from_secs(5))).map_err(|error| error.to_string())?;
    let mut line = json!({ "id": 1, "token": token, "action": action, "args": args }).to_string();
    line.push('\n');
    stream.write_all(line.as_bytes()).map_err(|error| error.to_string())?;
    let mut reply = String::new();
    std::io::BufReader::new(stream).read_line(&mut reply).map_err(|error| error.to_string())?;
    let reply: Value = serde_json::from_str(&reply).map_err(|error| format!("bad reply: {error}"))?;
    if reply.get("ok").and_then(Value::as_bool) == Some(true) {
        Ok(serde_json::to_string_pretty(reply.get("result").unwrap_or(&Value::Null)).unwrap_or_default())
    } else {
        Err(reply.get("error").and_then(Value::as_str).unwrap_or("unknown error").to_string())
    }
}

struct Roots {
    scene: Instance,
    shared: Instance,
    server: Option<Instance>,
    custom: Instance,
}

impl Roots {
    fn of(context: &StudioContext) -> Self {
        Self {
            scene: context.state.displayed_game(),
            shared: context.state.displayed_shared(),
            server: context.state.displayed_server(),
            custom: context.state.displayed_custom(),
        }
    }

    fn path(&self, instance: &Instance) -> String {
        let mut names: Vec<String> = std::iter::once(instance.clone()).chain(instance.ancestors()).map(|node| node.name()).collect();
        names.pop();
        names.reverse();
        let prefix = if (instance == &self.shared || instance.is_descendant_of(&self.shared)) && self.shared != self.scene {
            Some(SHARED_PREFIX)
        } else if (instance == &self.custom || instance.is_descendant_of(&self.custom)) && self.custom != self.scene {
            Some(CUSTOM_PREFIX)
        } else if self.server.as_ref().is_some_and(|server| instance == server || instance.is_descendant_of(server)) {
            Some(SERVER_PREFIX)
        } else {
            None
        };
        let mut path = names.join(".");
        if let Some(prefix) = prefix {
            path = if path.is_empty() { prefix.to_string() } else { format!("{prefix}.{path}") };
        }
        path
    }

    fn resolve(&self, path: &Value) -> Result<Instance, String> {
        let segments: Vec<String> = match path {
            Value::String(text) => text.split('.').filter(|segment| !segment.is_empty()).map(str::to_string).collect(),
            Value::Array(parts) => parts.iter().filter_map(Value::as_str).map(str::to_string).collect(),
            Value::Null => Vec::new(),
            other => return Err(format!("a path must be a string or an array, got {other}")),
        };
        let mut segments = segments.as_slice();
        if segments.first().is_some_and(|first| first == "game") {
            segments = &segments[1..];
        }
        let (mut current, rest) = match segments.first().map(String::as_str) {
            Some(SHARED_PREFIX) => (self.shared.clone(), &segments[1..]),
            Some(SERVER_PREFIX) => (self.server.clone().ok_or("there is no server tree")?, &segments[1..]),
            Some(CUSTOM_PREFIX) => (self.custom.clone(), &segments[1..]),
            Some(first) => {
                let roots = [Some(&self.scene), Some(&self.shared), self.server.as_ref(), Some(&self.custom)];
                let start = roots
                    .into_iter()
                    .flatten()
                    .find(|root| child(root, first).is_some())
                    .cloned()
                    .unwrap_or_else(|| self.scene.clone());
                (start, segments)
            }
            None => (self.scene.clone(), segments),
        };
        for segment in rest {
            current = child(&current, segment).ok_or_else(|| format!("{} has no child named {segment}", self.path(&current)))?;
        }
        Ok(current)
    }
}

fn child(parent: &Instance, name: &str) -> Option<Instance> {
    let children = parent.children();
    children.iter().find(|child| child.name() == name).or_else(|| children.iter().find(|child| child.class_name() == name)).cloned()
}

fn text<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args.get(key).and_then(Value::as_str).ok_or_else(|| format!("missing \"{key}\""))
}

fn variant_json(value: &Variant, roots: &Roots) -> Value {
    match value {
        Variant::Nil => Value::Null,
        Variant::Bool(flag) => json!(flag),
        Variant::Number(number) => json!(number),
        Variant::String(text) => json!(text),
        Variant::Vector3(vector) => json!([vector.x, vector.y, vector.z]),
        Variant::CFrame(cframe) => json!(cframe.components()),
        Variant::Color3(color) => json!([color.r, color.g, color.b]),
        Variant::Vector2(vector) => json!([vector.x, vector.y]),
        Variant::UDim(udim) => json!([udim.scale, udim.offset]),
        Variant::UDim2(udim2) => json!(udim2.components()),
        Variant::Rect(rect) => json!(rect.components()),
        Variant::ColorSequence(sequence) => json!(sequence.keypoints.iter().map(|keypoint| [keypoint.time, keypoint.value.r, keypoint.value.g, keypoint.value.b]).collect::<Vec<_>>()),
        Variant::NumberSequence(sequence) => json!(sequence.keypoints.iter().map(|keypoint| [keypoint.time, keypoint.value, keypoint.envelope]).collect::<Vec<_>>()),
        Variant::Enum(item) => json!(item.name()),
        Variant::Instance(instance) => instance.as_ref().map(|instance| json!(roots.path(instance))).unwrap_or(Value::Null),
        Variant::Uuid(uuid) => json!(uuid.to_string()),
    }
}

fn numbers(value: &Value) -> Option<Vec<f32>> {
    match value {
        Value::Array(items) => items.iter().map(|item| item.as_f64().map(|number| number as f32)).collect(),
        Value::Object(fields) => ["x", "y", "z"].iter().map(|key| fields.get(*key).and_then(Value::as_f64).map(|number| number as f32)).collect(),
        _ => None,
    }
}

fn json_variant(kind: PropertyKind, value: &Value, roots: &Roots) -> Result<Variant, String> {
    if let Value::Object(fields) = value
        && fields.contains_key("type")
    {
        let tagged: SerializedValue = serde_json::from_value(value.clone()).map_err(|error| error.to_string())?;
        return Ok(tagged.into_variant(|uuid| roots.scene.descendants().into_iter().find(|instance| instance.uuid() == uuid)));
    }
    let wrong = || format!("{value} is not a valid {}", kind.type_name());
    Ok(match kind {
        PropertyKind::Bool => Variant::Bool(value.as_bool().ok_or_else(wrong)?),
        PropertyKind::Number => Variant::Number(value.as_f64().ok_or_else(wrong)?),
        PropertyKind::String | PropertyKind::Enum(_) | PropertyKind::Asset(_) => match value {
            Value::Null => Variant::String(String::new()),
            other => Variant::String(other.as_str().ok_or_else(wrong)?.to_string()),
        },
        PropertyKind::Vector3 => match numbers(value).as_deref() {
            Some([x, y, z]) => Variant::Vector3(Vector3::new(*x, *y, *z)),
            _ => return Err(wrong()),
        },
        PropertyKind::Color3 => match (value.as_str(), numbers(value).as_deref()) {
            (Some(hex), _) => Variant::Color3(Color3::from_hex(hex).ok_or_else(wrong)?),
            (None, Some([r, g, b])) => Variant::Color3(Color3::new(*r, *g, *b)),
            _ => return Err(wrong()),
        },
        PropertyKind::CFrame => match (numbers(value), value.get("position").and_then(numbers)) {
            (Some(components), _) if components.len() == 12 => Variant::CFrame(CFrame::from_array(components.try_into().map_err(|_| wrong())?)),
            (Some(position), _) if position.len() == 3 => Variant::CFrame(CFrame::new(Vector3::new(position[0], position[1], position[2]))),
            (_, Some(position)) if position.len() == 3 => {
                let degrees = value.get("rotation").and_then(numbers).unwrap_or_else(|| vec![0.0; 3]);
                let [rx, ry, rz] = [0, 1, 2].map(|axis| degrees.get(axis).copied().unwrap_or(0.0).to_radians());
                Variant::CFrame(CFrame::from_euler_angles_yxz(rx, ry, rz).with_position(Vector3::new(position[0], position[1], position[2])))
            }
            _ => return Err(wrong()),
        },
        PropertyKind::Vector2 => match numbers(value).as_deref() {
            Some([x, y]) => Variant::Vector2(shade_core::datatypes::Vector2::new(*x, *y)),
            _ => return Err(wrong()),
        },
        PropertyKind::UDim => match numbers(value).as_deref() {
            Some([scale, offset]) => Variant::UDim(shade_core::datatypes::UDim::new(*scale, *offset)),
            _ => return Err(wrong()),
        },
        PropertyKind::UDim2 => match numbers(value).as_deref() {
            Some([x_scale, x_offset, y_scale, y_offset]) => Variant::UDim2(shade_core::datatypes::UDim2::from_components(*x_scale, *x_offset, *y_scale, *y_offset)),
            _ => return Err(wrong()),
        },
        PropertyKind::Rect => match numbers(value).as_deref() {
            Some([min_x, min_y, max_x, max_y]) => Variant::Rect(shade_core::datatypes::Rect::from_components(*min_x, *min_y, *max_x, *max_y)),
            _ => return Err(wrong()),
        },
        PropertyKind::ColorSequence | PropertyKind::NumberSequence => {
            let rows: Vec<Vec<f32>> = value.as_array().ok_or_else(wrong)?.iter().map(|row| numbers(row).ok_or_else(wrong)).collect::<Result<_, _>>()?;
            if kind.type_name() == "ColorSequence" {
                let keypoints = rows
                    .iter()
                    .map(|row| match row.as_slice() {
                        [time, r, g, b] => Ok(shade_core::datatypes::ColorSequenceKeypoint { time: *time, value: Color3::new(*r, *g, *b) }),
                        _ => Err(wrong()),
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                Variant::ColorSequence(shade_core::datatypes::ColorSequence::from_keypoints(keypoints)?)
            } else {
                let keypoints = rows
                    .iter()
                    .map(|row| match row.as_slice() {
                        [time, value] => Ok(shade_core::datatypes::NumberSequenceKeypoint { time: *time, value: *value, envelope: 0.0 }),
                        [time, value, envelope] => Ok(shade_core::datatypes::NumberSequenceKeypoint { time: *time, value: *value, envelope: *envelope }),
                        _ => Err(wrong()),
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                Variant::NumberSequence(shade_core::datatypes::NumberSequence::from_keypoints(keypoints)?)
            }
        }
        PropertyKind::Instance(_) => match value {
            Value::Null => Variant::Instance(None),
            path => Variant::Instance(Some(roots.resolve(path)?)),
        },
        PropertyKind::Uuid => return Err(String::from("UUID properties are read-only")),
    })
}

fn tree(instance: &Instance, depth: usize, roots: &Roots) -> Value {
    let mut node = Map::new();
    node.insert(String::from("name"), json!(instance.name()));
    node.insert(String::from("className"), json!(instance.class_name()));
    node.insert(String::from("path"), json!(roots.path(instance)));
    let children = instance.children();
    if depth == 0 {
        if !children.is_empty() {
            node.insert(String::from("childCount"), json!(children.len()));
        }
    } else if !children.is_empty() {
        node.insert(String::from("children"), Value::Array(children.iter().map(|child| tree(child, depth - 1, roots)).collect()));
    }
    Value::Object(node)
}

fn properties(instance: &Instance, roots: &Roots) -> Value {
    let mut map = Map::new();
    for property in instance.class().all_properties() {
        map.insert(property.name.to_string(), variant_json(&(property.get)(instance), roots));
    }
    Value::Object(map)
}

fn set_property(context: &mut StudioContext, roots: &Roots, instance: &Instance, name: &str, value: &Value) -> Result<Value, String> {
    let property = instance.class().find_property(name).ok_or_else(|| format!("{} has no property {name}", instance.class_name()))?;
    if !instance.is_property_writable(property) {
        return Err(format!("{name} is read-only"));
    }
    let variant = json_variant(property.kind, value, roots)?;
    let previous = instance.get_property(property.name).map_err(|error| error.to_string())?;
    instance.set_property(property.name, variant).map_err(|error| error.to_string())?;
    let current = instance.get_property(property.name).map_err(|error| error.to_string())?;
    if current != previous {
        crate::ui::record(context, Edit::Property { instance: instance.clone(), property: property.name, from: previous, to: current.clone() });
        context.state.mark_dirty();
        if property.name == "DefaultPath" {
            context.state.relayout_scripts();
        }
    }
    Ok(variant_json(&current, roots))
}

pub fn write_sourcemap(context: &mut StudioContext, force: bool) -> Option<PathBuf> {
    use std::sync::atomic::Ordering;
    let root = context.state.project.root().to_path_buf();
    let path = root.join(shade_core::sourcemap::SOURCEMAP_FILE);
    let busy = context.state.sourcemap_busy.clone();
    if busy.swap(true, Ordering::AcqRel) {
        return force.then_some(path);
    }
    let trees = context.state.trees();
    let name = context.state.project.name().to_string();
    let last = context.state.sourcemap.clone();
    shade_core::tasks::spawn_blocking(move || {
        let map = shade_core::sourcemap::build(&name, &[&trees[0], &trees[1], &trees[2], &trees[3]]);
        let json = shade_core::sourcemap::to_json(&map);
        let changed = force || last.lock().map(|last| last.as_deref() != Some(json.as_str())).unwrap_or(true);
        if changed {
            if let Ok(mut last) = last.lock() {
                *last = Some(json.clone());
            }
            if let Err(error) = shade_core::sourcemap::write(&root, &json) {
                bevy::log::warn!("could not write the sourcemap: {error}");
            }
        }
        if let Err(error) = shade_core::sourcemap::clear_expose_types(&root) {
            bevy::log::warn!("could not remove the old Expose types: {error}");
        }
        busy.store(false, Ordering::Release);
    });
    force.then_some(path)
}

fn compile_json(context: &StudioContext) -> Value {
    let Some(job) = &context.state.compile_job else {
        return json!({ "running": false, "phase": "idle" });
    };
    let status = job.snapshot();
    json!({
        "running": status.phase.running(),
        "phase": status.phase.label().to_lowercase(),
        "detail": status.detail,
        "step": status.step,
        "steps": status.steps,
        "progress": status.progress.map(|(done, total)| json!([done, total])),
        "fraction": status.fraction(),
        "crate": status.crates,
        "elapsed": status.elapsed().as_secs_f32(),
        "warnings": status.warnings,
        "errors": status.errors,
        "message": status.message,
        "folders": status.folders,
    })
}

pub fn handle(context: &mut StudioContext, actions: &mut Vec<Action>, action: &str, args: &Value) -> Result<Value, String> {
    if context.state.reload.restarting() && !RESTART_SAFE.contains(&action) {
        return Err(String::from("Studio is restarting to reload extensions; send this to the new Studio once ping shows a new pid"));
    }
    let roots = Roots::of(context);
    match action {
        "ping" => Ok(json!({
            "studio": env!("CARGO_PKG_VERSION"),
            "project": context.state.project.name(),
            "root": context.state.project.root(),
            "scene": context.state.scene,
            "playing": context.state.is_playing(),
            "dirty": context.state.dirty,
            "pid": std::process::id(),
            "extensions": {
                "linked": crate::LINKED_EXTENSIONS.get().cloned().unwrap_or_default(),
                "fingerprint": crate::extension_reload::running_fingerprint(&context.state.project),
                "phase": context.state.reload.describe(),
            },
            "compile": compile_json(context),
            "file_sync": { "pending": context.state.file_sync.pending_targets() },
        })),
        "reload_extensions" => {
            let force = args.get("force").and_then(Value::as_bool).unwrap_or(false);
            let message = crate::extension_reload::request(context, force, false)?;
            Ok(json!({ "queued": "reload_extensions", "force": force, "message": message, "pid": std::process::id() }))
        }
        "help" => Ok(Value::Object(ACTIONS.iter().map(|(name, usage)| (name.to_string(), json!(usage))).collect())),
        "scenes" => Ok(json!({
            "scenes": context.state.assets.scenes,
            "current": context.state.scene,
            "start": context.state.project.start_scene(),
        })),
        "open_scene" => {
            let name = text(args, "name")?.to_string();
            if !context.state.assets.scenes.contains(&name) {
                return Err(format!("there is no scene named {name}"));
            }
            actions.push(Action::OpenScene(name.clone()));
            Ok(json!({ "queued": format!("open {name}") }))
        }
        "save" | "play" | "stop" | "undo" | "redo" => {
            actions.push(match action {
                "save" => Action::Save,
                "play" => Action::Play,
                "stop" => Action::Stop,
                "undo" => Action::Undo,
                _ => Action::Redo,
            });
            Ok(json!({ "queued": action }))
        }
        "tree" => {
            let root = roots.resolve(args.get("path").unwrap_or(&Value::Null))?;
            let depth = args.get("depth").and_then(Value::as_u64).map(|depth| depth as usize).unwrap_or(DEFAULT_DEPTH);
            Ok(tree(&root, depth, &roots))
        }
        "find" => {
            let under = roots.resolve(args.get("under").unwrap_or(&Value::Null))?;
            let name = args.get("name").and_then(Value::as_str);
            let class = args.get("className").and_then(Value::as_str);
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(200) as usize;
            let mut pool = under.descendants();
            if under == roots.scene {
                pool.extend(roots.shared.descendants());
                pool.extend(roots.server.iter().flat_map(Instance::descendants));
                if roots.custom != roots.scene {
                    pool.extend(roots.custom.descendants());
                }
            }
            Ok(Value::Array(
                pool.iter()
                    .filter(|instance| name.is_none_or(|name| instance.name() == name))
                    .filter(|instance| class.is_none_or(|class| instance.is_a(class)))
                    .take(limit)
                    .map(|instance| json!(roots.path(instance)))
                    .collect(),
            ))
        }
        "get" => {
            let instance = roots.resolve(args.get("path").unwrap_or(&Value::Null))?;
            match args.get("property").and_then(Value::as_str) {
                Some(property) => instance.get_property(property).map(|value| variant_json(&value, &roots)).map_err(|error| error.to_string()),
                None => Ok(properties(&instance, &roots)),
            }
        }
        "set" => {
            let instance = roots.resolve(args.get("path").unwrap_or(&Value::Null))?;
            let property = text(args, "property")?;
            set_property(context, &roots, &instance, property, args.get("value").unwrap_or(&Value::Null))
        }
        "create" => {
            let class_name = text(args, "className")?;
            let class = class_registry().get(class_name).ok_or_else(|| format!("unknown class {class_name}"))?;
            let parent = match args.get("parent") {
                Some(path) => roots.resolve(path)?,
                None => crate::ui::default_parent(&context.state, class).ok_or_else(|| format!("{class_name} needs a parent"))?,
            };
            if !class.accepts_parent(&parent) {
                return Err(format!("{class_name} must be inside a {}", class.required_parents().join(" or ")));
            }
            let instance = Instance::new(class_name).map_err(|error| error.to_string())?;
            if let Some(name) = args.get("name").and_then(Value::as_str) {
                instance.set_name(name).map_err(|error| error.to_string())?;
            }
            instance.set_parent(Some(&parent)).map_err(|error| error.to_string())?;
            if instance.is_a("BaseScript") {
                crate::ui::create_script_file(&mut context.state, &instance);
            }
            crate::ui::record(context, Edit::parent(&instance, None, None));
            if let Some(Value::Object(values)) = args.get("properties") {
                for (name, value) in values {
                    set_property(context, &roots, &instance, name, value)?;
                }
            }
            context.state.mark_dirty();
            Ok(json!(roots.path(&instance)))
        }
        "delete" => {
            let instance = roots.resolve(args.get("path").unwrap_or(&Value::Null))?;
            if instance.is_identity_locked() {
                return Err(shade_core::custom::service_locked_reason(&instance).unwrap_or_else(|| format!("{} cannot be deleted", instance.name())));
            }
            let parent = instance.parent();
            let index = instance.child_index();
            let path = roots.path(&instance);
            context.state.remember_script_tree(&instance);
            instance.set_parent(None).map_err(|error| error.to_string())?;
            context.state.detach_script_files(&instance);
            crate::ui::record(context, Edit::parent(&instance, parent, index));
            context.state.mark_dirty();
            Ok(json!({ "deleted": path }))
        }
        "rename" => {
            let instance = roots.resolve(args.get("path").unwrap_or(&Value::Null))?;
            let name = text(args, "name")?;
            set_property(context, &roots, &instance, "Name", &json!(name))?;
            if instance.is_a("BaseScript") || instance.descendants().iter().any(|descendant| descendant.is_a("BaseScript")) {
                context.state.relayout_scripts();
            }
            Ok(json!(roots.path(&instance)))
        }
        "move" => {
            let instance = roots.resolve(args.get("path").unwrap_or(&Value::Null))?;
            let parent = roots.resolve(args.get("parent").unwrap_or(&Value::Null))?;
            let previous = instance.parent();
            let index = instance.child_index();
            instance.set_parent(Some(&parent)).map_err(|error| error.to_string())?;
            crate::ui::record(context, Edit::parent(&instance, previous, index));
            context.state.mark_dirty();
            Ok(json!(roots.path(&instance)))
        }
        "select" => {
            let paths = args.get("paths").and_then(Value::as_array).ok_or("missing \"paths\"")?;
            let instances = paths.iter().map(|path| roots.resolve(path)).collect::<Result<Vec<_>, _>>()?;
            if let Some(last) = instances.last() {
                context.state.reveal = Some(last.clone());
            }
            context.state.select_many(instances, false);
            Ok(json!(context.state.selected_instances().iter().map(|instance| roots.path(instance)).collect::<Vec<_>>()))
        }
        "selection" => Ok(json!(context.state.selected_instances().iter().map(|instance| roots.path(instance)).collect::<Vec<_>>())),
        "output" => {
            let limit = args.get("limit").and_then(Value::as_u64).map(|limit| limit as usize).unwrap_or(DEFAULT_OUTPUT);
            let entries = context.output.snapshot();
            let start = entries.len().saturating_sub(limit);
            Ok(Value::Array(
                entries[start..]
                    .iter()
                    .map(|entry| {
                        let mut line = json!({
                            "level": format!("{:?}", entry.level),
                            "message": entry.text(),
                            "source": entry.source.as_deref().unwrap_or("Studio"),
                            "time": entry.time.duration_since(std::time::UNIX_EPOCH).map(|time| time.as_millis() as u64).unwrap_or_default(),
                        });
                        if let Some(location) = &entry.location {
                            line["location"] = json!(location.label());
                        }
                        line
                    })
                    .collect(),
            ))
        }
        "classes" => {
            let mut names: Vec<&str> = class_registry().all().iter().filter(|class| class.meta.creatable && !class.is_abstract).map(|class| class.name).collect();
            names.sort_unstable();
            Ok(json!(names))
        }
        "sourcemap" => {
            let path = write_sourcemap(context, true);
            Ok(json!({ "path": path }))
        }
        "open_window" => match args.get("name").and_then(Value::as_str) {
            Some("collision_groups") => {
                context.state.collision_groups_open = true;
                Ok(json!({ "opened": "collision_groups" }))
            }
            Some("settings") => {
                use crate::state::SettingsTab;
                let tab = match args.get("tab").and_then(Value::as_str) {
                    None => None,
                    Some("studio") => Some(SettingsTab::Studio),
                    Some("appearance") => Some(SettingsTab::Appearance),
                    Some("project") => Some(SettingsTab::Project),
                    Some("compile") => Some(SettingsTab::Compile),
                    Some("environment") => Some(SettingsTab::Environment),
                    Some("plugins") => Some(SettingsTab::Plugins),
                    Some(other) => return Err(format!("unknown settings tab {other:?}")),
                };
                context.state.open_settings();
                if let Some(tab) = tab {
                    context.state.settings.tab = tab;
                }
                Ok(json!({ "opened": "settings" }))
            }
            Some("support") => {
                context.state.settings.support = true;
                Ok(json!({ "opened": "support" }))
            }
            Some("packages") => {
                let state = &mut *context.state;
                state.packages.open_window(&context.settings, &state.project);
                Ok(json!({ "opened": "packages" }))
            }
            other => Err(format!("unknown window {other:?}")),
        },
        "screenshot" => {
            let path = args.get("path").and_then(Value::as_str).filter(|path| !path.trim().is_empty()).ok_or("screenshot needs a path")?;
            let viewport = args.get("viewport").and_then(Value::as_bool).unwrap_or(false);
            context.state.screenshot_request = Some((std::path::PathBuf::from(path), viewport));
            Ok(json!({ "queued": path, "viewport": viewport }))
        }
        "compile" => {
            if context.state.compiling {
                return Err(String::from("a compile is already running"));
            }
            if context.state.is_playing() {
                return Err(String::from("stop playing before compiling"));
            }
            crate::ui::start_compile(context, None);
            Ok(json!({ "queued": "compile" }))
        }
        "compile_cancel" => {
            if crate::ui::cancel_compile(context) {
                Ok(json!({ "cancelling": true }))
            } else {
                Err(String::from("no compile is running"))
            }
        }
        "import_model" => {
            let file = args.get("file").and_then(Value::as_str).filter(|file| !file.trim().is_empty()).ok_or("import_model needs a file")?;
            if context.state.is_playing() {
                return Err(String::from("stop playing before importing"));
            }
            let sender = context.state.emitter();
            let project = context.state.project.clone();
            let path = std::path::PathBuf::from(file);
            std::thread::spawn(move || {
                let _ = sender.send(crate::state::StudioEvent::RobloxImported(crate::roblox_studio::import_file(&project, &path)));
            });
            Ok(json!({ "queued": file }))
        }
        "export_model" => {
            let file = args.get("file").and_then(Value::as_str).filter(|file| !file.trim().is_empty()).ok_or("export_model needs a file")?;
            let paths = args.get("paths").and_then(Value::as_array).ok_or("missing \"paths\"")?;
            let instances = paths.iter().map(|path| roots.resolve(path)).collect::<Result<Vec<_>, _>>()?;
            if instances.iter().any(|instance| instance.is_service() || instance.is_data_model()) {
                return Err(String::from("services can't be exported"));
            }
            let sender = context.state.emitter();
            let project = context.state.project.clone();
            let path = std::path::PathBuf::from(file);
            std::thread::spawn(move || {
                let _ = sender.send(crate::state::StudioEvent::RobloxExported(crate::roblox_studio::export_file(&project, &instances, &path)));
            });
            Ok(json!({ "queued": file }))
        }
        "export_sar" => {
            let file = args.get("file").and_then(Value::as_str).filter(|file| !file.trim().is_empty()).ok_or("export_sar needs a file")?;
            let path = args.get("path").ok_or("missing \"path\"")?;
            let folder = roots.resolve(path)?;
            if folder.class_name() != "SarFolder" {
                return Err(format!("{} is a {}, not a SarFolder", folder.full_name(), folder.class_name()));
            }
            let sender = context.state.emitter();
            let project = context.state.project.clone();
            let target = std::path::PathBuf::from(file);
            std::thread::spawn(move || {
                let _ = sender.send(crate::state::StudioEvent::RobloxExported(crate::sar_export::export_file(&project, &folder, &target)));
            });
            Ok(json!({ "queued": file }))
        }
        "run" => {
            let source = args.get("source").and_then(Value::as_str).filter(|source| !source.trim().is_empty()).ok_or("run needs a source string")?;
            let target = match args.get("target").and_then(Value::as_str) {
                Some(name) => crate::command_bar::CommandTarget::parse(name).ok_or_else(|| format!("unknown target {name}"))?,
                None => crate::command_bar::CommandTarget::Scene,
            };
            crate::command_bar::execute(context, target, source.trim());
            Ok(json!({ "ran": true, "dirty": context.state.dirty }))
        }
        other => Err(format!("unknown action {other}; try \"help\"")),
    }
}
