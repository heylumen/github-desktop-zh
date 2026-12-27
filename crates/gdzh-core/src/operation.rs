use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Structured result shared by the GUI and CLI. Failures are never dropped.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OperationResult {
    pub ok: bool,
    pub code: String,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub details: Vec<String>,
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default)]
    pub data: Value,
}

impl OperationResult {
    pub fn ok(code: &str, message: impl Into<String>) -> Self {
        Self {
            ok: true,
            code: code.to_string(),
            message: message.into(),
            details: Vec::new(),
            warnings: Vec::new(),
            data: Value::Object(Default::default()),
        }
    }

    pub fn fail(code: &str, message: impl Into<String>) -> Self {
        Self {
            ok: false,
            code: code.to_string(),
            message: message.into(),
            details: Vec::new(),
            warnings: Vec::new(),
            data: Value::Object(Default::default()),
        }
    }

    pub fn detail(mut self, line: impl Into<String>) -> Self {
        self.details.push(line.into());
        self
    }

    pub fn details(mut self, lines: impl IntoIterator<Item = String>) -> Self {
        self.details.extend(lines);
        self
    }

    pub fn warning(mut self, line: impl Into<String>) -> Self {
        self.warnings.push(line.into());
        self
    }

    pub fn data(mut self, value: Value) -> Self {
        self.data = value;
        self
    }

    /// Print details/warnings/message to a line sink.
    pub fn emit(&self, mut log: impl FnMut(&str)) {
        for line in &self.details {
            log(line);
        }
        for line in &self.warnings {
            log(&format!("⚠ {line}"));
        }
        if !self.message.is_empty() {
            log(&self.message);
        }
    }
}

pub fn now_local_iso() -> String {
    chrono::Local::now()
        .format("%Y-%m-%dT%H:%M:%S%:z")
        .to_string()
}

pub fn now_stamp() -> String {
    chrono::Local::now().format("%Y%m%d-%H%M%S").to_string()
}
