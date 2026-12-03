//! Satori 协议插件（子进程）：连接 Satori SDK 的 WebSocket 事件与 HTTP API。
//!
//! core 通过 JSON-RPC 发送 send 请求；本进程把事件以 event 通知回传。
//! 环境变量：HYPER_SATORI_ENDPOINT / HYPER_SATORI_TOKEN / HYPER_SATORI_PLATFORM

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;
use tokio_tungstenite::{connect_async, tungstenite::Message};

pub async fn run() {
    println!(
        "{}",
        json!({"config_schema": {"type": "object", "properties": {
            "endpoint": {"type": "string", "default": "", "description": "Satori endpoint"},
            "token": {"type": "string", "default": "", "description": "Satori token"},
            "platform": {"type": "string", "default": "qq", "description": "平台标识"}
        }}})
    );
    let _ = std::io::Write::flush(&mut std::io::stdout());

    let plugin_config: serde_json::Value = std::env::var("HYPER_PLUGIN_CONFIG")
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_else(|| serde_json::json!({}));

    let pick = |key: &str, env: &str| -> Option<String> {
        plugin_config
            .get(key)
            .and_then(|value| value.as_str())
            .filter(|value| !value.trim().is_empty())
            .map(str::to_string)
            .or_else(|| std::env::var(env).ok().filter(|value| !value.trim().is_empty()))
    };

    let endpoint = pick("endpoint", "HYPER_SATORI_ENDPOINT").unwrap_or_default();
    let token = pick("token", "HYPER_SATORI_TOKEN").unwrap_or_default();
    let platform = pick("platform", "HYPER_SATORI_PLATFORM").unwrap_or_else(|| "qq".to_string());

    if endpoint.trim().is_empty() {
        eprintln!("satori-plugin: HYPER_SATORI_ENDPOINT is empty");
        std::process::exit(2);
    }

    let (sender, mut receiver) = mpsc::channel::<String>(1024);

    tokio::spawn(async move {
        let mut stdout = tokio::io::stdout();
        while let Some(line) = receiver.recv().await {
            if stdout.write_all(line.as_bytes()).await.is_err() {
                break;
            }
            let _ = stdout.flush().await;
        }
    });

    let stdin_sender = sender.clone();
    let stdin_endpoint = endpoint.clone();
    let stdin_token = token.clone();
    let stdin_platform = platform.clone();
    tokio::spawn(async move {
        stdin_loop(stdin_sender, stdin_endpoint, stdin_token, stdin_platform).await;
    });

    ws_loop(endpoint, token, sender).await;
}

async fn stdin_loop(sender: mpsc::Sender<String>, endpoint: String, token: String, platform: String) {
    let mut lines = BufReader::new(tokio::io::stdin()).lines();

    while let Ok(Some(line)) = lines.next_line().await {
        let Ok(value) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let id = value.get("id").cloned().unwrap_or(Value::Null);
        let method = value.get("method").and_then(|method| method.as_str()).unwrap_or("");

        match method {
            "initialize" => {
                send(&sender, json!({"jsonrpc":"2.0","id":id,"result":{"ok":true}})).await;
                log(&sender, "info", "satori plugin initialized").await;
            }
            "shutdown" => std::process::exit(0),
            "send" => {
                let params = value.get("params").cloned().unwrap_or(json!({}));
                match call_api(&endpoint, &token, &platform, "message.create", params).await {
                    Ok(result) => {
                        send(&sender, json!({"jsonrpc":"2.0","id":id,"result":result})).await;
                    }
                    Err(error) => {
                        send(
                            &sender,
                            json!({"jsonrpc":"2.0","id":id,"error":{"code":-1,"message":error}}),
                        )
                        .await;
                    }
                }
            }
            _ => {}
        }
    }
}

