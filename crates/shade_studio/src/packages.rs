use std::path::{Path, PathBuf};

use bevy_egui::egui;
use crossbeam_channel::{Receiver, Sender, unbounded};
use serde_json::{Value, json};
use shade_core::project::Project;
use shade_update::packages::{self as manager, Diff, FetchedIndex, Installed, Origin, Package, PackageVersion, ProjectPackages, Removed, Source};
use tokio::sync::oneshot;

use crate::settings::StudioSettings;
use crate::ui::{Action, StudioContext};

pub const SHADE_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const TRUST_WARNING: &str = "Packages are Rust code that is compiled into your game and Studio. Only install packages you trust.";
const SOURCE_LABEL: &str = "Packages";
const INDEX_MAX_AGE: u64 = 600;

type Reply = oneshot::Sender<Result<Value, String>>;

#[derive(Clone, Debug)]
struct Request {
    package: Package,
    version: PackageVersion,
    overwrite: bool,
    from_ipc: bool,
}

enum Message {
    Refreshed { index: Result<FetchedIndex, String>, local: Result<ProjectPackages, String> },
    Local(Result<ProjectPackages, String>),
    Planned { request: Request, result: Result<Diff, String> },
    Progress(String),
    Installed { result: Result<Installed, String>, missing: Vec<String> },
    Removed { result: Result<Removed, String>, missing: Vec<String> },
}

enum Prompt {
    Trust { request: Request },
    Review { request: Request, diff: Diff, accept: bool },
    Remove { name: String, display: String, version: String },
}

struct Notice {
    text: String,
    error: bool,
    reload: bool,
}

enum Waiting {
    Install(Reply),
    Remove(Reply),
}

enum Pending {
    Install { name: String, version: Option<String>, overwrite: bool, prompt: bool, reply: Option<Reply> },
}

pub struct Packages {
    pub open: bool,
    tx: Sender<Message>,
    rx: Receiver<Message>,
    index: Option<FetchedIndex>,
    index_error: Option<String>,
    loading: bool,
    requested: bool,
    local: Option<ProjectPackages>,
    local_error: Option<String>,
    busy: Option<String>,
    search: String,
    tag: Option<String>,
    prompt: Option<Prompt>,
    notice: Option<Notice>,
    list_waiters: Vec<Reply>,
    waiting: Option<Waiting>,
    pending: Vec<Pending>,
    source: Option<(Source, Origin)>,
}

impl Default for Packages {
    fn default() -> Self {
        let (tx, rx) = unbounded();
        Self {
            open: false,
            tx,
            rx,
            index: None,
            index_error: None,
            loading: false,
            requested: false,
            local: None,
            local_error: None,
            busy: None,
            search: String::new(),
            tag: None,
            prompt: None,
            notice: None,
            list_waiters: Vec::new(),
            waiting: None,
            pending: Vec::new(),
            source: None,
        }
    }
}

pub fn cache_dir() -> Option<PathBuf> {
    crate::settings::config_directory().map(|directory| directory.join("packages"))
}

fn entry_state<'a>(local: Option<&'a ProjectPackages>, name: &str) -> (Option<&'a manager::LockedPackage>, Option<&'a manager::LocalState>) {
    let locked = local.and_then(|local| local.lock.packages.get(name));
    let state = local.and_then(|local| local.states.get(name));
    (locked, state)
}

fn describe_age(seconds: u64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|elapsed| elapsed.as_secs()).unwrap_or_default();
    crate::settings::describe_age(seconds.min(now))
}

impl Packages {
    pub fn busy(&self) -> bool {
        self.busy.is_some()
    }

    fn source(&mut self, settings: &StudioSettings) -> (Source, Origin) {
        let resolved = Source::resolve(&settings.packages_index);
        self.source = Some(resolved.clone());
        resolved
    }

    pub fn open_window(&mut self, settings: &StudioSettings, project: &Project) {
        self.open = true;
        if !self.requested || self.outdated() {
            self.refresh(settings, project);
        }
    }

