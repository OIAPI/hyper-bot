use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use hyper_plugin_sdk::elements;

use super::env_file;
use super::log::HyperLog;
use super::plugin::PluginHost;

#[derive(Clone)]
pub struct BotRuntime {
    pub log: HyperLog,
    pub plugins: Arc<PluginHost>,
    owners: Arc<std::sync::RwLock<Vec<String>>>,
    started: Arc<AtomicBool>,
}

impl BotRuntime {
    pub fn new(log: HyperLog, plugins: Arc<PluginHost>, owners: Vec<String>) -> Self {
        Self {
            log,
            plugins,
            owners: Arc::new(std::sync::RwLock::new(owners)),
            started: Arc::new(AtomicBool::new(false)),
        }
    }

    pub async fn start(&self) -> laravel::Result<()> {
        if self.started.swap(true, Ordering::SeqCst) {
            return Ok(());
        }

        self.log.info("runtime", "bot runtime starting").await;
        self.plugins.start_all().await?;

        // 每 30 秒按实际 RSS 检查一次插件内存边界。
        // 每 2 秒检测 .env 变化，热更新认证/主人/日志/内存限制等。
        let watch_log = self.log.clone();
        let watch_owners = self.owners.clone();
        let _ = laravel::task::spawn(async move {
            let mut last = Self::env_modified();
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                let current = Self::env_modified();
                if current.is_none() || current == last {
                    continue;
                }
                last = current;

                let values = env_file::read_env();
                env_file::apply_hot_env(&values);

                if let Some(owners) = values.get("HYPER_OWNERS")
                    && let Ok(mut current) = watch_owners.write()
                {
                    *current = owners
                        .split(',')
                        .map(str::trim)
                        .filter(|owner| !owner.is_empty())
                        .map(str::to_string)
                        .collect();
                }

                let max_bytes = values
                    .get("HYPER_LOG_MAX_BYTES")
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(10 * 1024 * 1024);
                let max_files = values
                    .get("HYPER_LOG_MAX_FILES")
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(5);
                watch_log.set_limits(max_bytes, max_files).await;
                if let Some(level) = values.get("HYPER_LOG_LEVEL") {
                    watch_log.set_level(level).await;
                }
                watch_log.info("settings", "检测到 .env 变化，已热加载").await;
            }
        });

