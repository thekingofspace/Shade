use std::collections::{HashMap, HashSet};
use std::ffi::CStr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};
use mlua::{Error, Function, Lua, MultiValue, Value, VmState};

use super::RuntimeShared;
use super::messaging_api::{Plain, to_lua, to_plain};
use crate::instance::Instance;
use crate::output::{OutputLevel, OutputLocation, OutputSink};

const ENGINE_GLOBALS: &[&str] = &[
    "game", "workspace", "script", "plugin", "require", "Instance", "Enum", "Vector3", "Vector2", "CFrame", "Color3", "UDim", "UDim2", "Rect",
    "ColorSequence", "NumberSequence", "TweenInfo", "RaycastParams", "OverlapParams",
];

const RUN_LIMIT: Duration = Duration::from_secs(10);
const MAX_WAIT: f64 = 10.0;

pub struct Template {
    pub id: u64,
    pub topic: String,
    pub chunk: String,
    pub values: Vec<(String, Plain)>,
    pub root: PathBuf,
    pub output: OutputSink,
}

#[derive(PartialEq)]
enum Declared {
    Value(Plain, Option<usize>),
    Module(String),
    Messaging,
    Function(usize),
}

struct Builder<'a> {
    lua: &'a Lua,
    runtime: &'a RuntimeShared,
    declared: HashMap<String, Declared>,
    order: Vec<String>,
    values: Vec<(String, Plain)>,
    modules: Vec<(String, String)>,
    messaging: Vec<String>,
    functions: Vec<(String, String)>,
    visited: HashSet<usize>,
    main: usize,
    main_name: Option<String>,
}

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

#[derive(Clone, Copy, PartialEq)]
enum Token<'a> {
    Word(&'a str),
    Symbol(u8),
    Text,
}

fn long_bracket(bytes: &[u8], at: usize) -> Option<usize> {
    if bytes.get(at) != Some(&b'[') {
        return None;
    }
    let mut level = 0;
    while bytes.get(at + 1 + level) == Some(&b'=') {
        level += 1;
    }
    (bytes.get(at + 1 + level) == Some(&b'[')).then_some(level)
}

fn skip_long(bytes: &[u8], from: usize, level: usize) -> usize {
    let mut index = from;
    while index < bytes.len() {
        if bytes[index] == b']' {
            let mut count = 0;
            while bytes.get(index + 1 + count) == Some(&b'=') {
                count += 1;
            }
            if count == level && bytes.get(index + 1 + count) == Some(&b']') {
                return index + count + 2;
            }
        }
        index += 1;
    }
    bytes.len()
}

fn skip_quoted(bytes: &[u8], from: usize, quote: u8) -> usize {
    let mut index = from;
    let mut braces = 0usize;
    while index < bytes.len() {
        match bytes[index] {
            b'\\' => index += 1,
            b'{' if quote == b'`' => braces += 1,
            b'}' if quote == b'`' && braces > 0 => braces -= 1,
            byte if byte == quote && braces == 0 => return index + 1,
            b'\n' if quote != b'`' => return index,
            _ => {}
        }
        index += 1;
    }
    bytes.len()
}

fn tokens(source: &str, from: usize) -> Vec<(Token<'_>, usize, usize)> {
    let bytes = source.as_bytes();
    let mut list = Vec::new();
    let mut index = from;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte.is_ascii_whitespace() {
            index += 1;
        } else if byte == b'-' && bytes.get(index + 1) == Some(&b'-') {
            index = match long_bracket(bytes, index + 2) {
                Some(level) => skip_long(bytes, index + 4 + level, level),
                None => bytes[index..].iter().position(|&b| b == b'\n').map_or(bytes.len(), |offset| index + offset),
            };
        } else if let Some(level) = long_bracket(bytes, index) {
            let end = skip_long(bytes, index + 2 + level, level);
            list.push((Token::Text, index, end));
            index = end;
        } else if matches!(byte, b'"' | b'\'' | b'`') {
            let end = skip_quoted(bytes, index + 1, byte);
            list.push((Token::Text, index, end));
            index = end;
        } else if is_word(byte) {
            let mut end = index;
            while end < bytes.len() && (is_word(bytes[end]) || (byte.is_ascii_digit() && bytes[end] == b'.')) {
                end += 1;
            }
            list.push((Token::Word(&source[index..end]), index, end));
            index = end;
        } else if byte == b'.' && bytes.get(index + 1) == Some(&b'.') && bytes.get(index + 2) == Some(&b'.') {
            list.push((Token::Word("..."), index, index + 3));
            index += 3;
        } else {
            list.push((Token::Symbol(byte), index, index + 1));
            index += 1;
        }
    }
    list
}