    fn outdated(&self) -> bool {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|elapsed| elapsed.as_secs()).unwrap_or_default();
        self.index.as_ref().is_none_or(|fetched| now.saturating_sub(fetched.fetched_at) > INDEX_MAX_AGE)
    }

    pub fn refresh(&mut self, settings: &StudioSettings, project: &Project) {
        self.requested = true;
        if self.loading {
            return;
        }
        self.loading = true;
        let (source, _) = self.source(settings);
        let root = project.root().to_path_buf();
        let tx = self.tx.clone();
        shade_core::tasks::spawn_blocking(move || {
            let index = manager::fetch_index(&source, cache_dir().as_deref()).map_err(|error| error.to_string());
            let local = manager::scan(&root).map_err(|error| error.to_string());
            let _ = tx.send(Message::Refreshed { index, local });
        });
    }

    fn rescan(&self, project: &Project) {
        let root = project.root().to_path_buf();
        let tx = self.tx.clone();
        shade_core::tasks::spawn_blocking(move || {
            let _ = tx.send(Message::Local(manager::scan(&root).map_err(|error| error.to_string())));
        });
    }

    fn find(&self, name: &str, version: Option<&str>) -> Result<(Package, PackageVersion), String> {
        let index = self.index.as_ref().ok_or_else(|| self.index_error.clone().unwrap_or_else(|| String::from("the package index isn't loaded")))?;
        let package = index.index.find(name).ok_or_else(|| format!("there is no package named {name} in the index"))?;
        let chosen = match version {
            Some(version) => package.version(version).ok_or_else(|| format!("{name} has no version {version}"))?,
            None => package.latest_version().ok_or_else(|| format!("{name} has no latest version"))?,
        };
        Ok((package.clone(), chosen.clone()))
    }

    fn plan(&mut self, request: Request, project: &Project) {
        self.busy = Some(format!("Checking {}…", request.package.display_name));
        let root = project.root().to_path_buf();
        let tx = self.tx.clone();
        shade_core::tasks::spawn_blocking(move || {
            let result = manager::Lockfile::load(&root).map(|lock| manager::diff(&root, &lock, &request.package, &request.version)).map_err(|error| error.to_string());
            let _ = tx.send(Message::Planned { request, result });
        });
    }

    fn start_install(&mut self, request: Request, settings: &StudioSettings, project: &Project) {
        let (source, _) = self.source(settings);
        let engine = settings.engine_root();
        self.busy = Some(format!("Installing {} {}…", request.package.display_name, request.version.version));
        let project = project.clone();
        let tx = self.tx.clone();
        shade_core::tasks::spawn_blocking(move || {
            let root = project.root().to_path_buf();
            let progress_tx = tx.clone();
            let name = request.package.display_name.clone();
            let mut progress = move |done: usize, total: usize| {
                let _ = progress_tx.send(Message::Progress(format!("Downloading {name}: {done} of {total} files…")));
            };
            let result = manager::download(&source, &request.package, &request.version, cache_dir().as_deref(), &mut progress)
                .and_then(|files| {
                    let label = source.label();
                    let options = manager::InstallOptions { engine_root: Some(&engine), overwrite: request.overwrite, source: &label };
                    manager::install(&root, &request.package, &request.version, files, &options)
                })
                .map_err(|error| error.to_string());
            let missing = crate::compile::missing_extensions(&project);
            let _ = tx.send(Message::Installed { result, missing });
        });
    }

    fn start_remove(&mut self, name: String, project: &Project) {
        self.busy = Some(format!("Removing {name}…"));
        let project = project.clone();
        let tx = self.tx.clone();
        shade_core::tasks::spawn_blocking(move || {
            let result = manager::remove(project.root(), &name).map_err(|error| error.to_string());
            let missing = crate::compile::missing_extensions(&project);
            let _ = tx.send(Message::Removed { result, missing });
        });
    }

    fn begin_install(&mut self, package: Package, version: PackageVersion, settings: &StudioSettings, project: &Project) {
        let request = Request { package, version, overwrite: false, from_ipc: false };
        if settings.trusted_packages.iter().any(|name| name == &request.package.name) {
            self.plan(request, project);
        } else {
            self.prompt = Some(Prompt::Trust { request });
        }
    }

    fn list_json(&self) -> Value {
        let local = self.local.as_ref();
        let mut packages = Vec::new();
        if let Some(fetched) = &self.index {
            for package in &fetched.index.packages {
                let latest = package.latest_version();
                let (locked, state) = entry_state(local, &package.name);
                let incompatibility = latest.and_then(|version| version.incompatibility(SHADE_VERSION, manager::current_platform()));
                packages.push(json!({
                    "name": package.name,
                    "display_name": package.display_name,
                    "description": package.description,
                    "author": package.author,
                    "license": package.license,
                    "tags": package.tags,
                    "latest": package.latest,
                    "versions": package.versions.iter().map(|version| version.version.clone()).collect::<Vec<_>>(),
                    "min_shade": latest.map(|version| version.min_shade.clone()),
                    "platforms": latest.map(|version| version.platforms.clone()),
                    "installed": locked.map(|locked| locked.version.clone()),
                    "update": locked.is_some_and(|locked| shade_update::version::is_newer(&package.latest, &locked.version)),
                    "modified": state.map(|state| state.modified.clone()).unwrap_or_default(),
                    "missing": state.map(|state| state.missing.clone()).unwrap_or_default(),
                    "compatible": incompatibility.is_none(),
                    "incompatibility": incompatibility,
                    "folder": format!("extensions/{}", package.name),
                }));
            }
        }
        let indexed = |name: &str| self.index.as_ref().is_some_and(|fetched| fetched.index.find(name).is_some());
        let unindexed: Vec<Value> = local
            .map(|local| local.lock.packages.iter().filter(|(name, _)| !indexed(name)).map(|(name, locked)| json!({ "name": name, "installed": locked.version })).collect())
            .unwrap_or_default();
        let (source, origin) = self.source.clone().map(|(source, origin)| (source.label(), origin.describe())).unwrap_or_default();
        json!({
            "source": source,
            "origin": origin,
            "stale": self.index.as_ref().and_then(|fetched| fetched.stale.clone()),
            "error": self.index_error.clone().or_else(|| self.local_error.clone()),
            "shade": SHADE_VERSION,
            "packages": packages,
            "unindexed": unindexed,
        })
    }

    fn finish_waiter(&mut self, result: Result<Value, String>) {
        if let Some(Waiting::Install(reply) | Waiting::Remove(reply)) = self.waiting.take() {
            let _ = reply.send(result);
        }
    }
}