        let monitor_plugins = self.plugins.clone();
        let monitor_log = self.log.clone();
        let _ = laravel::task::spawn(async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(30)).await;
                monitor_plugins.enforce_memory_limits().await;
                let usage = monitor_plugins.memory_usage().await;
                let total: u64 = usage.iter().map(|(_, _, rss)| rss).sum();
                if total > 0 {
                    monitor_log
                        .debug(
                            "plugin",
                            &format!("plugin rss: {} 个进程，合计 {} MB", usage.len(), total / 1024),
                        )
                        .await;
                }
            }
        });

        if let Some(mut actions) = self.plugins.take_actions().await {
            let plugins = self.plugins.clone();
            let log = self.log.clone();
            let _ = laravel::task::spawn(async move {
                while let Some(action) = actions.recv().await {
                    let kind = action
                        .action
                        .get("type")
                        .and_then(|kind| kind.as_str())
                        .unwrap_or("unknown");
                    log.info("plugin", &format!("action from {}: {kind}", action.plugin_id))
                        .await;

                    if kind != "reply" && kind != "send" {
                        continue;
                    }

                    let content = action
                        .action
                        .get("content")
                        .and_then(|content| content.as_str())
                        .unwrap_or("");
                    let channel = action
                        .action
                        .get("channel_id")
                        .and_then(|channel| channel.as_str())
                        .map(str::to_string)
                        .or_else(|| {
                            action.event.as_ref().and_then(|event| {
                                event
                                    .get("channel_id")
                                    .or_else(|| event.get("channel"))
                                    .and_then(|channel| {
                                        channel
                                            .as_str()
                                            .or_else(|| channel.get("id").and_then(|id| id.as_str()))
                                    })
                                    .map(str::to_string)
                            })
                        })
                        .unwrap_or_default();

                    let channel = channel.as_str();

                    if content.is_empty() || channel.is_empty() {
                        log.warn("plugin", "action missing content or channel_id").await;
                        continue;
                    }

                    let preferred = action
                        .event
                        .as_ref()
                        .and_then(|event| event.get("protocol"))
                        .and_then(|protocol| protocol.as_str());

                    match plugins
                        .send_to_protocol_from(
                            preferred,
                            "send",
                            serde_json::json!({
                                "channel_id": channel,
                                "content": format!("<message>{content}</message>"),
                            }),
                        )
                        .await
                    {
                        Ok(_) => log.info("plugin", "reply sent via protocol plugin").await,
                        Err(error) => {
                            log.warn("plugin", &format!("send failed: {error}")).await;
                        }
                    }
                }
            });
        }

        if let Some(mut events) = self.plugins.take_events().await {
            let plugins = self.plugins.clone();
            let log = self.log.clone();
            let owners = self.owners.clone();
            let _ = laravel::task::spawn(async move {
                while let Some(event) = events.recv().await {
                    let kind = event
                        .event
                        .get("type")
                        .and_then(|kind| kind.as_str())
                        .unwrap_or("unknown");
                    log.debug("runtime", &format!("event from {}: {kind}", event.plugin_id))
                        .await;
                    let owners = owners.read().map(|owners| owners.clone()).unwrap_or_default();
                    let session = Self::satori_session(&event.event, &owners);
                    plugins.broadcast_event(&event.plugin_id, session).await;
                }
            });
        }

        // 每 30 秒检查插件 data/ 磁盘配额。
        let quota_plugins = self.plugins.clone();
        let _ = laravel::task::spawn(async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(30)).await;
                quota_plugins.enforce_data_limits().await;
            }
        });

        // 插件崩溃自动重启：指数退避，60 秒稳定后重置计数。
        let supervisor_plugins = self.plugins.clone();
        let supervisor_log = self.log.clone();
        let _ = laravel::task::spawn(async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;

                for id in supervisor_plugins.reap_dead().await {
                    if !supervisor_plugins.should_restart(&id).await {
                        continue;
                    }

                    match supervisor_plugins.next_restart_delay(&id).await {
                        Some(delay) => {
                            supervisor_log
                                .warn(
                                    "plugin",
                                    &format!("插件 {id} 异常退出，{} 秒后自动重启", delay.as_secs()),
                                )
                                .await;
                            tokio::time::sleep(delay).await;

                            match supervisor_plugins.start(&id).await {
                                Ok(()) => {
                                    supervisor_log.info("plugin", &format!("插件 {id} 已自动重启")).await;
                                    let reset_plugins = supervisor_plugins.clone();
                                    let reset_id = id.clone();
                                    let _ = laravel::task::spawn(async move {
                                        tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                                        reset_plugins.reset_restart_stats(&reset_id).await;
                                    });
                                }
                                Err(error) => {
                                    supervisor_log
                                        .error("plugin", &format!("插件 {id} 自动重启失败：{error}"))
                                        .await;
                                }
                            }
                        }
                        None => {
                            supervisor_log
                                .error("plugin", &format!("插件 {id} 连续崩溃，已停止自动重启"))
                                .await;
                        }
                    }
                }
            }
        });

        self.log.info("runtime", "bot runtime started").await;

        Ok(())
    }

    /// Satori 事件 -> 插件 Session（扁平字段）。
    fn satori_session(event: &serde_json::Value, owners: &[String]) -> serde_json::Value {
        let login = event.get("login");
        let channel = event.get("channel");
        let user = event.get("user");
        let message = event.get("message");
        let user_id = user
            .and_then(|user| user.get("id"))
            .and_then(|id| id.as_str())
            .unwrap_or("");
        let role = if owners.iter().any(|owner| owner == user_id) {
            "owner"
        } else {
            "member"
        };
        let content = message
            .and_then(|message| message.get("content"))
            .and_then(|content| content.as_str())
            .unwrap_or("");
        let plain_text = elements::plain_text(content);
        let parsed_elements = elements::parse(content);
        let mentions: Vec<String> = parsed_elements
            .iter()
            .filter(|element| element.kind == "at")
            .filter_map(|element| element.attr("id").map(str::to_string))
            .collect();
        let self_name = login
            .and_then(|login| login.get("user"))
            .and_then(|user| user.get("name"))
            .and_then(|name| name.as_str())
            .unwrap_or("");
        let command_text = if self_name.is_empty() {
            plain_text.trim().to_string()
        } else {
            plain_text
                .trim()
                .strip_prefix(&format!("@{self_name}"))
                .unwrap_or(plain_text.trim())
                .trim_start()
                .to_string()
        };

        serde_json::json!({
            "platform": login
                .and_then(|login| login.get("platform"))
                .and_then(|platform| platform.as_str())
                .unwrap_or(""),
            "self_id": login
                .and_then(|login| login.get("user"))
                .and_then(|user| user.get("id"))
                .and_then(|id| id.as_str())
                .unwrap_or(""),
            "channel_id": channel
                .and_then(|channel| channel.get("id"))
                .and_then(|id| id.as_str())
                .unwrap_or(""),
            "guild_id": event
                .get("guild")
                .and_then(|guild| guild.get("id"))
                .and_then(|id| id.as_str())
                .unwrap_or(""),
            "user_id": user_id,
            "role": role,
            "user_name": user
                .and_then(|user| user.get("name"))
                .and_then(|name| name.as_str())
                .unwrap_or(""),
            "message_id": message
                .and_then(|message| message.get("id"))
                .and_then(|id| id.as_str())
                .unwrap_or(""),
            "content": content,
            "plain_text": plain_text,
            "command_text": command_text,
            "self_name": self_name,
            "mentions": mentions,
            "elements": parsed_elements,
            "is_direct": channel
                .and_then(|channel| channel.get("type"))
                .and_then(|kind| kind.as_i64())
                .unwrap_or(0) == 1,
            "event_type": event
                .get("type")
                .and_then(|kind| kind.as_str())
                .unwrap_or(""),
        })
    }

    fn env_modified() -> Option<std::time::SystemTime> {
        std::fs::metadata(".env")
            .ok()
            .and_then(|metadata| metadata.modified().ok())
    }

    pub fn set_owners(&self, owners: Vec<String>) {
        if let Ok(mut current) = self.owners.write() {
            *current = owners;
        }
    }

    pub async fn emit_synthetic_message(&self, channel_id: &str, user_id: &str, content: &str) {
        self.plugins
            .broadcast_event(
                "debug",
                serde_json::json!({
                    "platform": "debug",
                    "self_id": "0",
                    "channel_id": channel_id,
                    "user_id": user_id,
                    "content": content,
                    "plain_text": content,
                    "command_text": content,
                    "is_direct": true,
                    "role": "owner",
                }),
            )
            .await;
    }

    pub async fn send_message(&self, channel_id: &str, content: &str) -> laravel::Result<serde_json::Value> {
        self.plugins
            .send_to_protocol(
                "send",
                serde_json::json!({
                    "channel_id": channel_id,
                    "content": format!("<message>{content}</message>"),
                }),
            )
            .await
    }
}
