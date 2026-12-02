use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::Mutex;

use super::log::HyperLog;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct PluginManifest {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub description: String,
    pub entry: Vec<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub auto_start: bool,
    #[serde(default)]
    pub hooks: Vec<String>,
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, Serialize)]
pub struct PluginStatus {
    pub id: String,
    pub name: String,
    pub version: String,
    pub path: String,
    pub enabled: bool,
    pub running: bool,
    pub pid: Option<u32>,
    pub started_at: Option<u64>,
    pub hooks: Vec<String>,
}

struct RunningPlugin {
    child: Child,
    stdin: Arc<Mutex<ChildStdin>>,
    started_at: u64,
    pid: Option<u32>,
}

pub struct PluginHost {
    dir: PathBuf,
    log: HyperLog,
    running: Arc<Mutex<HashMap<String, RunningPlugin>>>,
    pending: Arc<Mutex<Vec<serde_json::Value>>>,
}

impl PluginHost {
    pub async fn new(dir: impl AsRef<Path>, log: HyperLog) -> laravel::Result<Self> {
        let dir = dir.as_ref().to_path_buf();
        tokio::fs::create_dir_all(&dir).await?;

        Ok(Self {
            dir,
            log,
            running: Arc::new(Mutex::new(HashMap::new())),
            pending: Arc::new(Mutex::new(Vec::new())),
        })
    }

    pub fn dir(&self) -> &PathBuf {
        &self.dir
    }

