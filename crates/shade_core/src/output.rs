use std::sync::Arc;
use std::time::SystemTime;

use bevy::prelude::Resource;
use parking_lot::Mutex;

use crate::gui::text::content_text;

const MAX_ENTRIES: usize = 5000;
const MAX_BYTES: usize = 32 * 1024 * 1024;
const COMPACT_ENTRIES: usize = 200;
const COMPACT_BYTES: usize = 1024 * 1024;
const ENTRY_OVERHEAD: usize = 160;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputLevel {
    Info,
    Warning,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputLocation {
    pub chunk: Arc<str>,
    pub line: u32,
    pub path: Option<Arc<str>>,
}

impl OutputLocation {
    pub fn new(chunk: &str, line: u32, path: Option<&str>) -> Self {
        Self { chunk: chunk.into(), line, path: path.map(Into::into) }
    }

    pub fn label(&self) -> String {
        format!("{}:{}", self.chunk, self.line)
    }
}

#[derive(Clone, Debug)]
pub enum OutputPart {
    Text(String),
    Table(Arc<OutputTable>),
}

#[derive(Clone, Debug)]
pub enum OutputValue {
    Text(String),
    Table(Arc<OutputTable>),
}

#[derive(Clone, Debug)]
pub struct OutputField {
    pub key: String,
    pub value: OutputValue,
}

#[derive(Clone, Debug, Default)]
pub struct OutputTable {
    pub fields: Vec<OutputField>,
    pub omitted: usize,
}

const COMPACT_DEPTH: usize = 2;
const COMPACT_LIMIT: usize = 400;
const PRETTY_INDENT: &str = "    ";

impl OutputTable {
    pub fn weight(&self) -> usize {
        self.fields
            .iter()
            .map(|field| {
                field.key.len()
                    + 48
                    + match &field.value {
                        OutputValue::Text(text) => text.len(),
                        OutputValue::Table(table) => table.weight(),
                    }
            })
            .sum::<usize>()
            + 32
    }

    pub fn is_empty(&self) -> bool {
        self.fields.is_empty() && self.omitted == 0
    }

    pub fn compact(&self) -> String {
        let mut text = String::new();
        self.write_compact(&mut text, COMPACT_DEPTH);
        if text.chars().count() > COMPACT_LIMIT {
            text = text.chars().take(COMPACT_LIMIT).collect();
            text.push_str("...");
        }
        text
    }

    fn write_compact(&self, text: &mut String, depth: usize) {
        if self.is_empty() {
            text.push_str("{}");
            return;
        }
        if depth == 0 {
            text.push_str("{...}");
            return;
        }
        text.push('{');
        for (index, field) in self.fields.iter().enumerate() {
            if index > 0 {
                text.push_str(", ");
            }
            text.push_str(&field.key);
            text.push_str(" = ");
            match &field.value {
                OutputValue::Text(value) => text.push_str(value),
                OutputValue::Table(table) => table.write_compact(text, depth - 1),
            }
        }
        if self.omitted > 0 {
            text.push_str(&format!(", ... {} more", self.omitted));
        }
        text.push('}');
    }

    pub fn pretty(&self) -> String {
        let mut text = String::new();
        self.write_pretty(&mut text, 0);
        text
    }

    fn write_pretty(&self, text: &mut String, depth: usize) {
        if self.is_empty() {
            text.push_str("{}");
            return;
        }
        text.push_str("{\n");
        let count = self.fields.len();
        for (index, field) in self.fields.iter().enumerate() {
            text.push_str(&PRETTY_INDENT.repeat(depth + 1));
            text.push_str(&field.key);
            text.push_str(" = ");
            match &field.value {
                OutputValue::Text(value) => text.push_str(value),
                OutputValue::Table(table) => table.write_pretty(text, depth + 1),
            }
            if index + 1 < count || self.omitted > 0 {
                text.push(',');
            }
            text.push('\n');
        }
        if self.omitted > 0 {
            text.push_str(&PRETTY_INDENT.repeat(depth + 1));
            text.push_str(&format!("... {} more\n", self.omitted));
        }
        text.push_str(&PRETTY_INDENT.repeat(depth));
        text.push('}');
    }
}

pub fn join_parts(parts: &[OutputPart], pretty: bool) -> String {
    parts
        .iter()
        .map(|part| match part {
            OutputPart::Text(text) => text.clone(),
            OutputPart::Table(table) if pretty => table.pretty(),
            OutputPart::Table(table) => table.compact(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Clone, Debug)]
pub struct OutputEntry {
    pub id: u64,
    pub level: OutputLevel,
    pub message: String,
    pub rich: bool,
    pub plain: Option<Box<str>>,
    pub parts: Option<Arc<[OutputPart]>>,
    pub source: Option<Arc<str>>,
    pub location: Option<OutputLocation>,
    pub time: SystemTime,
}

impl OutputEntry {
    pub fn weight(&self) -> usize {
        let parts = self.parts.as_ref().map_or(0, |parts| {
            parts
                .iter()
                .map(|part| match part {
                    OutputPart::Text(text) => text.len() + 32,
                    OutputPart::Table(table) => table.weight(),
                })
                .sum()
        });
        ENTRY_OVERHEAD + self.message.len() + self.plain.as_ref().map_or(0, |plain| plain.len()) + parts
    }

    pub fn text(&self) -> &str {
        self.plain.as_deref().unwrap_or(&self.message)
    }

    pub fn same_as(&self, other: &OutputEntry) -> bool {
        self.level == other.level && self.source == other.source && self.location == other.location && self.message == other.message
    }
}

pub fn parse_location(message: &str) -> Option<(&str, u32)> {
    let line = message.lines().next()?;
    let mut search = 0;
    while let Some(found) = line[search..].find(':') {
        let colon = search + found;
        let rest = &line[colon + 1..];
        let digits = rest.chars().take_while(char::is_ascii_digit).count();
        if digits > 0 && rest[digits..].starts_with(':') {
            let chunk = line[..colon].trim_end();
            if chunk.is_empty() || chunk.starts_with(char::is_whitespace) || chunk.contains(": ") {
                return None;
            }
            return rest[..digits].parse().ok().map(|line| (chunk, line));
        }
        search = colon + 1;
    }
    None
}

struct OutputBuffer {
    entries: std::collections::VecDeque<(OutputEntry, usize)>,
    revision: u64,
    next_id: u64,
    bytes: usize,
    max_entries: usize,
    max_bytes: usize,
}

impl OutputBuffer {
    fn with_limits(max_entries: usize, max_bytes: usize) -> Self {
        Self { entries: std::collections::VecDeque::new(), revision: 0, next_id: 0, bytes: 0, max_entries: max_entries.max(1), max_bytes }
    }

    fn trim(&mut self) {
        while self.entries.len() > 1 && (self.entries.len() > self.max_entries || self.bytes > self.max_bytes) {
            if let Some((_, weight)) = self.entries.pop_front() {
                self.bytes -= weight;
            }
        }
        if self.entries.capacity() > 64 && self.entries.len() * 4 < self.entries.capacity() {
            self.entries.shrink_to(self.entries.len() * 2);
        }
    }
}

impl Default for OutputBuffer {
    fn default() -> Self {
        Self::with_limits(MAX_ENTRIES, MAX_BYTES)
    }
}

#[derive(Clone, Default, Resource)]
pub struct OutputSink {
    buffer: Arc<Mutex<OutputBuffer>>,
    source: Option<Arc<str>>,
}

impl OutputSink {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_limits(max_entries: usize, max_bytes: usize) -> Self {
        Self { buffer: Arc::new(Mutex::new(OutputBuffer::with_limits(max_entries, max_bytes))), source: None }
    }

    pub fn compact() -> Self {
        Self::with_limits(COMPACT_ENTRIES, COMPACT_BYTES)
    }

    pub fn buffered_bytes(&self) -> usize {
        self.buffer.lock().bytes
    }

    pub fn len(&self) -> usize {
        self.buffer.lock().entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.buffer.lock().entries.is_empty()
    }

    pub fn with_source(&self, source: &str) -> Self {
        Self { buffer: self.buffer.clone(), source: Some(source.into()) }
    }

    pub fn with_default_source(&self, source: &str) -> Self {
        match self.source {
            Some(_) => self.clone(),
            None => self.with_source(source),
        }
    }

    pub fn source(&self) -> Option<&str> {
        self.source.as_deref()
    }

    pub fn push(&self, level: OutputLevel, message: impl Into<String>) {
        self.write(level, message.into(), false, None);
    }

    pub fn write_parts(&self, level: OutputLevel, parts: Vec<OutputPart>, location: Option<OutputLocation>) {
        let message = join_parts(&parts, false);
        self.record(level, message, true, Some(parts.into()), location);
    }

    pub fn write(&self, level: OutputLevel, message: String, rich: bool, location: Option<OutputLocation>) {
        self.record(level, message, rich, None, location);
    }

    fn record(&self, level: OutputLevel, message: String, rich: bool, parts: Option<Arc<[OutputPart]>>, location: Option<OutputLocation>) {
        let plain = if rich && (message.contains('<') || message.contains('&')) {
            let text = content_text(&message, true);
            (text != message).then(|| text.into_boxed_str())
        } else {
            None
        };
        let location = location.or_else(|| {
            if level == OutputLevel::Info {
                return None;
            }
            parse_location(&message).map(|(chunk, line)| OutputLocation::new(chunk, line, None))
        });
        let mut entry = OutputEntry { id: 0, level, message, rich, plain, parts, source: self.source.clone(), location, time: SystemTime::now() };
        let line = terminal_line(&entry);
        match level {
            OutputLevel::Info => bevy::log::info!(target: "shade::output", "{line}"),
            OutputLevel::Warning => bevy::log::warn!(target: "shade::output", "{line}"),
            OutputLevel::Error => bevy::log::error!(target: "shade::output", "{line}"),
        }
        let weight = entry.weight();
        let mut buffer = self.buffer.lock();
        buffer.next_id += 1;
        entry.id = buffer.next_id;
        buffer.entries.push_back((entry, weight));
        buffer.bytes += weight;
        buffer.trim();
        buffer.revision += 1;
    }

    pub fn restore(&self, entries: Vec<OutputEntry>) {
        let mut buffer = self.buffer.lock();
        let earlier = std::mem::take(&mut buffer.entries);
        buffer.bytes = 0;
        buffer.next_id = 0;
        for mut entry in entries {
            let weight = entry.weight();
            buffer.next_id += 1;
            entry.id = buffer.next_id;
            buffer.entries.push_back((entry, weight));
            buffer.bytes += weight;
        }
        for (mut entry, weight) in earlier {
            buffer.next_id += 1;
            entry.id = buffer.next_id;
            buffer.bytes += weight;
            buffer.entries.push_back((entry, weight));
        }
        buffer.trim();
        buffer.revision += 1;
    }

    pub fn info(&self, message: impl Into<String>) {
        self.push(OutputLevel::Info, message);
    }

    pub fn warn(&self, message: impl Into<String>) {
        self.push(OutputLevel::Warning, message);
    }

    pub fn error(&self, message: impl Into<String>) {
        self.push(OutputLevel::Error, message);
    }

    pub fn clear(&self) {
        let removed = {
            let mut buffer = self.buffer.lock();
            buffer.bytes = 0;
            buffer.revision += 1;
            std::mem::take(&mut buffer.entries)
        };
        drop(removed);
    }

    pub fn revision(&self) -> u64 {
        self.buffer.lock().revision
    }

    pub fn snapshot(&self) -> Vec<OutputEntry> {
        self.buffer.lock().entries.iter().map(|(entry, _)| entry.clone()).collect()
    }

    pub fn contains(&self, needle: &str) -> bool {
        self.buffer.lock().entries.iter().any(|(entry, _)| entry.message.contains(needle) || entry.text().contains(needle))
    }
}

pub fn terminal_line(entry: &OutputEntry) -> String {
    let text = entry.text();
    let mut line = String::with_capacity(text.len() + 32);
    if let Some(source) = &entry.source {
        line.push('[');
        line.push_str(source);
        line.push_str("] ");
    }
    line.push_str(text);
    if let Some(location) = &entry.location {
        let label = location.label();
        if !text.starts_with(&label) {
            line.push_str("  -- ");
            line.push_str(&label);
        }
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_buffer_keeps_a_byte_budget() {
        let sink = OutputSink::with_limits(1000, 20_000);
        for index in 0..1000 {
            sink.info(format!("{index:04} {}", "x".repeat(200)));
        }
        let entries = sink.snapshot();
        let restored = OutputSink::new();
        restored.info("logged at startup");
        restored.restore(entries[..2].to_vec());
        let messages: Vec<String> = restored.snapshot().into_iter().map(|entry| entry.message).collect();
        assert_eq!(messages, [entries[0].message.clone(), entries[1].message.clone(), String::from("logged at startup")], "restored lines go before newer ones");
        assert!(sink.buffered_bytes() <= 20_000);
        assert!(entries.len() < 100 && !entries.is_empty());
        assert!(entries.last().unwrap().message.starts_with("0999"), "the newest entries are kept");
        let big = OutputTable { fields: (0..3000).map(|index| OutputField { key: format!("[{index}]"), value: OutputValue::Text("value".repeat(10)) }).collect(), omitted: 0 };
        sink.write_parts(OutputLevel::Info, vec![OutputPart::Table(Arc::new(big))], None);
        assert_eq!(sink.len(), 1, "one oversized entry is still kept on its own");
        let compact = OutputSink::compact();
        for index in 0..1000 {
            compact.info(format!("line {index}"));
        }
        assert!(compact.len() <= COMPACT_ENTRIES);
        sink.clear();
        assert_eq!(sink.buffered_bytes(), 0);
    }

    #[test]
    fn parses_error_locations() {
        assert_eq!(parse_location("Workspace.Script:12: attempt to index nil"), Some(("Workspace.Script", 12)));
        assert_eq!(parse_location("Workspace.My Part.Script:3: oops\nstack"), Some(("Workspace.My Part.Script", 3)));
        assert_eq!(parse_location("Local server on 127.0.0.1:7777"), None);
        assert_eq!(parse_location("no location here"), None);
        assert_eq!(parse_location("Could not load: Workspace.Script:4: bad"), None);
    }

    #[test]
    fn rich_entries_keep_plain_text_and_source() {
        let sink = OutputSink::new().with_source("Server");
        sink.write(OutputLevel::Info, String::from("<font color=\"#ff0000\">red</font> &amp; plain"), true, None);
        sink.warn("Workspace.Script:7: careful");
        let entries = sink.snapshot();
        assert_eq!(entries[0].text(), "red & plain");
        assert_eq!(entries[0].source.as_deref(), Some("Server"));
        assert_eq!(entries[1].location.as_ref().map(OutputLocation::label).as_deref(), Some("Workspace.Script:7"));
        assert_eq!(terminal_line(&entries[0]), "[Server] red & plain");
        assert_eq!(terminal_line(&entries[1]), "[Server] Workspace.Script:7: careful");
        assert!(sink.contains("red & plain"));
        assert_eq!(OutputSink::new().with_source("A").with_default_source("B").source(), Some("A"));
    }

    #[test]
    fn tables_print_compact_and_pretty() {
        let inner = OutputTable { fields: vec![OutputField { key: String::from("[\"c\"]"), value: OutputValue::Text(String::from("1")) }], omitted: 0 };
        let table = OutputTable {
            fields: vec![
                OutputField { key: String::from("[1]"), value: OutputValue::Text(String::from("\"a\"")) },
                OutputField { key: String::from("[\"b\"]"), value: OutputValue::Table(Arc::new(inner)) },
            ],
            omitted: 0,
        };
        assert_eq!(table.compact(), "{[1] = \"a\", [\"b\"] = {[\"c\"] = 1}}");
        assert_eq!(table.pretty(), "{\n    [1] = \"a\",\n    [\"b\"] = {\n        [\"c\"] = 1\n    }\n}");
        let sink = OutputSink::new();
        sink.write_parts(OutputLevel::Info, vec![OutputPart::Text(String::from("data")), OutputPart::Table(Arc::new(table))], None);
        let entry = &sink.snapshot()[0];
        assert_eq!(entry.message, "data {[1] = \"a\", [\"b\"] = {[\"c\"] = 1}}");
        assert!(entry.parts.is_some() && entry.id == 1);
    }
}