fn log(context: &StudioContext, error: bool, text: &str) {
    let output = context.output.with_source(SOURCE_LABEL);
    if error { output.error(text.to_string()) } else { output.info(text.to_string()) }
}

fn fail(context: &mut StudioContext, text: String) {
    log(context, true, &text);
    context.state.packages.notice = Some(Notice { text, error: true, reload: false });
}

fn installed_json(installed: &Installed, project: &Path) -> Value {
    let relative = |path: &Path| path.strip_prefix(project).map(|path| path.display().to_string().replace('\\', "/")).unwrap_or_else(|_| path.display().to_string());
    json!({
        "name": installed.name,
        "version": installed.version,
        "previous": installed.previous,
        "folder": relative(&installed.folder),
        "trashed": installed.trashed.as_deref().map(relative),
        "kept": installed.kept,
        "next": "run reload_extensions to build the package into Studio",
    })
}

pub fn tick(context: &mut StudioContext) {
    let messages: Vec<Message> = context.state.packages.rx.try_iter().collect();
    for message in messages {
        receive(context, message);
    }
    if !context.state.packages.loading && context.state.packages.busy.is_none() && !context.state.packages.pending.is_empty() {
        let pending = std::mem::take(&mut context.state.packages.pending);
        for item in pending {
            match item {
                Pending::Install { name, version, overwrite, prompt, reply } => install_request(context, &name, version.as_deref(), overwrite, prompt, reply),
            }
        }
    }
}