fn starts_expression(previous: Option<Token>) -> bool {
    match previous {
        Some(Token::Symbol(symbol)) => b"=(,[{+-*/%^<>#~.:".contains(&symbol),
        Some(Token::Word(word)) => matches!(word, "return" | "and" | "or" | "not" | "in" | "until" | "while" | "elseif"),
        _ => false,
    }
}

fn block_end(list: &[(Token, usize, usize)], start: usize) -> Option<usize> {
    let mut depth = 0usize;
    for index in start..list.len() {
        let previous = index.checked_sub(1).map(|at| list[at].0);
        match list[index].0 {
            Token::Word("function" | "do" | "repeat") => depth += 1,
            Token::Word("if") if !starts_expression(previous) => depth += 1,
            Token::Word("end" | "until") => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(list[index].2);
                }
            }
            _ => {}
        }
    }
    None
}

fn engine_global<'a>(text: &'a str, names: &[String]) -> Option<&'a str> {
    let list = tokens(text, 0);
    list.iter().enumerate().find_map(|(index, (token, _, _))| {
        let Token::Word(word) = token else {
            return None;
        };
        if !ENGINE_GLOBALS.contains(word) || names.iter().any(|name| name == word) {
            return None;
        }
        let field = index.checked_sub(1).is_some_and(|at| matches!(list[at].0, Token::Symbol(b'.' | b':')));
        let key = matches!(list.get(index + 1).map(|entry| entry.0), Some(Token::Symbol(b'='))) && !matches!(list.get(index + 2).map(|entry| entry.0), Some(Token::Symbol(b'=')));
        (!field && !key).then_some(*word)
    })
}

struct Shape {
    params: usize,
    vararg: bool,
}

fn header(text: &str) -> Result<(String, Shape), String> {
    let rest = text.strip_prefix("function").ok_or("expected a function")?;
    let open = rest.find('(').ok_or("could not find the function's parameters")?;
    let name = rest[..open].trim();
    let (name, generics) = match name.find('<') {
        Some(at) => (name[..at].trim(), &name[at..]),
        None => (name, ""),
    };
    let method = name.contains(':');
    let body = &rest[open + 1..];
    let mut depth = 0i32;
    let mut close = body.len();
    let mut previous = 0u8;
    for (at, byte) in body.bytes().enumerate() {
        let arrow = byte == b'>' && previous == b'-';
        previous = byte;
        match byte {
            _ if arrow => {}
            b'(' | b'{' | b'[' | b'<' => depth += 1,
            b')' if depth == 0 => {
                close = at;
                break;
            }
            b')' | b'}' | b']' | b'>' => depth -= 1,
            _ => {}
        }
    }
    let list = &body[..close];
    let mut params = usize::from(method);
    let mut vararg = false;
    let mut depth = 0i32;
    let mut segment = String::new();
    let mut previous = 0u8;
    for byte in list.bytes().chain(std::iter::once(b',')) {
        let arrow = byte == b'>' && previous == b'-';
        previous = byte;
        match byte {
            _ if arrow => {}
            b'(' | b'{' | b'[' | b'<' => depth += 1,
            b')' | b'}' | b']' | b'>' => depth -= 1,
            b',' if depth == 0 => {
                let trimmed = segment.trim();
                if trimmed.starts_with("...") {
                    vararg = true;
                } else if !trimmed.is_empty() {
                    params += 1;
                }
                segment.clear();
                continue;
            }
            _ => {}
        }
        segment.push(byte as char);
    }
    let separator = if !method { "" } else if body.trim_start().starts_with(')') { "self" } else { "self, " };
    Ok((format!("function{generics}({separator}{body}"), Shape { params, vararg }))
}

