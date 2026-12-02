use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use laravel::http::client;
use tokio::sync::mpsc;
use tokio_tungstenite::{connect_async, tungstenite::Message};

use super::log::HyperLog;

#[derive(Clone)]
pub struct SatoriClient {
    endpoint: String,
    token: Option<String>,
    log: HyperLog,
}

impl SatoriClient {
    pub fn new(endpoint: impl Into<String>, token: Option<String>, log: HyperLog) -> Self {
        Self {
            endpoint: endpoint.into(),
            token,
            log,
        }
    }

    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    pub async fn call(
        &self,
        resource: &str,
        method: &str,
        params: serde_json::Value,
    ) -> laravel::Result<serde_json::Value> {
        let url = format!(
            "{}/v1/{resource}.{method}",
            self.endpoint.trim_end_matches('/')
        );
        let mut request = client::post(url).accept_json();

        if let Some(token) = &self.token {
            request = request.token(token.as_str());
        }

        let response = request.json(params).await?;

        if response.failed() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Other,
                format!("satori {resource}.{method} -> HTTP {}", response.status()),
            )
            .into());
        }

        Ok(response.json::<serde_json::Value>()?)
    }

    pub async fn run(&self, events: mpsc::Sender<serde_json::Value>) {
        let url = self.ws_url();

        loop {
            match connect_async(url.as_str()).await {
                Ok((socket, _)) => {
                    self.log
                        .info("satori", &format!("websocket connected: {url}"))
                        .await;

                    let (mut write, mut read) = socket.split();
                    let identify = serde_json::json!({
                        "op": 3,
                        "body": {
                            "token": self.token,
                            "sn": null,
                        },
                    });

                    if write
                        .send(Message::Text(identify.to_string().into()))
                        .await
                        .is_err()
                    {
                        tokio::time::sleep(Duration::from_secs(5)).await;
                        continue;
                    }

                    let mut ticker = tokio::time::interval(Duration::from_secs(10));

                    loop {
                        tokio::select! {
                            _ = ticker.tick() => {
                                let ping = serde_json::json!({"op": 1});
                                if write.send(Message::Text(ping.to_string().into())).await.is_err() {
                                    break;
                                }
                            }
                            message = read.next() => {
                                match message {
                                    Some(Ok(Message::Text(text))) => {
                                        let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
                                            continue;
                                        };
                                        let op = value.get("op").and_then(|op| op.as_i64()).unwrap_or(-1);
                                        match op {
                                            0 => {
                                                let body = value.get("body").cloned().unwrap_or(value);
                                                if events.send(body).await.is_err() {
                                                    return;
                                                }
                                            }
                                            4 => {
                                                self.log.info("satori", "ready").await;
                                            }
                                            2 => {}
                                            _ => {}
                                        }
                                    }
                                    Some(Ok(Message::Close(_))) | None => break,
                                    Some(Err(error)) => {
                                        self.log
                                            .warn("satori", &format!("websocket error: {error}"))
                                            .await;
                                        break;
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                }
                Err(error) => {
                    self.log
                        .warn("satori", &format!("websocket connect failed: {error}"))
                        .await;
                }
            }

            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    }

    fn ws_url(&self) -> String {
        let mut base = self.endpoint.trim_end_matches('/').to_string();

        if let Some(rest) = base.strip_prefix("https://") {
            base = format!("wss://{rest}");
        } else if let Some(rest) = base.strip_prefix("http://") {
            base = format!("ws://{rest}");
        }

        if !base.ends_with("/v1/events") {
            base.push_str("/v1/events");
        }

        base
    }
}
