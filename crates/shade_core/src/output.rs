use std::sync::Arc;

use bevy::prelude::Resource;
use parking_lot::Mutex;

const MAX_ENTRIES: usize = 5000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputLevel {
    Info,
    Warning,
    Error,
}

#[derive(Clone, Debug)]
pub struct OutputEntry {
    pub level: OutputLevel,
    pub message: String,
}

#[derive(Default)]
struct OutputBuffer {
    entries: Vec<OutputEntry>,
    revision: u64,
}

#[derive(Clone, Default, Resource)]
pub struct OutputSink {
    buffer: Arc<Mutex<OutputBuffer>>,
    prefix: Option<Arc<str>>,
}

impl OutputSink {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_prefix(&self, prefix: &str) -> Self {
        Self { buffer: self.buffer.clone(), prefix: Some(prefix.into()) }
    }

    pub fn push(&self, level: OutputLevel, message: impl Into<String>) {
        let message = match &self.prefix {
            Some(prefix) => format!("{prefix}{}", message.into()),
            None => message.into(),
        };
        match level {
            OutputLevel::Info => bevy::log::info!(target: "shade::output", "{message}"),
            OutputLevel::Warning => bevy::log::warn!(target: "shade::output", "{message}"),
            OutputLevel::Error => bevy::log::error!(target: "shade::output", "{message}"),
        }
        let mut buffer = self.buffer.lock();
        buffer.entries.push(OutputEntry { level, message });
        if buffer.entries.len() > MAX_ENTRIES {
            let excess = buffer.entries.len() - MAX_ENTRIES;
            buffer.entries.drain(..excess);
        }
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
        let mut buffer = self.buffer.lock();
        buffer.entries.clear();
        buffer.revision += 1;
    }

    pub fn revision(&self) -> u64 {
        self.buffer.lock().revision
    }

    pub fn snapshot(&self) -> Vec<OutputEntry> {
        self.buffer.lock().entries.clone()
    }

    pub fn contains(&self, needle: &str) -> bool {
        self.buffer.lock().entries.iter().any(|entry| entry.message.contains(needle))
    }
}
