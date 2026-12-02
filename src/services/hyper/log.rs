use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use tokio::io::AsyncWriteExt;
use tokio::sync::Mutex;

#[derive(Clone)]
pub struct HyperLog {
    path: PathBuf,
    file: Arc<Mutex<Option<tokio::fs::File>>>,
}

impl HyperLog {
    pub async fn new(path: impl AsRef<Path>) -> laravel::Result<Self> {
        let path = path.as_ref().to_path_buf();

        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }

        Ok(Self {
            path,
            file: Arc::new(Mutex::new(None)),
        })
    }

    pub fn path(&self) -> &PathBuf {
        &self.path
    }

    pub async fn write(&self, level: &str, channel: &str, message: &str, fields: serde_json::Value) {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let record = serde_json::json!({
            "ts": now,
            "level": level,
            "channel": channel,
            "message": message,
            "fields": fields,
        });
        let line = format!("{record}\n");

        let mut guard = self.file.lock().await;
        if guard.is_none() {
            match tokio::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.path)
                .await
            {
                Ok(file) => *guard = Some(file),
                Err(error) => {
                    tracing::warn!(error = %error, path = %self.path.display(), "hyper log open failed");
                    return;
                }
            }
        }

        if let Some(file) = guard.as_mut()
            && let Err(error) = file.write_all(line.as_bytes()).await
        {
            tracing::warn!(error = %error, "hyper log write failed");
        }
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
