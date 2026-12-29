use std::collections::VecDeque;
use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use chrono::{TimeZone, Utc};
use serde::{Deserialize, Serialize};

use crate::schedule::vietnam_offset;
use crate::storage;

/// Keep the latest 250 diagnostic events on-device so disk usage stays tiny (< 100 KB).
pub const MAX_LOG_ENTRIES: usize = 250;
const MAX_DETAIL_CHARS: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LogLevel {
    Info,
    Warn,
    Error,
}

impl LogLevel {
    pub fn label(self) -> &'static str {
        match self {
            LogLevel::Info => "INFO",
            LogLevel::Warn => "CẢNH BÁO",
            LogLevel::Error => "LỖI",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LogCategory {
    Auth,
    Api,
    Reg,
    Notif,
    App,
}

impl LogCategory {
    pub fn tag(self) -> &'static str {
        match self {
            LogCategory::Auth => "AUTH",
            LogCategory::Api => "API",
            LogCategory::Reg => "ĐK MÔN",
            LogCategory::Notif => "THÔNG BÁO",
            LogCategory::App => "APP",
        }
    }
}

/// A single timestamped diagnostic log entry stored locally on the device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogEntry {
    pub id: u64,
    pub timestamp_ms: i64,
    pub time_label: String,
    pub level: LogLevel,
    pub category: LogCategory,
    pub message: String,
    #[serde(default)]
    pub detail: String,
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);
static LOG_BUFFER: OnceLock<Mutex<VecDeque<LogEntry>>> = OnceLock::new();

fn buffer() -> &'static Mutex<VecDeque<LogEntry>> {
    LOG_BUFFER.get_or_init(|| {
        let loaded = load_from_disk();
        if let Some(max_id) = loaded.iter().map(|e| e.id).max() {
            NEXT_ID.store(max_id.saturating_add(1), Ordering::Relaxed);
        }
        Mutex::new(loaded)
    })
}

fn load_from_disk() -> VecDeque<LogEntry> {
    let Ok(path) = storage::log_file_path() else {
        return VecDeque::new();
    };
    let Ok(raw) = fs::read_to_string(path) else {
        return VecDeque::new();
    };
    serde_json::from_str::<VecDeque<LogEntry>>(&raw).unwrap_or_default()
}

fn persist_to_disk(entries: &VecDeque<LogEntry>) {
    if let Ok(path) = storage::log_file_path() {
        if let Ok(json) = serde_json::to_string(entries) {
            let _ = fs::write(path, json);
        }
    }
}

/// Scrub secrets (tokens, passwords, bearer headers) so diagnostic logs never expose credentials.
pub fn redact_sensitive(input: &str) -> String {
    let mut out = input.to_string();

    // Redact JSON token/password fields: `"access_token":"..."`, `"refresh_token":"..."`, `"password":"..."`
    for key in ["access_token", "refresh_token", "password", "client_secret"] {
        let needle = format!("\"{key}\"");
        let mut search_from = 0usize;
        while let Some(rel) = out[search_from..].find(&needle) {
            let pos = search_from + rel + needle.len();
            if let Some(colon_rel) = out[pos..].find(':') {
                let after_colon = pos + colon_rel + 1;
                let trimmed = out[after_colon..].trim_start();
                let ws_len = out[after_colon..].len() - trimmed.len();
                let val_start = after_colon + ws_len;
                if out[val_start..].starts_with('"') {
                    let quote_inner = val_start + 1;
                    if let Some(end_rel) = out[quote_inner..].find('"') {
                        let val_end = quote_inner + end_rel;
                        out.replace_range(quote_inner..val_end, "[REDACTED]");
                        search_from = quote_inner + "[REDACTED]".len() + 1;
                        continue;
                    }
                }
            }
            search_from = pos;
        }
    }

    // Redact `Bearer <token>`
    while let Some(pos) = out.find("Bearer ") {
        let tok_start = pos + "Bearer ".len();
        if out[tok_start..].starts_with("[REDACTED]") {
            break;
        }
        let tok_end = out[tok_start..]
            .find(|c: char| c.is_whitespace() || c == '"' || c == ',' || c == ';')
            .map(|r| tok_start + r)
            .unwrap_or(out.len());
        out.replace_range(tok_start..tok_end, "[REDACTED]");
    }

    // Redact form/query `password=<val>`
    for key in ["password=", "client_secret="] {
        let mut search_from = 0usize;
        while let Some(rel) = out[search_from..].find(key) {
            let val_start = search_from + rel + key.len();
            if out[val_start..].starts_with("[REDACTED]") {
                search_from = val_start + "[REDACTED]".len();
                continue;
            }
            let val_end = out[val_start..]
                .find(|c: char| c == '&' || c.is_whitespace())
                .map(|r| val_start + r)
                .unwrap_or(out.len());
            out.replace_range(val_start..val_end, "[REDACTED]");
            search_from = val_start + "[REDACTED]".len();
        }
    }

    out
}