fn receive(context: &mut StudioContext, message: Message) {
    let project = context.state.project.clone();
    match message {
        Message::Refreshed { index, local } => {
            let packages = &mut context.state.packages;
            packages.loading = false;
            match index {
                Ok(fetched) => {
                    packages.index = Some(fetched);
                    packages.index_error = None;
                }
                Err(error) => packages.index_error = Some(error),
            }
            match local {
                Ok(local) => {
                    packages.local = Some(local);
                    packages.local_error = None;
                }
                Err(error) => packages.local_error = Some(error),
            }
            if let Some(error) = context.state.packages.index_error.clone() {
                log(context, true, &format!("Could not load the package index: {error}"));
            } else if let Some(stale) = context.state.packages.index.as_ref().and_then(|fetched| fetched.stale.clone()) {
                log(context, true, &format!("Could not refresh the package index ({stale}); showing the cached copy"));
            }
            let list = context.state.packages.list_json();
            for reply in std::mem::take(&mut context.state.packages.list_waiters) {
                let _ = reply.send(Ok(list.clone()));
            }
        }
        Message::Local(local) => match local {
            Ok(local) => {
                context.state.packages.local = Some(local);
                context.state.packages.local_error = None;
            }
            Err(error) => context.state.packages.local_error = Some(error),
        },
        Message::Progress(text) => {
            if context.state.packages.busy.is_some() {
                context.state.packages.busy = Some(text);
            }
        }
        Message::Planned { request, result } => {
            context.state.packages.busy = None;
            let diff = match result {
                Ok(diff) => diff,
                Err(error) => {
                    context.state.packages.finish_waiter(Err(error.clone()));
                    fail(context, error);
                    return;
                }
            };
            if request.from_ipc {
                if diff.needs_overwrite() && !request.overwrite {
                    let reason = if diff.unmanaged {
                        format!("extensions/{} exists and wasn't installed from the package index", diff.name)
                    } else {
                        format!("{} has local changes: {}", diff.name, diff.modified.join(", "))
                    };
                    context.state.packages.finish_waiter(Err(format!("{reason}; pass \"overwrite\": true to replace it (the old folder moves to .shade/trash/packages)")));
                    return;
                }
                let settings = context.settings.clone();
                context.state.packages.start_install(request, &settings, &project);
                return;
            }
            if diff.from.is_none() && !diff.unmanaged {
                let settings = context.settings.clone();
                context.state.packages.start_install(request, &settings, &project);
            } else {
                context.state.packages.prompt = Some(Prompt::Review { request, diff, accept: false });
            }
        }
        Message::Installed { result, missing } => {
            context.state.packages.busy = None;
            context.state.missing_extensions = missing;
            match result {
                Ok(installed) => {
                    let verb = match &installed.previous {
                        Some(previous) if previous == &installed.version => format!("Reinstalled {} {}", installed.name, installed.version),
                        Some(previous) => format!("Updated {} {previous} → {}", installed.name, installed.version),
                        None => format!("Installed {} {}", installed.name, installed.version),
                    };
                    let mut text = format!("{verb} into extensions/{}.", installed.name);
                    if let Some(trashed) = &installed.trashed {
                        text.push_str(&format!(" The previous folder is in {}.", trashed.display()));
                    }
                    if !installed.kept.is_empty() {
                        text.push_str(&format!(" Kept your files: {}.", installed.kept.join(", ")));
                    }
                    log(context, false, &text);
                    let reply = installed_json(&installed, project.root());
                    context.state.packages.finish_waiter(Ok(reply));
                    context.state.packages.notice = Some(Notice { text: format!("{text} Rebuild Studio to use it."), error: false, reload: true });
                    context.state.packages.rescan(&project);
                    context.state.refresh_assets();
                }
                Err(error) => {
                    context.state.packages.finish_waiter(Err(error.clone()));
                    context.state.packages.rescan(&project);
                    fail(context, format!("Package install failed: {error}"));
                }
            }
        }
        Message::Removed { result, missing } => {
            context.state.packages.busy = None;
            context.state.missing_extensions = missing;
            match result {
                Ok(removed) => {
                    let place = removed.trashed.as_ref().map(|path| format!(" (moved to {})", path.display())).unwrap_or_default();
                    let text = format!("Removed {} {}{place}.", removed.name, removed.version);
                    log(context, false, &text);
                    context.state.packages.finish_waiter(Ok(json!({
                        "name": removed.name,
                        "version": removed.version,
                        "trashed": removed.trashed,
                        "next": "run reload_extensions to rebuild Studio without it",
                    })));
                    context.state.packages.notice = Some(Notice { text: format!("{text} Rebuild Studio to unload it."), error: false, reload: true });
                    context.state.packages.rescan(&project);
                    context.state.refresh_assets();
                }
                Err(error) => {
                    context.state.packages.finish_waiter(Err(error.clone()));
                    fail(context, format!("Package removal failed: {error}"));
                }
            }
        }
    }
}

fn install_request(context: &mut StudioContext, name: &str, version: Option<&str>, overwrite: bool, prompt: bool, reply: Option<Reply>) {
    let answer = |reply: Option<Reply>, result: Result<Value, String>| {
        if let Some(reply) = reply {
            let _ = reply.send(result);
        }
    };
    let found = context.state.packages.find(name, version);
    let (package, version) = match found {
        Ok(found) => found,
        Err(error) => return answer(reply, Err(error)),
    };
    if let Some(reason) = version.incompatibility(SHADE_VERSION, manager::current_platform()) {
        return answer(reply, Err(format!("{} {} {reason}", package.name, version.version)));
    }
    if context.state.packages.busy() || context.state.packages.prompt.is_some() {
        return answer(reply, Err(String::from("another package operation is running")));
    }
    let settings = context.settings.clone();
    let project = context.state.project.clone();
    if prompt {
        context.state.packages.open_window(&settings, &project);
        context.state.packages.begin_install(package, version, &settings, &project);
        return answer(reply, Ok(json!({ "prompted": name })));
    }
    if let Some(reply) = reply {
        context.state.packages.waiting = Some(Waiting::Install(reply));
    }
    context.state.packages.plan(Request { package, version, overwrite, from_ipc: true }, &project);
}

