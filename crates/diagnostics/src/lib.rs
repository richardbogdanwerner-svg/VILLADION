//! Logging and diagnostics: structured tracing output to a rotating file and
//! an in-memory ring buffer shown on the Diagnostics console. Sensitive values
//! are masked before a line is stored or written.

use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::prelude::*;
use tracing_subscriber::EnvFilter;

#[derive(Debug, Error)]
pub enum DiagnosticsError {
    #[error("logging is already initialised")]
    AlreadyInitialised,
    #[error("could not create log folder: {0}")]
    Io(#[from] io::Error),
    #[error("invalid log filter: {0}")]
    Filter(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LogEntry {
    pub seq: u64,
    pub timestamp_unix_ms: u64,
    /// "DEBUG", "INFO", "WARN" or "ERROR".
    pub level: String,
    pub target: String,
    pub message: String,
}

impl LogEntry {
    pub fn to_line(&self) -> String {
        format!(
            "{} {} {}: {}",
            self.timestamp_unix_ms, self.level, self.target, self.message
        )
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LogQuery {
    /// Minimum level: "DEBUG", "INFO", "WARN" or "ERROR".
    pub min_level: Option<String>,
    /// Case-insensitive substring of the message or target.
    pub search: Option<String>,
    /// Maximum number of entries returned, newest last.
    pub limit: Option<usize>,
}

struct RingInner {
    entries: VecDeque<LogEntry>,
    capacity: usize,
    next_seq: u64,
    total: u64,
}

/// Thread-safe bounded log ring, cheap to clone.
#[derive(Clone)]
pub struct LogRing {
    inner: Arc<Mutex<RingInner>>,
}

impl Default for LogRing {
    fn default() -> Self {
        Self::new(2000)
    }
}

impl LogRing {
    pub fn new(capacity: usize) -> Self {
        Self {
            inner: Arc::new(Mutex::new(RingInner {
                entries: VecDeque::new(),
                capacity: capacity.max(10),
                next_seq: 1,
                total: 0,
            })),
        }
    }

    pub fn push(&self, level: &str, target: &str, message: &str) {
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        let seq = inner.next_seq;
        inner.next_seq += 1;
        inner.total += 1;
        if inner.entries.len() >= inner.capacity {
            inner.entries.pop_front();
        }
        inner.entries.push_back(LogEntry {
            seq,
            timestamp_unix_ms: now_unix_ms(),
            level: level.to_string(),
            target: target.to_string(),
            message: redact(message),
        });
    }

    pub fn len(&self) -> usize {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .entries
            .len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn total_logged(&self) -> u64 {
        self.inner.lock().unwrap_or_else(|p| p.into_inner()).total
    }

    /// Entries matching the query, oldest first.
    pub fn query(&self, query: &LogQuery) -> Vec<LogEntry> {
        let min_rank = query.min_level.as_deref().map(level_rank).unwrap_or(0);
        let search = query
            .search
            .as_deref()
            .map(str::to_lowercase)
            .filter(|s| !s.is_empty());
        let inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        let mut out: Vec<LogEntry> = inner
            .entries
            .iter()
            .filter(|entry| level_rank(&entry.level) >= min_rank)
            .filter(|entry| match &search {
                Some(needle) => {
                    entry.message.to_lowercase().contains(needle)
                        || entry.target.to_lowercase().contains(needle)
                }
                None => true,
            })
            .cloned()
            .collect();
        if let Some(limit) = query.limit {
            if out.len() > limit {
                out = out.split_off(out.len() - limit);
            }
        }
        out
    }

    pub fn clear(&self) {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .entries
            .clear();
    }

    /// Write the filtered log to a text file. Returns the number of lines.
    pub fn export(&self, path: &Path, query: &LogQuery) -> io::Result<usize> {
        let entries = self.query(query);
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let mut file = File::create(path)?;
        for entry in &entries {
            writeln!(file, "{}", entry.to_line())?;
        }
        Ok(entries.len())
    }
}

fn level_rank(level: &str) -> u8 {
    match level.trim().to_ascii_uppercase().as_str() {
        "TRACE" | "DEBUG" => 1,
        "INFO" => 2,
        "WARN" | "WARNING" => 3,
        "ERROR" => 4,
        _ => 2,
    }
}

fn now_unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Mask values that follow a sensitive keyword (`token=...`, `password: ...`).
pub fn redact(text: &str) -> String {
    const KEYWORDS: [&str; 6] = [
        "token",
        "password",
        "passwd",
        "secret",
        "api_key",
        "authorization",
    ];
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0usize;
    while cursor < text.len() {
        let mut matched = None;
        for keyword in KEYWORDS {
            if lower[cursor..].starts_with(keyword) {
                matched = Some(cursor + keyword.len());
                break;
            }
        }
        let Some(after_keyword) = matched else {
            let ch_len = text[cursor..]
                .chars()
                .next()
                .map(char::len_utf8)
                .unwrap_or(1);
            out.push_str(&text[cursor..cursor + ch_len]);
            cursor += ch_len;
            continue;
        };
        // Only whitespace is allowed between the keyword and '=' or ':'.
        let rest = &lower[after_keyword..];
        let separator = rest
            .char_indices()
            .take_while(|(_, ch)| ch.is_whitespace() || *ch == '=' || *ch == ':')
            .find(|(_, ch)| *ch == '=' || *ch == ':');
        let Some((sep_pos, _)) = separator else {
            out.push_str(&text[cursor..after_keyword]);
            cursor = after_keyword;
            continue;
        };
        let value_start = after_keyword + sep_pos + 1;
        let after = &text[value_start.min(text.len())..];
        let trimmed_offset = after.len() - after.trim_start().len();
        let value_begin = value_start + trimmed_offset;
        let value_after = &text[value_begin..];
        let (quote, inner) = match value_after.chars().next() {
            Some('"') => ('"', &value_after[1..]),
            Some('\'') => ('\'', &value_after[1..]),
            _ => (' ', value_after),
        };
        let inner_len = if quote == ' ' {
            inner.find(char::is_whitespace).unwrap_or(inner.len())
        } else {
            inner.find(quote).unwrap_or(inner.len())
        };
        if inner_len == 0 {
            // Nothing to mask: copy the keyword and the separator.
            out.push_str(&text[cursor..value_start]);
            cursor = value_start;
            continue;
        }
        let value_end = if quote == ' ' {
            value_begin + inner_len
        } else {
            (value_begin + inner_len + 2).min(text.len())
        };
        out.push_str(&text[cursor..value_begin]);
        out.push_str("***");
        cursor = value_end;
    }
    out
}

/// Write side for the tracing fmt layer: ring buffer plus optional file.
#[derive(Clone)]
struct CombinedWriter {
    ring: LogRing,
    file: Option<Arc<Mutex<RotatingFile>>>,
}

impl Write for CombinedWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let text = String::from_utf8_lossy(buf);
        for line in text.lines() {
            let line = line.trim_end();
            if line.is_empty() {
                continue;
            }
            let (level, rest) = match line.find(' ') {
                Some(index) => (&line[..index], line[index + 1..].trim_start()),
                None => ("INFO", line),
            };
            let (target, message) = match rest.find(':') {
                Some(index) if !rest[..index].contains(' ') => {
                    (&rest[..index], rest[index + 1..].trim_start())
                }
                _ => ("", rest),
            };
            let safe = format!("{target}: {message}");
            self.ring.push(level, target, message);
            if let Some(file) = &self.file {
                if let Ok(mut file) = file.lock() {
                    let _ = writeln!(file, "{level} {safe}");
                }
            }
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if let Some(file) = &self.file {
            if let Ok(mut file) = file.lock() {
                let _ = file.flush();
            }
        }
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for CombinedWriter {
    type Writer = CombinedWriter;
    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

/// Append-only log file that rotates at a size limit.
struct RotatingFile {
    path: PathBuf,
    max_bytes: u64,
    backups: usize,
    file: File,
    written: u64,
}

impl RotatingFile {
    fn open(path: PathBuf, max_bytes: u64, backups: usize) -> io::Result<Self> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let written = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        Ok(Self {
            path,
            max_bytes: max_bytes.max(1024),
            backups,
            file,
            written,
        })
    }

    fn rotate(&mut self) -> io::Result<()> {
        let backups = self.backups.max(1);
        let base = self.path.clone();
        let last = numbered(&base, backups);
        if last.exists() {
            let _ = fs::remove_file(&last);
        }
        for index in (1..backups).rev() {
            let from = numbered(&base, index);
            let to = numbered(&base, index + 1);
            if from.exists() {
                let _ = fs::rename(from, to);
            }
        }
        let _ = fs::rename(&base, numbered(&base, 1));
        self.file = OpenOptions::new().create(true).append(true).open(&base)?;
        self.written = 0;
        Ok(())
    }
}

fn numbered(base: &Path, index: usize) -> PathBuf {
    let name = base
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("villadion.log");
    base.with_file_name(format!("{name}.{index}"))
}

impl Write for RotatingFile {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.written + buf.len() as u64 > self.max_bytes {
            self.rotate()?;
        }
        self.file.write_all(buf)?;
        self.written += buf.len() as u64;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

/// Configuration for the logging subsystem.
#[derive(Debug, Clone)]
pub struct LogConfig {
    pub level: String,
    pub logs_dir: PathBuf,
    pub file_logging: bool,
    pub max_file_mb: u32,
    pub backup_count: u32,
}

pub struct LoggingHandle {
    pub ring: LogRing,
    pub log_file: Option<PathBuf>,
    pub level: String,
}

/// Initialise the global tracing subscriber. Can be called once per process.
pub fn init_logging(config: &LogConfig) -> Result<LoggingHandle, DiagnosticsError> {
    let ring = LogRing::new(2000);
    let level = config.level.trim().to_ascii_uppercase();
    let filter = EnvFilter::try_new(format!("{level},villadion=debug"))
        .or_else(|_| EnvFilter::try_new("info"))
        .map_err(|err| DiagnosticsError::Filter(err.to_string()))?;
    let log_file = config.logs_dir.join("villadion.log");
    let file = if config.file_logging {
        fs::create_dir_all(&config.logs_dir)?;
        Some(Arc::new(Mutex::new(RotatingFile::open(
            log_file.clone(),
            u64::from(config.max_file_mb.max(1)) * 1024 * 1024,
            config.backup_count.max(1) as usize,
        )?)))
    } else {
        None
    };
    let writer = CombinedWriter {
        ring: ring.clone(),
        file,
    };
    let layer = tracing_subscriber::fmt::layer()
        .with_writer(writer)
        .with_ansi(false)
        .without_time()
        .with_target(true)
        .with_level(true);
    tracing_subscriber::registry()
        .with(filter)
        .with(layer)
        .try_init()
        .map_err(|_| DiagnosticsError::AlreadyInitialised)?;
    Ok(LoggingHandle {
        ring,
        log_file: if config.file_logging {
            Some(log_file)
        } else {
            None
        },
        level,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_keeps_newest_entries_and_filters() {
        let ring = LogRing::new(10);
        for i in 0..15 {
            ring.push(
                if i % 3 == 0 { "ERROR" } else { "INFO" },
                "test",
                &format!("message {i}"),
            );
        }
        assert_eq!(ring.len(), 10);
        assert_eq!(ring.total_logged(), 15);
        let errors = ring.query(&LogQuery {
            min_level: Some("ERROR".into()),
            ..Default::default()
        });
        assert!(errors.iter().all(|e| e.level == "ERROR"));
        assert!(!errors.is_empty());
        let found = ring.query(&LogQuery {
            search: Some("message 14".into()),
            ..Default::default()
        });
        assert_eq!(found.len(), 1);
        let limited = ring.query(&LogQuery {
            limit: Some(3),
            ..Default::default()
        });
        assert_eq!(limited.len(), 3);
        assert_eq!(limited.last().unwrap().message, "message 14");
        ring.clear();
        assert!(ring.is_empty());
    }

    #[test]
    fn redaction_masks_credentials() {
        assert_eq!(redact("token=abc123 user=bob"), "token=*** user=bob");
        assert_eq!(redact("password: hunter2"), "password: ***");
        let auth = redact("Authorization: Bearer xyz");
        assert!(auth.starts_with("Authorization: ***"), "{auth}");
        assert!(!auth.contains("Bearer"));
        assert_eq!(redact("api_key=\"secret-value\" ok"), "api_key=*** ok");
        assert_eq!(redact("the token was missing"), "the token was missing");
        assert_eq!(
            redact("normal message with = sign"),
            "normal message with = sign"
        );
    }

    #[test]
    fn rotating_file_writes_and_exports() {
        let dir = std::env::temp_dir().join(format!("villadion-diag-{}", std::process::id()));
        fs::remove_dir_all(&dir).ok();
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("villadion.log");
        let mut file = RotatingFile::open(path.clone(), 1024, 2).unwrap();
        for i in 0..80 {
            writeln!(file, "line {i:03} padding padding padding").unwrap();
        }
        drop(file);
        assert!(path.exists());
        assert!(numbered(&path, 1).exists());

        let ring = LogRing::new(100);
        ring.push("INFO", "t", "hello");
        let export = dir.join("export.txt");
        let count = ring.export(&export, &LogQuery::default()).unwrap();
        assert_eq!(count, 1);
        assert!(fs::read_to_string(&export)
            .unwrap()
            .contains("INFO t: hello"));
        fs::remove_dir_all(&dir).ok();
    }
}
