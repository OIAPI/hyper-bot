use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{Mutex, mpsc, oneshot};

use super::log::HyperLog;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct PluginManifest {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub description: String,
    /// extension = 业务插件；protocol = 协议插件（如 satori）
    #[serde(default = "default_kind")]
    pub kind: String,
    #[serde(default)]
    pub protocol: Option<String>,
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

fn default_kind() -> String {
    "extension".to_string()
}

#[derive(Clone, Debug)]
pub struct PluginEvent {
    pub plugin_id: String,
    pub event: serde_json::Value,
}

#[derive(Clone, Debug)]
pub struct PluginAction {
    pub plugin_id: String,
    pub action: serde_json::Value,
    pub event: Option<serde_json::Value>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PluginStatus {
    pub id: String,
    pub name: String,
    pub version: String,
    pub kind: String,
    pub path: String,
    pub enabled: bool,
    pub running: bool,
    pub pid: Option<u32>,
    pub started_at: Option<u64>,
    pub hooks: Vec<String>,
}

struct RunningPlugin {
    manifest: PluginManifest,
    child: Child,
    stdin: Arc<Mutex<ChildStdin>>,
    started_at: u64,
    pid: Option<u32>,
}

pub struct PluginHost {
    dir: PathBuf,
    log: HyperLog,
    running: Arc<Mutex<HashMap<String, RunningPlugin>>>,
    events_tx: mpsc::Sender<PluginEvent>,
    events_rx: Arc<Mutex<Option<mpsc::Receiver<PluginEvent>>>>,
    actions_tx: mpsc::Sender<PluginAction>,
    actions_rx: Arc<Mutex<Option<mpsc::Receiver<PluginAction>>>>,
    pending: Arc<Mutex<HashMap<u64, oneshot::Sender<serde_json::Value>>>>,
    event_cache: Arc<Mutex<HashMap<u64, serde_json::Value>>>,
    next_id: Arc<AtomicU64>,
    next_event_id: Arc<AtomicU64>,
    enabled_overrides: Arc<std::sync::Mutex<HashMap<String, bool>>>,
    config_schemas: Arc<Mutex<HashMap<String, serde_json::Value>>>,
    ready_waiters: Arc<Mutex<HashMap<String, oneshot::Sender<()>>>>,
}

impl PluginHost {
    pub async fn new(dir: impl AsRef<Path>, log: HyperLog) -> laravel::Result<Self> {
        let dir = dir.as_ref().to_path_buf();
        tokio::fs::create_dir_all(&dir).await?;
        Self::ensure_builtin(&dir);

        let (events_tx, events_rx) = mpsc::channel(1024);
        let (actions_tx, actions_rx) = mpsc::channel(1024);
        let enabled_overrides = Self::load_state(&dir);

        Ok(Self {
            dir,
            log,
            running: Arc::new(Mutex::new(HashMap::new())),
            events_tx,
            events_rx: Arc::new(Mutex::new(Some(events_rx))),
            actions_tx,
            actions_rx: Arc::new(Mutex::new(Some(actions_rx))),
            pending: Arc::new(Mutex::new(HashMap::new())),
            event_cache: Arc::new(Mutex::new(HashMap::new())),
            next_id: Arc::new(AtomicU64::new(1)),
            next_event_id: Arc::new(AtomicU64::new(1)),
            enabled_overrides: Arc::new(std::sync::Mutex::new(enabled_overrides)),
            config_schemas: Arc::new(Mutex::new(HashMap::new())),
            ready_waiters: Arc::new(Mutex::new(HashMap::new())),
        })
    }

    pub fn dir(&self) -> &PathBuf {
        &self.dir
    }

    /// 首次启动时写入内置协议插件（Satori 默认开启，OneBot/Milky 默认关闭）。
    /// 已存在的 plugin.toml 不覆盖，避免丢掉用户配置。
    fn ensure_builtin(dir: &Path) {
        let builtins = [
            ("satori", "Satori Protocol", "satori", "satori-plugin"),
            ("onebot", "OneBot v11", "onebot", "onebot-plugin"),
            ("milky", "Milky", "milky", "milky-plugin"),
            ("qqbot", "QQ 官方机器人", "qqbot", "qqbot-plugin"),
        ];

        for (id, name, protocol, binary) in builtins {
            let plugin_dir = dir.join(id);
            let manifest_path = plugin_dir.join("plugin.toml");
            if manifest_path.exists() {
                continue;
            }

            if let Err(error) = std::fs::create_dir_all(&plugin_dir) {
                tracing::warn!(id, error = %error, "create builtin plugin dir failed");
                continue;
            }

            let manifest = format!(
                "id = {id:?}\nname = {name:?}\nversion = \"0.1.0\"\ndescription = \"builtin {protocol} protocol plugin\"\nkind = \"protocol\"\nprotocol = {protocol:?}\nentry = [\"bash\", \"run.sh\"]\nenabled = false\nauto_start = false\n"
            );
            let _ = std::fs::write(&manifest_path, manifest);

            let help_path = plugin_dir.join("help.txt");
            if !help_path.exists() {
                let help = match protocol {
                    "satori" => {
                        "Satori 协议（satori）\n配置 data/plugins/satori/config.json：endpoint/token/platform\n启用：plugin:enable satori"
                    }
                    "onebot" => {
                        "OneBot v11 协议（onebot）\n配置：ws_url（正向 WS）/ http_url（HTTP API）/ token\n启用：plugin:enable onebot"
                    }
                    "milky" => "Milky 协议（milky）\n配置：ws_url / http_url / token\n启用：plugin:enable milky",
                    _ => {
                        "QQ 官方机器人（qqbot）\n配置：app_id / secret / mode(ws|webhook) / webhook_port\n启用：plugin:enable qqbot"
                    }
                };
                let _ = std::fs::write(&help_path, help);
            }

            let config_path = plugin_dir.join("config.json");
            if !config_path.exists() {
                let defaults = match id {
                    "satori" => serde_json::json!({"endpoint": "", "token": "", "platform": "qq"}),
                    "onebot" => serde_json::json!({
                        "ws_url": "ws://127.0.0.1:3001",
                        "http_url": "http://127.0.0.1:3000",
                        "token": ""
                    }),
                    "milky" => serde_json::json!({
                        "ws_url": "ws://127.0.0.1:3010",
                        "http_url": "http://127.0.0.1:3010",
                        "token": ""
                    }),
                    _ => serde_json::json!({
                        "app_id": "",
                        "secret": "",
                        "mode": "ws",
                        "webhook_port": 8080,
                        "intents": 33554432,
                        "api_base": "https://api.bot.qq.com"
                    }),
                };
                let _ = std::fs::write(
                    &config_path,
                    serde_json::to_string_pretty(&defaults).unwrap_or_default(),
                );
            }

            let script = format!(
                "#!/usr/bin/env bash\nset -e\nDIR=\"$(cd \"$(dirname \"$0\")\" && pwd)\"\nBIN=\"$DIR\"\nif [ -n \"$HYPER_BIN_DIR\" ]; then BIN=\"$HYPER_BIN_DIR\"; fi\nexec \"$BIN/{binary}\"\n"
            );
            let run_path = plugin_dir.join("run.sh");
            let _ = std::fs::write(&run_path, script);
            let _ = std::fs::set_permissions(&run_path, std::os::unix::fs::PermissionsExt::from_mode(0o755));
        }
    }

    fn state_path(&self) -> PathBuf {
        self.dir
            .parent()
            .map(|parent| parent.join("plugins-state.json"))
            .unwrap_or_else(|| self.dir.join("plugins-state.json"))
    }

    fn load_state(dir: &Path) -> HashMap<String, bool> {
        let path = dir
            .parent()
            .map(|parent| parent.join("plugins-state.json"))
            .unwrap_or_else(|| dir.join("plugins-state.json"));
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str::<HashMap<String, bool>>(&text).ok())
            .unwrap_or_default()
    }

    fn persist_state(&self) -> bool {
        let Ok(state) = self.enabled_overrides.lock() else {
            return false;
        };
        std::fs::write(
            self.state_path(),
            serde_json::to_string_pretty(&*state).unwrap_or_else(|_| "{}".to_string()),
        )
        .is_ok()
    }

    pub async fn set_enabled(&self, id: &str, enabled: bool) -> laravel::Result<()> {
        if let Ok(mut state) = self.enabled_overrides.lock() {
            state.insert(id.to_string(), enabled);
        }
        self.persist_state();

        if enabled {
            self.start(id).await?;
        } else {
            self.stop(id).await?;
        }

        Ok(())
    }

    pub fn help(&self, id: &str) -> Option<String> {
        std::fs::read_to_string(self.dir.join(id).join("help.txt")).ok()
    }

    pub fn config_path(&self, id: &str) -> PathBuf {
        self.dir.join(id).join("config.json")
    }

    pub fn load_config(&self, id: &str) -> serde_json::Value {
        std::fs::read_to_string(self.config_path(id))
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_else(|| serde_json::json!({}))
    }

    pub fn save_config(&self, id: &str, value: &serde_json::Value) -> std::io::Result<()> {
        let path = self.config_path(id);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, serde_json::to_string_pretty(value).unwrap_or_default())
    }

    pub async fn config_schema(&self, id: &str) -> Option<serde_json::Value> {
        self.config_schemas.lock().await.get(id).cloned()
    }

    pub async fn take_events(&self) -> Option<mpsc::Receiver<PluginEvent>> {
        self.events_rx.lock().await.take()
    }

    pub async fn take_actions(&self) -> Option<mpsc::Receiver<PluginAction>> {
        self.actions_rx.lock().await.take()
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
                Some(mut manifest) => {
                    if let Ok(state) = self.enabled_overrides.lock()
                        && let Some(enabled) = state.get(&manifest.id)
                    {
                        manifest.enabled = *enabled;
                    }
                    manifests.push(manifest);
                }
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
                    kind: manifest.kind.clone(),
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
                        .error("plugin", &format!("启动插件 {} 失败：{}", manifest.id, error))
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
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, format!("plugin {id} not found")))?;

        let mut running = self.running.lock().await;
        if running.contains_key(id) {
            return Ok(());
        }
        if manifest.entry.is_empty() {
            return Err(
                std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("plugin {id} has empty entry")).into(),
            );
        }

        let directory = self.dir.join(id);
        let native = manifest.entry.len() == 1 && manifest.entry[0].ends_with(".so");
        let (program, args) = if native {
            let worker = std::env::var("HYPER_PLUGIN_WORKER").unwrap_or_else(|_| "hyper-plugin-worker".to_string());
            (worker, vec![directory.join(&manifest.entry[0]).display().to_string()])
        } else {
            (manifest.entry[0].clone(), manifest.entry[1..].to_vec())
        };

        let mut command = Command::new(&program);
        let config_path = directory.join("config.json");
        if let Ok(config) = std::fs::read_to_string(&config_path) {
            command.env("HYPER_PLUGIN_CONFIG", config);
        }
        if let Ok(exe) = std::env::current_exe()
            && let Some(parent) = exe.parent()
        {
            command.env("HYPER_BIN_DIR", parent);
        }

        command
            .args(&args)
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

        let ready_rx = if native {
            let (ready_tx, ready_rx) = oneshot::channel();
            self.ready_waiters.lock().await.insert(id.to_string(), ready_tx);
            Some(ready_rx)
        } else {
            None
        };

        let log = self.log.clone();
        let plugin_id = id.to_string();
        let events_tx = self.events_tx.clone();
        let actions_tx = self.actions_tx.clone();
        let pending = self.pending.clone();
        let event_cache = self.event_cache.clone();
        let config_schemas = self.config_schemas.clone();
        let ready_waiters = self.ready_waiters.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let Ok(value) = serde_json::from_str::<serde_json::Value>(&line) else {
                    continue;
                };

                if value.get("ready").is_some() {
                    let waiter = ready_waiters.lock().await.remove(&plugin_id);
                    if let Some(waiter) = waiter {
                        let _ = waiter.send(());
                    }
                    continue;
                }

                if let Some(schema) = value.get("config_schema").cloned() {
                    config_schemas.lock().await.insert(plugin_id.clone(), schema.clone());
                    log.info(&plugin_id, &format!("config schema: {schema}")).await;
                    continue;
                }

                if let Some(action) = value.get("action").cloned() {
                    let event_id = value.get("event_id").and_then(|id| id.as_u64());
                    let event = match event_id {
                        Some(event_id) => event_cache.lock().await.get(&event_id).cloned(),
                        None => None,
                    };
                    let _ = actions_tx
                        .send(PluginAction {
                            plugin_id: plugin_id.clone(),
                            action,
                            event,
                        })
                        .await;
                    continue;
                }

                if let Some(response_id) = value.get("id").and_then(|id| id.as_u64())
                    && let Some(payload) = value.get("result").cloned().or_else(|| value.get("error").cloned())
                {
                    let waiter = pending.lock().await.remove(&response_id);
                    if let Some(waiter) = waiter {
                        let _ = waiter.send(payload);
                    }
                    continue;
                }

                match value.get("method").and_then(|method| method.as_str()).unwrap_or("") {
                    "event" => {
                        let event = value.get("params").cloned().unwrap_or_default();
                        let _ = events_tx
                            .send(PluginEvent {
                                plugin_id: plugin_id.clone(),
                                event,
                            })
                            .await;
                    }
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
                    other => {
                        if !other.is_empty() {
                            log.debug(&plugin_id, &format!("unhandled plugin method: {other}"))
                                .await;
                        }
                    }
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
                "kind": manifest.kind,
                "native": native,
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
                manifest,
                child,
                stdin,
                started_at,
                pid,
            },
        );

        if let Some(ready_rx) = ready_rx {
            match tokio::time::timeout(Duration::from_secs(5), ready_rx).await {
                Ok(Ok(())) => {}
                _ => {
                    self.log.warn("plugin", &format!("插件 {id} 5 秒内未上报 ready")).await;
                }
            }
        }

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

    /// 把协议插件上报的事件转发给所有非协议插件。
    pub async fn broadcast_event(&self, origin: &str, event: serde_json::Value) {
        let event_id = self.next_event_id.fetch_add(1, Ordering::SeqCst);
        {
            let mut cache = self.event_cache.lock().await;
            cache.insert(event_id, event.clone());
            if cache.len() > 512
                && let Some(oldest) = cache.keys().min().copied()
            {
                cache.remove(&oldest);
            }
        }

        let payload = serde_json::json!({
            "jsonrpc": "2.0",
            "method": "event",
            "params": {
                "event_id": event_id,
                "session": event,
            },
        });
        let line = format!("{payload}\n");

        let running = self.running.lock().await;
        for (id, plugin) in running.iter() {
            if id == origin || plugin.manifest.kind == "protocol" {
                continue;
            }

            let mut stdin = plugin.stdin.lock().await;
            if let Err(error) = stdin.write_all(line.as_bytes()).await {
                tracing::warn!(plugin = %id, error = %error, "plugin event write failed");
            }
        }
    }

    /// 向协议插件发送请求（如消息发送）。
    pub async fn send_to_protocol(
        &self,
        method: &str,
        params: serde_json::Value,
    ) -> laravel::Result<serde_json::Value> {
        let protocol_id = {
            let running = self.running.lock().await;
            running
                .iter()
                .find(|(_, plugin)| plugin.manifest.kind == "protocol")
                .map(|(id, _)| id.clone())
        };

        let Some(protocol_id) = protocol_id else {
            return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "no protocol plugin is running").into());
        };

        self.send_request(&protocol_id, method, params).await
    }

    pub async fn send_request(
        &self,
        id: &str,
        method: &str,
        params: serde_json::Value,
    ) -> laravel::Result<serde_json::Value> {
        let request_id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (sender, receiver) = oneshot::channel();
        self.pending.lock().await.insert(request_id, sender);

        let payload = serde_json::json!({
            "jsonrpc": "2.0",
            "id": request_id,
            "method": method,
            "params": params,
        });

        {
            let running = self.running.lock().await;
            let Some(plugin) = running.get(id) else {
                self.pending.lock().await.remove(&request_id);
                return Err(
                    std::io::Error::new(std::io::ErrorKind::NotFound, format!("plugin {id} is not running")).into(),
                );
            };
            let mut stdin = plugin.stdin.lock().await;
            stdin.write_all(format!("{payload}\n").as_bytes()).await?;
        }

        match tokio::time::timeout(Duration::from_secs(15), receiver).await {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(_)) => Err(std::io::Error::new(std::io::ErrorKind::Other, "plugin response channel closed").into()),
            Err(_) => {
                self.pending.lock().await.remove(&request_id);
                Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    format!("plugin {id} did not respond to {method}"),
                )
                .into())
            }
        }
    }

    pub async fn stop_all(&self) {
        let ids: Vec<String> = self.running.lock().await.keys().cloned().collect();
        for id in &ids {
            let _ = self.stop(id).await;
        }
    }
}