pub fn ipc(context: &mut StudioContext, action: &str, args: &Value, reply: Reply) {
    let settings = context.settings.clone();
    let project = context.state.project.clone();
    let text = |key: &str| args.get(key).and_then(Value::as_str).map(str::trim).filter(|value| !value.is_empty()).map(str::to_string);
    match action {
        "packages_list" => {
            let refresh = args.get("refresh").and_then(Value::as_bool).unwrap_or(false);
            if context.state.packages.index.is_some() && !refresh && !context.state.packages.loading {
                let _ = reply.send(Ok(context.state.packages.list_json()));
                return;
            }
            context.state.packages.list_waiters.push(reply);
            if !context.state.packages.loading {
                context.state.packages.refresh(&settings, &project);
            }
        }
        "packages_install" => {
            let Some(name) = text("name") else {
                let _ = reply.send(Err(String::from("packages_install needs a name")));
                return;
            };
            let version = text("version");
            let overwrite = args.get("overwrite").and_then(Value::as_bool).unwrap_or(false);
            let prompt = args.get("prompt").and_then(Value::as_bool).unwrap_or(false);
            if context.state.packages.outdated() || context.state.packages.loading {
                context.state.packages.pending.push(Pending::Install { name, version, overwrite, prompt, reply: Some(reply) });
                if !context.state.packages.loading {
                    context.state.packages.refresh(&settings, &project);
                }
                return;
            }
            install_request(context, &name, version.as_deref(), overwrite, prompt, Some(reply));
        }
        "packages_remove" => {
            let Some(name) = text("name") else {
                let _ = reply.send(Err(String::from("packages_remove needs a name")));
                return;
            };
            if context.state.packages.busy() {
                let _ = reply.send(Err(String::from("another package operation is running")));
                return;
            }
            context.state.packages.waiting = Some(Waiting::Remove(reply));
            context.state.packages.start_remove(name, &project);
        }
        other => {
            let _ = reply.send(Err(format!("unknown action {other}; try \"help\"")));
        }
    }
}

fn status_line(ui: &mut egui::Ui, package: &Package, latest: Option<&PackageVersion>, local: Option<&ProjectPackages>) {
    let (locked, state) = entry_state(local, &package.name);
    let palette = crate::appearance::palette(ui.ctx());
    let (green, amber, red) = (palette.success, palette.warning, palette.error);
    if let Some(reason) = latest.and_then(|version| version.incompatibility(SHADE_VERSION, manager::current_platform())) {
        ui.colored_label(red, format!("Not compatible: {reason}"));
    }
    let Some(locked) = locked else {
        return;
    };
    if shade_update::version::is_newer(&package.latest, &locked.version) {
        ui.colored_label(amber, format!("Update available: {} → {}", locked.version, package.latest));
    } else {
        ui.colored_label(green, format!("Installed {}", locked.version));
    }
    if let Some(state) = state {
        if !state.present {
            ui.colored_label(red, format!("extensions/{} is missing", package.name));
        } else if !state.modified.is_empty() || !state.missing.is_empty() {
            let mut parts = Vec::new();
            if !state.modified.is_empty() {
                parts.push(format!("{} modified", state.modified.len()));
            }
            if !state.missing.is_empty() {
                parts.push(format!("{} missing", state.missing.len()));
            }
            ui.colored_label(amber, format!("Local changes: {}", parts.join(", "))).on_hover_text(state.modified.iter().chain(&state.missing).cloned().collect::<Vec<_>>().join("\n"));
        }
    }
}

