use std::cmp::Ordering;
use std::sync::Arc;

use mlua::{Lua, MultiValue, Table, Value};

use super::{RuntimeShared, runtime_handle, unproxy};
use crate::output::{OutputField, OutputLevel, OutputLocation, OutputPart, OutputTable, OutputValue};

const MAX_CALLER_DEPTH: usize = 8;
const MAX_TABLE_DEPTH: usize = 24;
const MAX_TABLE_FIELDS: usize = 3000;
const CYCLE: &str = "*** cycle table reference detected ***";

pub fn stack_location(lua: &Lua) -> Option<(String, u32)> {
    for level in 1..MAX_CALLER_DEPTH {
        let frame = lua.inspect_stack(level, |debug| {
            let source = debug.source();
            (source.what == "Lua").then(|| (source.source.map(|source| source.trim_start_matches(['=', '@']).to_string()), debug.current_line()))
        })?;
        let Some((Some(chunk), line)) = frame else {
            continue;
        };
        if chunk == "ShadePrelude" {
            continue;
        }
        return Some((chunk, line.unwrap_or_default() as u32));
    }
    None
}

pub fn caller_location(lua: &Lua, runtime: &RuntimeShared) -> Option<OutputLocation> {
    stack_location(lua).map(|(chunk, line)| runtime.locate(&chunk, line))
}

pub fn output_parts(values: &MultiValue) -> mlua::Result<Option<Vec<OutputPart>>> {
    if !values.iter().any(|value| matches!(value, Value::Table(_))) {
        return Ok(None);
    }
    let mut snapshot = Snapshot::default();
    values
        .iter()
        .map(|value| match value {
            Value::Table(table) => Ok(match snapshot.table(table, 0) {
                OutputValue::Table(table) => OutputPart::Table(table),
                OutputValue::Text(text) => OutputPart::Text(text),
            }),
            other => other.to_string().map(OutputPart::Text),
        })
        .collect::<mlua::Result<Vec<_>>>()
        .map(Some)
}

pub fn joined(values: &MultiValue) -> mlua::Result<String> {
    let parts: Vec<String> = values.iter().map(Value::to_string).collect::<mlua::Result<_>>()?;
    Ok(parts.join(" "))
}

pub fn script_output(lua: &Lua, level: OutputLevel, values: MultiValue) -> mlua::Result<()> {
    let runtime = runtime_handle(lua)?;
    let location = caller_location(lua, &runtime);
    match output_parts(&values)? {
        Some(parts) => runtime.output.write_parts(level, parts, location),
        None => runtime.output.write(level, joined(&values)?, true, location),
    }
    Ok(())
}

#[derive(Default)]
struct Snapshot {
    fields: usize,
    visiting: Vec<usize>,
}

impl Snapshot {
    fn table(&mut self, table: &Table, depth: usize) -> OutputValue {
        let table = unproxy(table);
        let pointer = table.to_pointer() as usize;
        if self.visiting.contains(&pointer) {
            return OutputValue::Text(String::from(CYCLE));
        }
        if depth >= MAX_TABLE_DEPTH {
            return OutputValue::Text(String::from("{...}"));
        }
        let mut pairs: Vec<(Value, Value)> = table.pairs::<Value, Value>().filter_map(Result::ok).collect();
        pairs.sort_by(|(a, _), (b, _)| key_order(a, b));
        self.visiting.push(pointer);
        let mut result = OutputTable::default();
        for (key, value) in pairs {
            if self.fields >= MAX_TABLE_FIELDS {
                result.omitted += 1;
                continue;
            }
            self.fields += 1;
            let value = match &value {
                Value::Table(inner) => self.table(inner, depth + 1),
                other => OutputValue::Text(value_text(other)),
            };
            result.fields.push(OutputField { key: key_text(&key), value });
        }
        self.visiting.pop();
        OutputValue::Table(Arc::new(result))
    }
}

fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Integer(value) => Some(*value as f64),
        Value::Number(value) => Some(*value),
        _ => None,
    }
}

fn key_order(a: &Value, b: &Value) -> Ordering {
    match (number(a), number(b)) {
        (Some(a), Some(b)) => a.total_cmp(&b),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => match (a, b) {
            (Value::String(a), Value::String(b)) => a.as_bytes().cmp(&b.as_bytes()),
            (Value::String(_), _) => Ordering::Less,
            (_, Value::String(_)) => Ordering::Greater,
            _ => plain_text(a).cmp(&plain_text(b)),
        },
    }
}

fn quoted(text: &str) -> String {
    let mut result = String::with_capacity(text.len() + 2);
    result.push('"');
    for character in text.chars() {
        match character {
            '"' => result.push_str("\\\""),
            '\\' => result.push_str("\\\\"),
            '\n' => result.push_str("\\n"),
            '\r' => result.push_str("\\r"),
            '\t' => result.push_str("\\t"),
            other => result.push(other),
        }
    }
    result.push('"');
    result
}

fn plain_text(value: &Value) -> String {
    value.to_string().unwrap_or_else(|_| value.type_name().to_string())
}

fn key_text(key: &Value) -> String {
    match key {
        Value::String(text) => format!("[{}]", quoted(&text.to_string_lossy())),
        other => format!("[{}]", plain_text(other)),
    }
}

fn value_text(value: &Value) -> String {
    match value {
        Value::String(text) => quoted(&text.to_string_lossy()),
        other => plain_text(other),
    }
}