fn truncate_clean(s: &str, max_chars: usize) -> String {
    let single_line = s.replace('\r', " ").replace('\n', " ");
    let trimmed = single_line.trim();
    if trimmed.chars().count() <= max_chars {
        trimmed.to_string()
    } else {
        let cut: String = trimmed.chars().take(max_chars).collect();
        format!("{cut}…")
    }
}

pub fn record_log(
    level: LogLevel,
    category: LogCategory,
    message: impl Into<String>,
    detail: impl Into<String>,
) {
    let now = Utc::now();
    let ts_ms = now.timestamp_millis();
    let time_label = Utc
        .timestamp_millis_opt(ts_ms)
        .single()
        .map(|dt| {
            dt.with_timezone(&vietnam_offset())
                .format("%H:%M:%S %d/%m")
                .to_string()
        })
        .unwrap_or_default();

    let clean_msg = truncate_clean(&redact_sensitive(&message.into()), 240);
    let clean_detail = truncate_clean(&redact_sensitive(&detail.into()), MAX_DETAIL_CHARS);

    let entry = LogEntry {
        id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
        timestamp_ms: ts_ms,
        time_label,
        level,
        category,
        message: clean_msg,
        detail: clean_detail,
    };

    if let Ok(mut guard) = buffer().lock() {
        guard.push_front(entry);
        while guard.len() > MAX_LOG_ENTRIES {
            guard.pop_back();
        }
        persist_to_disk(&guard);
    }
}

pub fn log_info(category: LogCategory, message: impl Into<String>, detail: impl Into<String>) {
    record_log(LogLevel::Info, category, message, detail);
}

pub fn log_warn(category: LogCategory, message: impl Into<String>, detail: impl Into<String>) {
    record_log(LogLevel::Warn, category, message, detail);
}

pub fn log_error(category: LogCategory, message: impl Into<String>, detail: impl Into<String>) {
    record_log(LogLevel::Error, category, message, detail);
}

/// Return all stored diagnostic logs (newest first).
pub fn get_logs() -> Vec<LogEntry> {
    buffer()
        .lock()
        .map(|g| g.iter().cloned().collect())
        .unwrap_or_default()
}

/// Clear all in-memory and on-disk diagnostic logs.
pub fn clear_logs() {
    if let Ok(mut guard) = buffer().lock() {
        guard.clear();
    }
    if let Ok(path) = storage::log_file_path() {
        if path.exists() {
            let _ = fs::remove_file(path);
        }
    }
}

/// Format log entries as copyable plain text for troubleshooting.
pub fn export_logs_text(entries: &[LogEntry]) -> String {
    if entries.is_empty() {
        return "Chưa có nhật ký hoạt động.".to_string();
    }
    let mut lines = Vec::with_capacity(entries.len() + 1);
    lines.push(format!(
        "=== TLU Student Diagnostics ({} bản ghi) ===",
        entries.len()
    ));
    for e in entries {
        if e.detail.is_empty() {
            lines.push(format!(
                "[{}] [{}] [{}] {}",
                e.time_label,
                e.level.label(),
                e.category.tag(),
                e.message
            ));
        } else {
            lines.push(format!(
                "[{}] [{}] [{}] {} | {}",
                e.time_label,
                e.level.label(),
                e.category.tag(),
                e.message,
                e.detail
            ));
        }
    }
    lines.join("\n")
}