fn package_card(ui: &mut egui::Ui, packages: &Packages, package: &Package, clicked: &mut Option<(String, &'static str)>) {
    let latest = package.latest_version();
    let local = packages.local.as_ref();
    let (locked, state) = entry_state(local, &package.name);
    egui::Frame::group(ui.style()).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(&package.display_name).strong().size(15.0));
            ui.label(egui::RichText::new(format!("v{}", package.latest)).weak());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let idle = !packages.busy();
                let compatible = latest.is_some_and(|version| version.incompatibility(SHADE_VERSION, manager::current_platform()).is_none());
                match locked {
                    Some(locked) => {
                        if ui.add_enabled(idle, egui::Button::new("Remove")).on_hover_text("Move the package folder to .shade/trash/packages").clicked() {
                            *clicked = Some((package.name.clone(), "remove"));
                        }
                        let newer = shade_update::version::is_newer(&package.latest, &locked.version);
                        let dirty = state.is_some_and(|state| !state.clean());
                        if newer && ui.add_enabled(idle && compatible, egui::Button::new("Update")).clicked() {
                            *clicked = Some((package.name.clone(), "install"));
                        } else if !newer && dirty && ui.add_enabled(idle && compatible, egui::Button::new("Reinstall")).on_hover_text("Restore the package's files").clicked() {
                            *clicked = Some((package.name.clone(), "install"));
                        }
                    }
                    None => {
                        if ui.add_enabled(idle && compatible, egui::Button::new("Install")).clicked() {
                            *clicked = Some((package.name.clone(), "install"));
                        }
                    }
                }
            });
        });
        let mut byline = Vec::new();
        if !package.author.is_empty() {
            byline.push(format!("by {}", package.author));
        }
        if !package.license.is_empty() {
            byline.push(package.license.clone());
        }
        byline.push(package.name.clone());
        ui.label(egui::RichText::new(byline.join(" · ")).weak().small());
        if !package.description.is_empty() {
            ui.label(&package.description);
        }
        ui.horizontal_wrapped(|ui| {
            for tag in &package.tags {
                if ui.small_button(format!("#{tag}")).on_hover_text("Show packages with this tag").clicked() {
                    *clicked = Some((tag.clone(), "tag"));
                }
            }
            if let Some(version) = latest {
                ui.label(egui::RichText::new(format!("{} files · {}", version.files.len(), shade_update::format_size(version.total_size()))).weak().small());
            }
        });
        status_line(ui, package, latest, local);
    });
}