pub fn extract_function(source: &str, line: usize, params: usize, vararg: bool, names: &[String]) -> Result<String, String> {
    let offset = source.split_inclusive('\n').take(line.saturating_sub(1)).map(str::len).sum::<usize>();
    if line == 0 || offset >= source.len() {
        return Err(String::from("the function's line is not in the script source"));
    }
    let line_end = source[offset..].find('\n').map_or(source.len(), |at| offset + at);
    let list = tokens(source, offset);
    let mut found = Vec::new();
    for (index, (token, start, _)) in list.iter().enumerate() {
        if *start >= line_end {
            break;
        }
        if *token != Token::Word("function") {
            continue;
        }
        let Some(end) = block_end(&list, index) else {
            continue;
        };
        let text = &source[*start..end];
        let Ok((anonymous, shape)) = header(text) else {
            continue;
        };
        let words: std::collections::HashSet<&str> = tokens(text, 0).into_iter().filter_map(|(token, _, _)| match token {
            Token::Word(word) => Some(word),
            _ => None,
        }).collect();
        if shape.params == params && shape.vararg == vararg && names.iter().all(|name| words.contains(name.as_str())) {
            found.push(anonymous);
        }
    }
    match found.len() {
        0 => Err(String::from("could not find where the function starts and ends")),
        1 => Ok(found.remove(0)),
        _ => Err(String::from("several functions on this line look the same; put the function on its own line")),
    }
}

fn upvalues(lua: &Lua, function: &Function) -> mlua::Result<Vec<(String, Value)>> {
    let mut names = Vec::new();
    let values: MultiValue = unsafe {
        lua.exec_raw(function.clone(), |state| {
            let mut index = 1;
            loop {
                let name = mlua::ffi::lua_getupvalue(state, 1, index);
                if name.is_null() {
                    break;
                }
                names.push(CStr::from_ptr(name).to_string_lossy().to_string());
                index += 1;
            }
        })?
    };
    Ok(names.into_iter().zip(values.into_iter().skip(1)).collect())
}

impl<'a> Builder<'a> {
    fn claim(&mut self, name: &str, kind: Declared) -> mlua::Result<bool> {
        if let Some(existing) = self.declared.get(name) {
            if *existing == kind {
                return Ok(false);
            }
            return Err(Error::runtime(format!("SubscribeAsync can't capture two different variables called {name}")));
        }
        self.declared.insert(name.to_string(), kind);
        self.order.push(name.to_string());
        Ok(true)
    }

    fn capture(&mut self, function: &Function) -> mlua::Result<String> {
        let info = function.info();
        if info.what != "Lua" {
            return Err(Error::runtime("SubscribeAsync needs a function written in Luau"));
        }
        self.visited.insert(function.to_pointer() as usize);
        let chunk = info.source.unwrap_or_default();
        let chunk = chunk.trim_start_matches(['=', '@']);
        let path = self
            .runtime
            .chunk_paths
            .lock()
            .get(chunk)
            .cloned()
            .ok_or_else(|| Error::runtime("SubscribeAsync functions must be written in LoadingService scripts or modules they require"))?;
        let source = self.runtime.sources.lock().get(&path).cloned().ok_or_else(|| Error::runtime(format!("the source of {path} is not available")))?;
        let Some(line) = info.line_defined else {
            return Err(Error::runtime("the function has no line information"));
        };
        let captured = upvalues(self.lua, function)?;
        if captured.iter().any(|(name, _)| name.is_empty()) {
            return Err(Error::runtime("the function was compiled without variable names"));
        }
        let names: Vec<String> = captured.iter().map(|(name, _)| name.clone()).collect();
        let text = extract_function(&source, line, info.num_params as usize, info.is_vararg, &names)
            .map_err(|message| Error::runtime(format!("{path}:{line}: {message}")))?;
        if let Some(global) = engine_global(&text, &names) {
            return Err(Error::runtime(format!(
                "{path}:{line}: {global} isn't available in SubscribeAsync functions; they run on worker threads with plain Luau, print, warn, task.wait, required modules and MessagingService"
            )));
        }
        for (name, value) in captured {
            self.declare(name, value)?;
        }
        Ok(text)
    }

