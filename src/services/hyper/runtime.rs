use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use tokio::sync::mpsc;

use super::log::HyperLog;
use super::plugin::PluginHost;
use super::satori::SatoriClient;

#[derive(Clone)]
pub struct BotRuntime {
    pub log: HyperLog,
    pub plugins: Arc<PluginHost>,
    pub satori: Option<SatoriClient>,
    started: Arc<AtomicBool>,
}

impl BotRuntime {
    pub fn new(log: HyperLog, plugins: Arc<PluginHost>, satori: Option<SatoriClient>) -> Self {
        Self {
            log,
            plugins,
            satori,
            started: Arc::new(AtomicBool::new(false)),
        }
    }

    pub async fn start(&self) -> laravel::Result<()> {
        if self.started.swap(true, Ordering::SeqCst) {
            return Ok(());
        }

        self.log.info("runtime", "bot runtime starting").await;
        self.plugins.start_all().await?;

        if let Some(satori) = &self.satori {
            let (sender, mut receiver) = mpsc::channel::<serde_json::Value>(1024);
            let client = satori.clone();
            let _ = laravel::task::spawn(async move {
                client.run(sender).await;
            });

            let plugins = self.plugins.clone();
            let log = self.log.clone();
            let _ = laravel::task::spawn(async move {
                while let Some(event) = receiver.recv().await {
                    let kind = event
                        .get("type")
                        .and_then(|kind| kind.as_str())
                        .unwrap_or("unknown");
                    log.debug("satori", &format!("event: {kind}")).await;
                    plugins.broadcast_event(event).await;
                }
            });
        } else {
            self.log
                .warn("runtime", "HYPER_SATORI_ENDPOINT is empty; satori client disabled")
                .await;
        }

        self.log.info("runtime", "bot runtime started").await;

        Ok(())
    }
}
