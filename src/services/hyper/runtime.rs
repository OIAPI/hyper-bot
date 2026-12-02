use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::log::HyperLog;
use super::plugin::PluginHost;

#[derive(Clone)]
pub struct BotRuntime {
    pub log: HyperLog,
    pub plugins: Arc<PluginHost>,
    started: Arc<AtomicBool>,
}

impl BotRuntime {
    pub fn new(log: HyperLog, plugins: Arc<PluginHost>) -> Self {
        Self {
            log,
            plugins,
            started: Arc::new(AtomicBool::new(false)),
        }
    }

    pub async fn start(&self) -> laravel::Result<()> {
        if self.started.swap(true, Ordering::SeqCst) {
            return Ok(());
        }

        self.log.info("runtime", "bot runtime starting").await;
        self.plugins.start_all().await?;

        if let Some(mut events) = self.plugins.take_events().await {
            let plugins = self.plugins.clone();
            let log = self.log.clone();
            let _ = laravel::task::spawn(async move {
                while let Some(event) = events.recv().await {
                    let kind = event
                        .event
                        .get("type")
                        .and_then(|kind| kind.as_str())
                        .unwrap_or("unknown");
                    log.debug("runtime", &format!("event from {}: {kind}", event.plugin_id))
                        .await;
                    plugins.broadcast_event(&event.plugin_id, event.event).await;
                }
            });
        }

        self.log.info("runtime", "bot runtime started").await;

        Ok(())
    }

    pub async fn send_message(
        &self,
        channel_id: &str,
        content: &str,
    ) -> laravel::Result<serde_json::Value> {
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