    fn declare(&mut self, name: String, value: Value) -> mlua::Result<()> {
        match &value {
            Value::Function(function) => {
                if function.info().what != "Lua" {
                    return Err(Error::runtime(format!("{name} is a built-in function; call it inside the subscribed function instead of capturing it")));
                }
                let pointer = function.to_pointer() as usize;
                if pointer == self.main {
                    self.main_name = Some(name.clone());
                }
                if !self.claim(&name, Declared::Function(pointer))? || self.visited.contains(&pointer) {
                    return Ok(());
                }
                let text = self.capture(function)?;
                self.functions.push((name, text));
                Ok(())
            }
            Value::Table(_) => {
                let module = self.runtime.modules.lock().path_of_result(&value);
                match module {
                    Some(path) => {
                        if self.claim(&name, Declared::Module(path.clone()))? {
                            self.modules.push((name, path));
                        }
                    }
                    None => {
                        let plain = to_plain(&value, 0, &mut 0).map_err(|error| Error::runtime(format!("{name}: {error}")))?;
                        if self.claim(&name, Declared::Value(plain.clone(), Some(value.to_pointer() as usize)))? {
                            self.values.push((name, plain));
                        }
                    }
                }
                Ok(())
            }
            Value::UserData(_) => match self.lua.unpack::<Instance>(value.clone()) {
                Ok(instance) if instance.class_name() == "MessagingService" => {
                    if self.claim(&name, Declared::Messaging)? {
                        self.messaging.push(name);
                    }
                    Ok(())
                }
                _ => Err(Error::runtime(format!("{name} can't be used in a SubscribeAsync function; only plain data, modules, local functions and MessagingService can"))),
            },
            _ => {
                let plain = to_plain(&value, 0, &mut 0).map_err(|error| Error::runtime(format!("{name}: {error}")))?;
                if self.claim(&name, Declared::Value(plain.clone(), None))? {
                    self.values.push((name, plain));
                }
                Ok(())
            }
        }
    }
}

static NEXT: AtomicU64 = AtomicU64::new(1);

pub fn build_template(lua: &Lua, runtime: &RuntimeShared, function: &Function, topic: &str) -> mlua::Result<Template> {
    let mut builder = Builder {
        lua,
        runtime,
        declared: HashMap::new(),
        order: Vec::new(),
        values: Vec::new(),
        modules: Vec::new(),
        messaging: Vec::new(),
        functions: Vec::new(),
        visited: HashSet::new(),
        main: function.to_pointer() as usize,
        main_name: None,
    };
    let main = builder.capture(function)?;
    let mut chunk = String::from("local __values, __require, __messaging = ...\n");
    if !builder.order.is_empty() {
        chunk.push_str(&format!("local {}\n", builder.order.join(", ")));
    }
    for (name, _) in &builder.values {
        chunk.push_str(&format!("{name} = __values[{name:?}]\n"));
    }
    for (name, path) in &builder.modules {
        chunk.push_str(&format!("{name} = __require({path:?})\n"));
    }
    for name in &builder.messaging {
        chunk.push_str(&format!("{name} = __messaging\n"));
    }
    for (name, text) in &builder.functions {
        chunk.push_str(&format!("{name} = {text}\n"));
    }
    match &builder.main_name {
        Some(name) => chunk.push_str(&format!("{name} = {main}\nreturn {name}\n")),
        None => chunk.push_str(&format!("return {main}\n")),
    }
    super::luau_compiler().compile(chunk.as_str()).map_err(|error| Error::runtime(format!("SubscribeAsync could not rebuild the function: {error}")))?;
    Ok(Template {
        id: NEXT.fetch_add(1, Ordering::Relaxed),
        topic: topic.to_string(),
        chunk,
        values: builder.values,
        root: runtime.project_root.clone(),
        output: runtime.output.clone(),
    })
}