fn prompt_modal(ctx: &egui::Context, context: &mut StudioContext) {
    let Some(prompt) = context.state.packages.prompt.as_mut() else {
        return;
    };
    enum Choice {
        None,
        Cancel,
        Trust,
        Review,
        Remove(String),
    }
    let mut choice = Choice::None;
    let response = egui::Modal::new(egui::Id::new("packages_prompt")).show(ctx, |ui| {
        ui.set_max_width(460.0);
        match prompt {
            Prompt::Trust { request } => {
                ui.heading(format!("Install {}?", request.package.display_name));
                ui.add_space(4.0);
                egui::Frame::new().fill(crate::appearance::palette(ui.ctx()).warning.gamma_multiply(0.16)).corner_radius(6.0).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                    ui.label(egui::RichText::new(TRUST_WARNING).strong());
                });
                ui.add_space(6.0);
                egui::Grid::new("packages_trust").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
                    ui.weak("Package");
                    ui.label(format!("{} {}", request.package.name, request.version.version));
                    ui.end_row();
                    ui.weak("Author");
                    ui.label(if request.package.author.is_empty() { "unknown" } else { &request.package.author });
                    ui.end_row();
                    ui.weak("Crate");
                    ui.label(&request.package.crate_name);
                    ui.end_row();
                    ui.weak("Files");
                    ui.label(format!("{} ({})", request.version.files.len(), shade_update::format_size(request.version.total_size())));
                    ui.end_row();
                    ui.weak("Goes to");
                    ui.label(format!("extensions/{}", request.package.name));
                    ui.end_row();
                });
                ui.add_space(4.0);
                ui.weak("Every file is checked against the index's SHA-256 before anything is written. You are asked once per package.");
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Install").clicked() {
                        choice = Choice::Trust;
                    }
                    if ui.button("Cancel").clicked() {
                        choice = Choice::Cancel;
                    }
                });
            }
            Prompt::Review { request, diff, accept } => {
                let title = match &diff.from {
                    Some(from) if from == &diff.to => format!("Reinstall {} {}?", request.package.display_name, diff.to),
                    Some(from) => format!("Update {} {from} → {}?", request.package.display_name, diff.to),
                    None => format!("Install {} {}?", request.package.display_name, diff.to),
                };
                ui.heading(title);
                ui.label(diff.summary());
                let list = |ui: &mut egui::Ui, label: &str, files: &[String]| {
                    if !files.is_empty() {
                        ui.collapsing(format!("{label} ({})", files.len()), |ui| {
                            for file in files {
                                ui.monospace(file);
                            }
                        });
                    }
                };
                list(ui, "Changed", &diff.changed);
                if diff.from.is_some() {
                    list(ui, "Added", &diff.added);
                }
                list(ui, "Removed", &diff.removed);
                list(ui, "Missing locally", &diff.missing);
                if diff.unmanaged {
                    ui.colored_label(crate::appearance::palette(ui.ctx()).warning, format!("extensions/{} already exists and wasn't installed from the package index. It moves to .shade/trash/packages.", diff.name));
                }
                if !diff.modified.is_empty() {
                    ui.colored_label(crate::appearance::palette(ui.ctx()).warning, "You changed these package files. Installing replaces them; the old folder moves to .shade/trash/packages.");
                    for file in &diff.modified {
                        ui.monospace(file);
                    }
                }
                if diff.needs_overwrite() {
                    ui.checkbox(accept, "Replace my changes");
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let label = if diff.from.is_some() { "Update" } else { "Install" };
                    if ui.add_enabled(!diff.needs_overwrite() || *accept, egui::Button::new(label)).clicked() {
                        choice = Choice::Review;
                    }
                    if ui.button("Cancel").clicked() {
                        choice = Choice::Cancel;
                    }
                });
            }
            Prompt::Remove { name, display, version } => {
                ui.heading(format!("Remove {display}?"));
                ui.label(format!("extensions/{name} ({version}) moves to .shade/trash/packages and leaves extensions/packages.lock.json. Rebuild Studio afterwards to unload it."));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Remove").clicked() {
                        choice = Choice::Remove(name.clone());
                    }
                    if ui.button("Cancel").clicked() {
                        choice = Choice::Cancel;
                    }
                });
            }
        }
    });
    if matches!(choice, Choice::None) && response.should_close() {
        choice = Choice::Cancel;
    }
    let settings = context.settings.clone();
    let project = context.state.project.clone();
    match choice {
        Choice::None => {}
        Choice::Cancel => context.state.packages.prompt = None,
        Choice::Trust => {
            if let Some(Prompt::Trust { request }) = context.state.packages.prompt.take() {
                if !context.settings.trusted_packages.contains(&request.package.name) {
                    context.settings.trusted_packages.push(request.package.name.clone());
                }
                context.state.packages.plan(request, &project);
            }
        }
        Choice::Review => {
            if let Some(Prompt::Review { mut request, diff, .. }) = context.state.packages.prompt.take() {
                request.overwrite = diff.needs_overwrite();
                context.state.packages.start_install(request, &settings, &project);
            }
        }
        Choice::Remove(name) => {
            context.state.packages.prompt = None;
            context.state.packages.start_remove(name, &project);
        }
    }
}