    pub fn load_manifests(&self) -> Vec<PluginManifest> {
        let mut manifests = Vec::new();
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return manifests;
        };

        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }

            let manifest_path = path.join("plugin.toml");
            if !manifest_path.is_file() {
                continue;
            }

            match std::fs::read_to_string(&manifest_path)
                .ok()
                .and_then(|text| toml::from_str::<PluginManifest>(&text).ok())
            {
                Some(manifest) => manifests.push(manifest),
                None => tracing::warn!(path = %manifest_path.display(), "invalid plugin.toml"),
            }
        }

        manifests.sort_by(|a, b| a.id.cmp(&b.id));
        manifests
    }

    pub async fn statuses(&self) -> Vec<PluginStatus> {
        let running = self.running.lock().await;

        self.load_manifests()
            .into_iter()
            .map(|manifest| {
                let state = running.get(&manifest.id);
                PluginStatus {
                    id: manifest.id.clone(),
                    name: manifest.name.clone(),
                    version: manifest.version.clone(),
                    path: self.dir.join(&manifest.id).display().to_string(),
                    enabled: manifest.enabled,
                    running: state.is_some(),
                    pid: state.and_then(|state| state.pid),
                    started_at: state.map(|state| state.started_at),
                    hooks: manifest.hooks.clone(),
                }
            })
            .collect()
    }

    pub async fn start_all(&self) -> laravel::Result<()> {
        for manifest in self.load_manifests() {
            if manifest.enabled && manifest.auto_start {
                if let Err(error) = self.start(&manifest.id).await {
                    self.log
                        .error(
                            "plugin",
                            &format!("启动插件 {} 失败：{}", manifest.id, error),
                        )
                        .await;
                }
            }
        }

        Ok(())
    }

    pub async fn start(&self, id: &str) -> laravel::Result<()> {
        let manifest = self
            .load_manifests()
            .into_iter()
            .find(|manifest| manifest.id == id)
            .ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    format!("plugin {id} not found"),
                )
            })?;

        let mut running = self.running.lock().await;
        if running.contains_key(id) {
            return Ok(());
        }
        if manifest.entry.is_empty() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!("plugin {id} has empty entry"),
            )
            .into());
        }

        let directory = self.dir.join(id);
        let mut command = Command::new(&manifest.entry[0]);
        command
            .args(&manifest.entry[1..])
            .current_dir(&directory)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());

        let mut child = command.spawn()?;
        let stdin = child.stdin.take().expect("plugin stdin");
        let stdout = child.stdout.take().expect("plugin stdout");
        let stderr = child.stderr.take();
        let pid = child.id();
        let started_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_secs())
            .unwrap_or(0);
        let stdin = Arc::new(Mutex::new(stdin));

        let log = self.log.clone();
        let plugin_id = id.to_string();
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let Ok(value) = serde_json::from_str::<serde_json::Value>(&line) else {
                    continue;
                };

                if value.get("method").is_none() {
                    continue;
                }

                match value.get("method").and_then(|method| method.as_str()).unwrap_or("") {
                    "log" => {
                        let params = value.get("params").cloned().unwrap_or_default();
                        let level = params
                            .get("level")
                            .and_then(|level| level.as_str())
                            .unwrap_or("info")
                            .to_string();
                        let message = params
                            .get("message")
                            .and_then(|message| message.as_str())
                            .unwrap_or("")
                            .to_string();
                        log.write(&level, &plugin_id, &message, params).await;
                    }
                    "ready" => {
                        log.info(&plugin_id, "plugin ready").await;
                    }
                    _ => {}
                }
            }
        });

        let log = self.log.clone();
        let plugin_id = id.to_string();
        if let Some(stderr) = stderr {
            tokio::spawn(async move {
                let mut lines = BufReader::new(stderr).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    log.debug(&plugin_id, &format!("[stderr] {line}")).await;
                }
            });
        }

        let initialize = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "id": id,
                "core": format!("hyper-bot/{}", env!("CARGO_PKG_VERSION")),
                "protocol": "satori",
            }
        });
        {
            let mut guard = stdin.lock().await;
            let _ = guard.write_all(format!("{initialize}\n").as_bytes()).await;
        }

        running.insert(
            id.to_string(),
            RunningPlugin {
                child,
                stdin,
                started_at,
                pid,
            },
        );

        self.log.info("plugin", &format!("插件 {id} 已启动")).await;

        Ok(())
    }

    pub async fn stop(&self, id: &str) -> laravel::Result<()> {
        let mut running = self.running.lock().await;
        let Some(mut plugin) = running.remove(id) else {
            return Ok(());
        };

        {
            let mut stdin = plugin.stdin.lock().await;
            let _ = stdin
                .write_all(b"{\"jsonrpc\":\"2.0\",\"method\":\"shutdown\"}\n")
                .await;
        }

        match tokio::time::timeout(Duration::from_secs(2), plugin.child.wait()).await {
            Ok(_) => {}
            Err(_) => {
                let _ = plugin.child.start_kill();
            }
        }

        self.log.info("plugin", &format!("插件 {id} 已停止")).await;

        Ok(())
    }

    pub async fn reload(&self, id: Option<&str>) -> laravel::Result<()> {
        match id {
            Some(id) => {
                self.stop(id).await?;
                self.start(id).await
            }
            None => {
                let ids: Vec<String> = self.running.lock().await.keys().cloned().collect();
                for id in &ids {
                    let _ = self.stop(id).await;
                }
                self.start_all().await
            }
        }
    }

    pub async fn broadcast_event(&self, event: serde_json::Value) {
        let payload = serde_json::json!({
            "jsonrpc": "2.0",
            "method": "event",
            "params": event,
        });
        let line = format!("{payload}\n");

        let running = self.running.lock().await;
        for (id, plugin) in running.iter() {
            let mut stdin = plugin.stdin.lock().await;
            let guard = &mut *stdin;
            if let Err(error) = guard.write_all(line.as_bytes()).await {
                tracing::warn!(plugin = %id, error = %error, "plugin event write failed");
            }
        }
    }

    pub async fn take_pending(&self) -> Vec<serde_json::Value> {
        std::mem::take(&mut *self.pending.lock().await)
    }

    pub async fn stop_all(&self) {
        let ids: Vec<String> = self.running.lock().await.keys().cloned().collect();
        for id in &ids {
            let _ = self.stop(id).await;
        }
    }
}