struct Job {
    template: Arc<Template>,
    message: Plain,
}

static GENERATION: AtomicU64 = AtomicU64::new(0);

static POOL: LazyLock<Sender<Job>> = LazyLock::new(|| {
    let (sender, receiver) = unbounded::<Job>();
    let workers = std::thread::available_parallelism().map(|count| count.get()).unwrap_or(2).saturating_sub(1).clamp(1, 4);
    for index in 0..workers {
        let receiver = receiver.clone();
        let _ = std::thread::Builder::new().name(format!("shade-parallel-{index}")).spawn(move || worker(receiver));
    }
    sender
});

pub fn submit(template: Arc<Template>, message: Plain) {
    let _ = POOL.send(Job { template, message });
}

pub fn reset() {
    GENERATION.fetch_add(1, Ordering::AcqRel);
}

struct Worker {
    lua: Lua,
    generation: u64,
    root: PathBuf,
    compiled: HashMap<u64, (std::sync::Weak<Template>, Function)>,
    deadline: Arc<AtomicU64>,
    started: Instant,
}

fn read_module(root: &std::path::Path, path: &str) -> Result<Vec<u8>, String> {
    let bytes = crate::pack::read(&root.join(path)).map_err(|error| format!("Unable to read {path}: {error}"))?;
    match bytes.strip_prefix(super::BYTECODE_MAGIC) {
        Some(bytecode) => Ok(bytecode.to_vec()),
        None => super::luau_compiler().compile(bytes).map_err(|error| format!("{path}: {error}")),
    }
}

fn worker_output(lua: &Lua, output: &OutputSink, level: OutputLevel, values: MultiValue) -> mlua::Result<()> {
    let location = super::print_api::stack_location(lua).map(|(chunk, line)| OutputLocation::new(&chunk, line, None));
    match super::print_api::output_parts(&values)? {
        Some(parts) => output.write_parts(level, parts, location),
        None => output.write(level, super::print_api::joined(&values)?, true, location),
    }
    Ok(())
}

fn new_worker(root: PathBuf, output: &OutputSink) -> mlua::Result<Worker> {
    let lua = Lua::new();
    let started = Instant::now();
    let deadline = Arc::new(AtomicU64::new(u64::MAX));
    let limit = deadline.clone();
    lua.set_interrupt(move |_| {
        if started.elapsed().as_millis() as u64 > limit.load(Ordering::Relaxed) {
            return Err(Error::runtime("the SubscribeAsync function ran for too long"));
        }
        Ok(VmState::Continue)
    });
    let globals = lua.globals();
    let info = output.with_source("Worker");
    let warning = info.clone();
    globals.set("print", lua.create_function(move |lua, values: MultiValue| worker_output(lua, &info, OutputLevel::Info, values))?)?;
    globals.set("warn", lua.create_function(move |lua, values: MultiValue| worker_output(lua, &warning, OutputLevel::Warning, values))?)?;
    let task = lua.create_table()?;
    task.set("wait", lua.create_function(|_, seconds: Option<f64>| {
        let seconds = seconds.unwrap_or(0.0).clamp(0.0, MAX_WAIT);
        std::thread::sleep(Duration::from_secs_f64(seconds));
        Ok(seconds)
    })?)?;
    globals.set("task", task)?;
    lua.sandbox(true)?;
    Ok(Worker { lua, generation: GENERATION.load(Ordering::Acquire), root, compiled: HashMap::new(), deadline, started })
}

const COMPILED_PRUNE: usize = 32;