async fn ws_loop(endpoint: String, token: String, sender: mpsc::Sender<String>) {
    loop {
        let url = ws_url(&endpoint);

        match connect_async(url.as_str()).await {
            Ok((socket, _)) => {
                log(&sender, "info", &format!("satori websocket connected: {url}")).await;
                let (mut write, mut read) = socket.split();
                let identify = json!({
                    "op": 3,
                    "body": {
                        "token": if token.is_empty() { Value::Null } else { json!(token) },
                        "sn": null,
                    },
                });

                if write.send(Message::Text(identify.to_string().into())).await.is_err() {
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    continue;
                }

                let mut ticker = tokio::time::interval(Duration::from_secs(10));

                loop {
                    tokio::select! {
                        _ = ticker.tick() => {
                            if write.send(Message::Text(json!({"op":1}).to_string().into())).await.is_err() {
                                break;
                            }
                        }
                        message = read.next() => {
                            match message {
                                Some(Ok(Message::Text(text))) => {
                                    let Ok(value) = serde_json::from_str::<Value>(&text) else {
                                        continue;
                                    };
                                    match value.get("op").and_then(|op| op.as_i64()).unwrap_or(-1) {
                                        0 => {
                                            let body = value.get("body").cloned().unwrap_or(Value::Null);
                                            send(&sender, json!({"jsonrpc":"2.0","method":"event","params":body})).await;
                                        }
                                        4 => {
                                            let logins = value
                                                .get("body")
                                                .and_then(|body| body.get("logins"))
                                                .and_then(|logins| logins.as_array())
                                                .cloned()
                                                .unwrap_or_default();
                                            let summary = logins
                                                .iter()
                                                .map(|login| {
                                                    let platform = login
                                                        .get("platform")
                                                        .and_then(|platform| platform.as_str())
                                                        .unwrap_or("?");
                                                    let user = login
                                                        .get("user")
                                                        .and_then(|user| user.get("id"))
                                                        .and_then(|id| id.as_str())
                                                        .unwrap_or("?");
                                                    format!("{platform}:{user}")
                                                })
                                                .collect::<Vec<_>>()
                                                .join(", ");
                                            log(
                                                &sender,
                                                "info",
                                                &format!("satori ready, logins=[{summary}]"),
                                            )
                                            .await;
                                        }
                                        _ => {}
                                    }
                                }
                                Some(Ok(Message::Close(_))) | None => break,
                                Some(Err(error)) => {
                                    log(&sender, "warn", &format!("satori websocket error: {error}")).await;
                                    break;
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
            Err(error) => {
                log(&sender, "warn", &format!("satori connect failed: {error}")).await;
            }
        }

        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

async fn call_api(endpoint: &str, token: &str, platform: &str, method: &str, params: Value) -> Result<Value, String> {
    let url = format!("{}/v1/{method}", endpoint.trim_end_matches('/'));
    let client = reqwest::Client::new();
    let mut request = client
        .post(url)
        .header("Content-Type", "application/json")
        .header("Satori-Platform", platform)
        .json(&params);

    if !token.is_empty() {
        request = request.header("Authorization", format!("Bearer {token}"));
    }

    let response = request.send().await.map_err(|error| error.to_string())?;
    let status = response.status();
    let body: Value = response.json().await.unwrap_or(Value::Null);

    if status.is_success() {
        Ok(body)
    } else {
        Err(format!("HTTP {status}: {body}"))
    }
}

async fn send(sender: &mpsc::Sender<String>, value: Value) {
    let _ = sender.send(format!("{value}\n")).await;
}

async fn log(sender: &mpsc::Sender<String>, level: &str, message: &str) {
    send(
        sender,
        json!({
            "jsonrpc": "2.0",
            "method": "log",
            "params": {"level": level, "message": message},
        }),
    )
    .await;
}

fn ws_url(endpoint: &str) -> String {
    let mut base = endpoint.trim_end_matches('/').to_string();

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ws_url_converts_scheme_and_path() {
        assert_eq!(ws_url("https://example.com"), "wss://example.com/v1/events");
        assert_eq!(ws_url("http://example.com/v1/events"), "ws://example.com/v1/events");
    }
}