pub fn window(ctx: &egui::Context, context: &mut StudioContext, actions: &mut Vec<Action>) {
    if !context.state.packages.open {
        return;
    }
    let settings = context.settings.clone();
    let project = context.state.project.clone();
    let mut open = true;
    let mut clicked: Option<(String, &'static str)> = None;
    let mut refresh = false;
    let mut reload = false;
    let mut dismiss = false;
    let playing = context.state.is_playing();
    let reload_busy = context.state.reload.busy();
    let packages = &mut context.state.packages;
    let window = egui::Window::new("Packages").id(egui::Id::new("packages_window")).open(&mut open).default_size([620.0, 480.0]);
    window.pivot(egui::Align2::CENTER_CENTER).default_pos(ctx.viewport_rect().center()).resizable(true).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut packages.search).hint_text("Search packages").desired_width(240.0));
            let tags = packages.index.as_ref().map(|fetched| fetched.index.tags()).unwrap_or_default();
            let selected = packages.tag.clone().map(|tag| format!("#{tag}")).unwrap_or_else(|| String::from("All tags"));
            egui::ComboBox::from_id_salt("packages_tag").selected_text(selected).show_ui(ui, |ui| {
                ui.selectable_value(&mut packages.tag, None, "All tags");
                for tag in tags {
                    ui.selectable_value(&mut packages.tag, Some(tag.clone()), format!("#{tag}"));
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if packages.loading {
                    ui.spinner();
                } else if ui.button("Refresh").on_hover_text("Download the package index again").clicked() {
                    refresh = true;
                }
            });
        });
        if let Some(error) = &packages.index_error {
            ui.colored_label(crate::appearance::palette(ui.ctx()).error, format!("Could not load the package index: {error}"));
        }
        if let Some(stale) = packages.index.as_ref().and_then(|fetched| fetched.stale.as_ref().map(|stale| (stale, fetched.fetched_at))) {
            ui.colored_label(crate::appearance::palette(ui.ctx()).warning, format!("Offline: showing the index cached {} ({})", describe_age(stale.1), stale.0));
        }
        if let Some(error) = &packages.local_error {
            ui.colored_label(crate::appearance::palette(ui.ctx()).error, error);
        }
        if let Some(notice) = &packages.notice {
            let palette = crate::appearance::palette(ui.ctx());
            let fill = if notice.error { palette.error } else { palette.success }.gamma_multiply(0.16);
            egui::Frame::new().fill(fill).corner_radius(6.0).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(&notice.text);
                ui.horizontal(|ui| {
                    if notice.reload {
                        let hint = if playing { "Stop Play first" } else { "Rebuild Studio with the crates in extensions/ and restart into it, keeping unsaved changes" };
                        if ui.add_enabled(!playing && !reload_busy, egui::Button::new("Rebuild and Reload Extensions")).on_hover_text(hint).clicked() {
                            reload = true;
                        }
                    }
                    if ui.button("Dismiss").clicked() {
                        dismiss = true;
                    }
                });
            });
        }
        if let Some(busy) = &packages.busy {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(busy);
            });
        }
        ui.add_space(4.0);
        egui::ScrollArea::vertical().auto_shrink([false, true]).max_height((ui.available_height() - 28.0).max(160.0)).show(ui, |ui| {
            let Some(fetched) = &packages.index else {
                if packages.loading {
                    ui.label("Loading the package index…");
                }
                return;
            };
            let visible: Vec<&Package> = fetched.index.packages.iter().filter(|package| package.matches(&packages.search, packages.tag.as_deref())).collect();
            if visible.is_empty() {
                ui.weak(if fetched.index.packages.is_empty() { "The index has no packages yet." } else { "No package matches the search." });
            }
            for package in visible {
                package_card(ui, packages, package, &mut clicked);
                ui.add_space(4.0);
            }
            let unindexed: Vec<(String, String)> = packages
                .local
                .as_ref()
                .map(|local| local.lock.packages.iter().filter(|(name, _)| fetched.index.find(name).is_none()).map(|(name, locked)| (name.clone(), locked.version.clone())).collect())
                .unwrap_or_default();
            if !unindexed.is_empty() {
                ui.separator();
                ui.weak("Installed, but not in this index:");
                for (name, version) in unindexed {
                    ui.horizontal(|ui| {
                        ui.label(format!("{name} {version}"));
                        if ui.add_enabled(!packages.busy(), egui::Button::new("Remove")).clicked() {
                            clicked = Some((name.clone(), "remove"));
                        }
                    });
                }
            }
        });
        ui.separator();
        let (label, origin) = packages.source.clone().map(|(source, origin)| (source.label(), origin.describe())).unwrap_or_default();
        ui.label(egui::RichText::new(format!("Index: {label} ({origin}) · Shade {SHADE_VERSION} · installs are recorded in extensions/{}", manager::LOCK_FILE)).weak().small());
    });
    if !open {
        context.state.packages.open = false;
    }
    if dismiss {
        context.state.packages.notice = None;
    }
    if reload {
        context.state.packages.notice = None;
        actions.push(Action::ReloadExtensions { force: false });
    }
    if refresh {
        context.state.packages.refresh(&settings, &project);
    }
    if let Some((name, what)) = clicked {
        match what {
            "tag" => context.state.packages.tag = Some(name),
            "remove" => {
                let display = context.state.packages.index.as_ref().and_then(|fetched| fetched.index.find(&name)).map(|package| package.display_name.clone()).unwrap_or_else(|| name.clone());
                let version = context.state.packages.local.as_ref().and_then(|local| local.lock.packages.get(&name)).map(|locked| locked.version.clone()).unwrap_or_default();
                context.state.packages.prompt = Some(Prompt::Remove { name, display, version });
            }
            _ => match context.state.packages.find(&name, None) {
                Ok((package, version)) => context.state.packages.begin_install(package, version, &settings, &project),
                Err(error) => fail(context, error),
            },
        }
    }
    prompt_modal(ctx, context);
}
