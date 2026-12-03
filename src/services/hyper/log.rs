use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

const DEFAULT_MAX_BYTES: u64 = 10 * 1024 * 1024;
const DEFAULT_MAX_FILES: usize = 5;
const MAX_MESSAGE_CHARS: usize = 16 * 1024;

#[derive(Clone)]
pub struct HyperLog {
    path: PathBuf,
    file: Arc<Mutex<Option<File>>>,
    state: Arc<Mutex<LogState>>,
}

#[derive(Default)]
struct LogState {
    current_size: u64,
    max_bytes: u64,
    max_files: usize,
    min_level: u8,
}

fn level_rank(level: &str) -> u8 {
    match level {
        "debug" => 0,
        "info" => 1,
        "warn" => 2,
        "error" => 3,
        _ => 0,
    }
}

impl HyperLog {
    pub async fn new(path: impl AsRef<Path>) -> laravel::Result<Self> {
        let path = path.as_ref().to_path_buf();

        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let current_size = std::fs::metadata(&path).map(|metadata| metadata.len()).unwrap_or(0);
        let max_bytes = std::env::var("HYPER_LOG_MAX_BYTES")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .filter(|value| *value >= 64 * 1024)
            .unwrap_or(DEFAULT_MAX_BYTES);
        let max_files = std::env::var("HYPER_LOG_MAX_FILES")
            .ok()
            .and_then(|value| value.parse::<usize>().ok())
            .filter(|value| *value >= 1)
            .unwrap_or(DEFAULT_MAX_FILES);
        let min_level = std::env::var("HYPER_LOG_LEVEL")
            .ok()
            .map(|level| level_rank(&level))
            .unwrap_or(0);

        Ok(Self {
            path,
            file: Arc::new(Mutex::new(None)),
            state: Arc::new(Mutex::new(LogState {
                current_size,
                max_bytes,
                max_files,
                min_level,
            })),
        })
    }

    pub fn path(&self) -> &PathBuf {
        &self.path
    }

    pub async fn write(&self, level: &str, channel: &str, message: &str, fields: serde_json::Value) {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_millis())
            .unwrap_or(0);

        let message: String = message.chars().take(MAX_MESSAGE_CHARS).collect();
        let channel: String = channel.chars().take(128).collect();

        let record = serde_json::json!({
            "ts": now,
            "level": level,
            "channel": channel,
            "message": message,
            "fields": fields,
        });
        let line = format!("{record}\n");

        let Ok(mut guard) = self.file.lock() else {
            return;
        };
        let Ok(mut state) = self.state.lock() else {
            return;
        };

        if level_rank(level) < state.min_level {
            return;
        }

        if guard.is_none() {
            match OpenOptions::new().create(true).append(true).open(&self.path) {
                Ok(file) => *guard = Some(file),
                Err(error) => {
                    tracing::warn!(error = %error, path = %self.path.display(), "hyper log open failed");
                    return;
                }
            }
        }

        if state.current_size + line.len() as u64 >= state.max_bytes {
            *guard = None;
            rotate(&self.path, state.max_files);
            state.current_size = 0;

            match OpenOptions::new().create(true).append(true).open(&self.path) {
                Ok(file) => *guard = Some(file),
                Err(error) => {
                    tracing::warn!(error = %error, path = %self.path.display(), "hyper log reopen failed");
                    return;
                }
            }
        }

        if let Some(file) = guard.as_mut()
            && let Err(error) = file.write_all(line.as_bytes())
        {
            tracing::warn!(error = %error, "hyper log write failed");
            return;
        }

        state.current_size += line.len() as u64;
    }

    pub async fn set_level(&self, level: &str) {
        if let Ok(mut state) = self.state.lock() {
            state.min_level = level_rank(level);
        }
    }

    /// 热更新轮转参数。
    pub async fn set_limits(&self, max_bytes: u64, max_files: usize) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        state.max_bytes = max_bytes.max(64 * 1024);
        state.max_files = max_files.max(1);
    }

    pub async fn debug(&self, channel: &str, message: &str) {
        self.write("debug", channel, message, serde_json::json!({})).await;
    }

    pub async fn info(&self, channel: &str, message: &str) {
        self.write("info", channel, message, serde_json::json!({})).await;
    }

    pub async fn warn(&self, channel: &str, message: &str) {
        self.write("warn", channel, message, serde_json::json!({})).await;
    }

    pub async fn error(&self, channel: &str, message: &str) {
        self.write("error", channel, message, serde_json::json!({})).await;
    }
}

fn rotate(path: &Path, max_files: usize) {
    let oldest = PathBuf::from(format!("{}.{max_files}", path.display()));
    let _ = std::fs::remove_file(oldest);

    for index in (1..max_files).rev() {
        let from = PathBuf::from(format!("{}.{index}", path.display()));
        let to = PathBuf::from(format!("{}.{}", path.display(), index + 1));
        let _ = std::fs::rename(from, to);
    }

    let _ = std::fs::rename(path, PathBuf::from(format!("{}.1", path.display())));
}