fn compile(worker: &mut Worker, template: &Arc<Template>) -> mlua::Result<Function> {
    if let Some((_, function)) = worker.compiled.get(&template.id) {
        return Ok(function.clone());
    }
    if worker.compiled.len() >= COMPILED_PRUNE {
        worker.compiled.retain(|_, (template, _)| template.strong_count() > 0);
        crate::memory::shrink_map(&mut worker.compiled);
    }
    let lua = &worker.lua;
    let values = lua.create_table()?;
    for (name, value) in &template.values {
        values.set(name.as_str(), to_lua(lua, value)?)?;
    }
    let modules: Arc<parking_lot::Mutex<HashMap<String, Value>>> = Arc::default();
    let root = worker.root.clone();
    let require = lua.create_function(move |lua, path: String| {
        if let Some(value) = modules.lock().get(&path).cloned() {
            return Ok(value);
        }
        let bytecode = read_module(&root, &path).map_err(Error::runtime)?;
        let value: Value = lua.load(bytecode).set_name(format!("={path}")).set_mode(mlua::chunk::ChunkMode::Binary).call(())?;
        modules.lock().insert(path, value.clone());
        Ok(value)
    })?;
    let messaging = lua.create_table()?;
    messaging.set("PostAsync", lua.create_function(|_, (_, topic, message): (Value, String, Value)| {
        let plain = to_plain(&message, 0, &mut 0)?;
        Ok(super::messaging_api::post_async(&topic, plain))
    })?)?;
    messaging.set("PostSerial", lua.create_function(|_, (_, topic, message): (Value, String, Value)| {
        let plain = to_plain(&message, 0, &mut 0)?;
        Ok(super::messaging_api::post_serial(&topic, plain))
    })?)?;
    let function: Function = lua.load(template.chunk.as_str()).set_name(format!("=SubscribeAsync({})", template.topic)).call((values, require, messaging))?;
    worker.compiled.insert(template.id, (Arc::downgrade(template), function.clone()));
    Ok(function)
}

fn worker(receiver: Receiver<Job>) {
    let mut state: Option<Worker> = None;
    for job in receiver {
        let generation = GENERATION.load(Ordering::Acquire);
        let stale = state.as_ref().is_none_or(|worker| worker.generation != generation || worker.root != job.template.root);
        if stale {
            state = match new_worker(job.template.root.clone(), &job.template.output) {
                Ok(worker) => Some(worker),
                Err(error) => {
                    job.template.output.error(format!("SubscribeAsync worker failed to start: {error}"));
                    continue;
                }
            };
        }
        let Some(worker) = state.as_mut() else {
            continue;
        };
        let result = compile(worker, &job.template).and_then(|function| {
            let message = to_lua(&worker.lua, &job.message)?;
            let limit = worker.started.elapsed() + RUN_LIMIT;
            worker.deadline.store(limit.as_millis() as u64, Ordering::Relaxed);
            let outcome = function.call::<()>(message);
            worker.deadline.store(u64::MAX, Ordering::Relaxed);
            outcome
        });
        if let Err(error) = result {
            job.template.output.error(format!("SubscribeAsync({}): {}", job.template.topic, super::scheduler::error_message(&error)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn functions_are_cut_out_of_their_script() {
        let source = "local M = {}\nlocal function helper(a, b: (number) -> (), ...)\n\tif a then return \"end\" end\n\tlocal x = if b then 1 else 2\n\treturn a + x -- end\nend\nMessaging:SubscribeAsync(\"x\", function(message)\n\tfor i = 1, 2 do print(helper(1, 2)) end\n\trepeat until true\nend)\nfunction M:run() return [[end]] end\n";
        let names = |list: &[&str]| list.iter().map(|name| name.to_string()).collect::<Vec<_>>();
        assert_eq!(
            extract_function(source, 2, 2, true, &[]).unwrap(),
            "function(a, b: (number) -> (), ...)\n\tif a then return \"end\" end\n\tlocal x = if b then 1 else 2\n\treturn a + x -- end\nend"
        );
        assert_eq!(
            extract_function(source, 7, 1, false, &names(&["helper"])).unwrap(),
            "function(message)\n\tfor i = 1, 2 do print(helper(1, 2)) end\n\trepeat until true\nend"
        );
        assert_eq!(extract_function(source, 11, 1, false, &[]).unwrap(), "function(self) return [[end]] end");
        assert!(extract_function(source, 7, 2, false, &[]).is_err());
        assert!(extract_function(source, 40, 0, false, &[]).is_err());
        let same = "local a, b = function() return 1 end, function() return 2 end\n";
        assert!(extract_function(same, 1, 0, false, &[]).is_err());
    }
}
