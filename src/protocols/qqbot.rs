//! QQ 官方机器人协议插件（QQ Bot API v2，WebSocket + Webhook）。
//!
//! 配置 data/plugins/qqbot/config.json：
//!   app_id / secret / mode("ws"|"webhook") / webhook_port / intents / api_base
//! 也支持环境变量 QQ_APP_ID / QQ_SECRET / QQ_MODE / QQ_WEBHOOK_PORT。

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::{
    Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::post,
};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
use tokio::sync::Mutex;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;

#[derive(Clone)]
struct Config {
    app_id: String,
    secret: String,
    mode: String,
    webhook_port: u16,
    intents: u64,
    api_base: String,
}

#[derive(Clone)]
struct Shared {
    config: Config,
    client: reqwest::Client,
    token: Arc<Mutex<Option<(String, Instant)>>>,
    replies: Arc<Mutex<HashMap<String, (String, Instant)>>>,
}

fn config() -> Value {
    std::env::var("HYPER_PLUGIN_CONFIG")
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_else(|| json!({}))
}

fn setting(config: &Value, key: &str, env: &str, default: &str) -> String {
    config
        .get(key)
        .and_then(|value| value.as_str())
        .filter(|value| !value.trim().is_empty())
        .map(str::to_string)
        .or_else(|| std::env::var(env).ok().filter(|value| !value.trim().is_empty()))
        .unwrap_or_else(|| default.to_string())
}

fn load_config() -> Config {
    let value = config();
    Config {
        app_id: setting(&value, "app_id", "QQ_APP_ID", ""),
        secret: setting(&value, "secret", "QQ_SECRET", ""),
        mode: setting(&value, "mode", "QQ_MODE", "ws").to_ascii_lowercase(),
        webhook_port: value
            .get("webhook_port")
            .and_then(|value| value.as_u64())
            .unwrap_or(8080) as u16,
        intents: value.get("intents").and_then(|value| value.as_u64()).unwrap_or(1 << 25),
        api_base: setting(&value, "api_base", "QQ_API_BASE", "https://api.bot.qq.com"),
    }
}

fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn xml_unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&amp;", "&")
}

fn plain_text(content: &str) -> String {
    let mut output = String::new();
    let mut rest = content;

    while let Some(start) = rest.find('<') {
        output.push_str(&xml_unescape(&rest[..start]));
        let Some(end) = rest[start..].find('>') else {
            output.push_str(&rest[start..]);
            return output;
        };
        let inner = rest[start + 1..start + end].trim_end_matches('/').trim();
        rest = &rest[start + end + 1..];

        if inner.starts_with('/') {
            continue;
        }
        let mut parts = inner.splitn(2, char::is_whitespace);
        let kind = parts.next().unwrap_or("");
        let attrs = parts.next().unwrap_or("");
        let mut id = "";
        let mut src = "";
        for part in attrs.split_whitespace() {
            if let Some((key, value)) = part.split_once('=') {
                let value = value.trim_matches('"').trim_matches('\'');
                if key == "id" {
                    id = value;
                } else if key == "src" {
                    src = value;
                }
            }
        }
        match kind {
            "at" => {
                if !id.is_empty() {
                    output.push('@');
                    output.push_str(id);
                }
            }
            "img" => output.push_str("[图片]"),
            "br" | "p" => output.push('\n'),
            _ => {}
        }
        let _ = src;
    }

    output.push_str(&xml_unescape(rest));
    output.trim().to_string()
}

fn seed_from_secret(secret: &str) -> [u8; 32] {
    let mut seed = Vec::new();
    while seed.len() < 32 {
        seed.extend_from_slice(secret.as_bytes());
    }
    seed.truncate(32);
    let mut output = [0u8; 32];
    output.copy_from_slice(&seed);
    output
}

fn verify_signature(secret: &str, timestamp: &str, body: &[u8], signature_hex: &str) -> bool {
    if secret.is_empty() {
        return false;
    }
    let Ok(signature) = hex::decode(signature_hex) else {
        return false;
    };
    let Ok(signature) = Signature::from_slice(&signature) else {
        return false;
    };
    let signing = SigningKey::from_bytes(&seed_from_secret(secret));
    let mut message = timestamp.as_bytes().to_vec();
    message.extend_from_slice(body);

    signing.verifying_key().verify(&message, &signature).is_ok()
}

fn validation_signature(secret: &str, event_ts: &str, plain_token: &str) -> String {
    let signing = SigningKey::from_bytes(&seed_from_secret(secret));
    let signature = signing.sign(format!("{event_ts}{plain_token}").as_bytes());
    hex::encode(signature.to_bytes())
}

async fn emit_event(event: Value) {
    let line = json!({"jsonrpc": "2.0", "method": "event", "params": event});
    let mut stdout = tokio::io::stdout();
    let _ = stdout.write_all(format!("{line}\n").as_bytes()).await;
    let _ = stdout.flush().await;
}

async fn access_token(shared: &Shared) -> Result<String, String> {
    {
        let cached = shared.token.lock().await;
        if let Some((token, expires_at)) = cached.as_ref()
            && *expires_at > Instant::now()
        {
            return Ok(token.clone());
        }
    }

    if shared.config.app_id.is_empty() || shared.config.secret.is_empty() {
        return Err("qqbot: app_id/secret 未配置".to_string());
    }

    let response = shared
        .client
        .post(format!("{}/app/getAppAccessToken", shared.config.api_base))
        .json(&json!({
            "appId": shared.config.app_id,
            "clientSecret": shared.config.secret,
        }))
        .send()
        .await
        .map_err(|error| error.to_string())?;
    let value: Value = response.json().await.map_err(|error| error.to_string())?;

    let Some(token) = value.get("access_token").and_then(|token| token.as_str()) else {
        return Err(value
            .get("message")
            .and_then(|message| message.as_str())
            .unwrap_or("获取 access_token 失败")
            .to_string());
    };

    let expires_in = value
        .get("expires_in")
        .and_then(|value| value.as_str())
        .and_then(|value| value.parse::<u64>().ok())
        .or_else(|| value.get("expires_in").and_then(|value| value.as_u64()))
        .unwrap_or(7200);

    *shared.token.lock().await = Some((
        token.to_string(),
        Instant::now() + Duration::from_secs(expires_in.saturating_sub(60)),
    ));

    Ok(token.to_string())
}

fn map_event(_config: &Config, t: &str, d: &Value, event_id: &str) -> Option<Value> {
    let (channel_id, channel_type, guild_id, user_id, user_name, role) = match t {
        "GROUP_AT_MESSAGE_CREATE" | "GROUP_MESSAGE_CREATE" => {
            let group = d.get("group_openid").and_then(|value| value.as_str()).unwrap_or("");
            let author = d.get("author").cloned().unwrap_or_else(|| json!({}));
            let uid = author
                .get("member_openid")
                .or_else(|| author.get("id"))
                .and_then(|value| value.as_str())
                .unwrap_or("");
            let name = author
                .get("username")
                .and_then(|value| value.as_str())
                .filter(|name| !name.is_empty())
                .unwrap_or(uid);
            let role = author
                .get("member_role")
                .and_then(|value| value.as_str())
                .unwrap_or("member");
            (
                format!("group:{group}"),
                0,
                group.to_string(),
                uid.to_string(),
                name.to_string(),
                role.to_string(),
            )
        }
        "C2C_MESSAGE_CREATE" => {
            let author = d.get("author").cloned().unwrap_or_else(|| json!({}));
            let uid = author
                .get("user_openid")
                .or_else(|| author.get("id"))
                .and_then(|value| value.as_str())
                .unwrap_or("");
            let name = author
                .get("username")
                .and_then(|value| value.as_str())
                .filter(|name| !name.is_empty())
                .unwrap_or(uid);
            (
                format!("private:{uid}"),
                1,
                String::new(),
                uid.to_string(),
                name.to_string(),
                "member".to_string(),
            )
        }
        "AT_MESSAGE_CREATE" | "MESSAGE_CREATE" => {
            let channel = d.get("channel_id").and_then(|value| value.as_str()).unwrap_or("");
            let guild = d.get("guild_id").and_then(|value| value.as_str()).unwrap_or("");
            let author = d.get("author").cloned().unwrap_or_else(|| json!({}));
            let uid = author.get("id").and_then(|value| value.as_str()).unwrap_or("");
            let name = author
                .get("username")
                .and_then(|value| value.as_str())
                .filter(|name| !name.is_empty())
                .unwrap_or(uid);
            (
                channel.to_string(),
                0,
                guild.to_string(),
                uid.to_string(),
                name.to_string(),
                "member".to_string(),
            )
        }
        _ => return None,
    };

    let text = d.get("content").and_then(|value| value.as_str()).unwrap_or("");
    let mut parts = Vec::new();
    if !text.trim().is_empty() {
        parts.push(xml_escape(text));
    }
    if let Some(attachments) = d.get("attachments").and_then(|value| value.as_array()) {
        for attachment in attachments {
            if let Some(url) = attachment.get("url").and_then(|value| value.as_str()) {
                parts.push(format!(r#"<img src="{}"/>"#, xml_escape(url)));
            }
        }
    }
    if parts.is_empty() {
        parts.push("[非文本消息]".to_string());
    }

    Some(json!({
        "type": "message-created",
        "login": {"platform": "qq", "user": {"id": _config.app_id.clone()}},
        "channel": {"id": channel_id, "type": channel_type},
        "guild": {"id": guild_id},
        "user": {"id": user_id, "name": user_name, "role": role},
        "message": {"id": event_id, "content": format!("<message>{}</message>", parts.join(" "))},
    }))
}

async fn send_message(shared: &Shared, channel_id: &str, content: &str) -> Result<Value, String> {
    let text = plain_text(content);
    let (path, mut body) = if let Some(group) = channel_id.strip_prefix("group:") {
        (
            format!("/v2/groups/{group}/messages"),
            json!({"content": text, "msg_type": 0}),
        )
    } else if let Some(user) = channel_id.strip_prefix("private:") {
        (
            format!("/v2/users/{user}/messages"),
            json!({"content": text, "msg_type": 0}),
        )
    } else {
        return Err(format!("unsupported channel: {channel_id}"));
    };

    if let Some((message_id, at)) = shared.replies.lock().await.get(channel_id).cloned()
        && at.elapsed() < Duration::from_secs(300)
    {
        body["msg_id"] = json!(message_id);
        body["msg_seq"] = json!(1);
    }

    let token = access_token(shared).await?;
    let response = shared
        .client
        .post(format!("{}{}", shared.config.api_base, path))
        .header("Authorization", format!("QQBot {token}"))
        .json(&body)
        .send()
        .await
        .map_err(|error| error.to_string())?;

    let value: Value = response.json().await.map_err(|error| error.to_string())?;
    if let Some(code) = value.get("code").and_then(|code| code.as_i64()) {
        return Err(value
            .get("message")
            .and_then(|message| message.as_str())
            .map(|message| format!("{message} ({code})"))
            .unwrap_or_else(|| format!("QQ API error {code}")));
    }

    Ok(value)
}

async fn handle_request(shared: &Shared, line: &str) {
    let Ok(value) = serde_json::from_str::<Value>(line) else {
        return;
    };
    let id = value.get("id").cloned().unwrap_or(Value::Null);
    let params = value.get("params").cloned().unwrap_or_else(|| json!({}));
    let channel_id = params.get("channel_id").and_then(|value| value.as_str()).unwrap_or("");
    let content = params.get("content").and_then(|value| value.as_str()).unwrap_or("");

    let response = match send_message(shared, channel_id, content).await {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
        Err(error) => json!({"jsonrpc": "2.0", "id": id, "error": {"message": error}}),
    };
    let mut stdout = tokio::io::stdout();
    let _ = stdout.write_all(format!("{response}\n").as_bytes()).await;
    let _ = stdout.flush().await;
}

async fn ws_session(shared: &Shared) -> Result<(), String> {
    let token = access_token(shared).await?;
    let response = shared
        .client
        .get(format!("{}/gateway", shared.config.api_base))
        .header("Authorization", format!("QQBot {token}"))
        .send()
        .await
        .map_err(|error| error.to_string())?;
    let gateway: Value = response.json().await.map_err(|error| error.to_string())?;
    let url = gateway
        .get("url")
        .and_then(|url| url.as_str())
        .ok_or("gateway 响应没有 url")?;

    let (ws, _) = connect_async(url).await.map_err(|error| error.to_string())?;
    let (mut write, mut read) = ws.split();
    let mut stdin = tokio::io::BufReader::new(tokio::io::stdin()).lines();
    let seq = Arc::new(Mutex::new(0i64));

    eprintln!("qqbot: connected {url}");

    let hello = read
        .next()
        .await
        .ok_or("ws closed before hello")?
        .map_err(|error| error.to_string())?;
    let hello: Value = match hello {
        Message::Text(text) => serde_json::from_str(&text).map_err(|error| error.to_string())?,
        _ => return Err("unexpected hello frame".to_string()),
    };
    let heartbeat = hello
        .get("d")
        .and_then(|d| d.get("heartbeat_interval"))
        .and_then(|value| value.as_u64())
        .unwrap_or(45_000);

    let identify = json!({
        "op": 2,
        "d": {
            "token": format!("QQBot {token}"),
            "intents": shared.config.intents,
            "shard": [0, 1],
            "properties": {"$os": "linux", "$browser": "hyper-bot", "$device": "hyper-bot"}
        }
    });
    write
        .send(Message::Text(identify.to_string().into()))
        .await
        .map_err(|error| error.to_string())?;

    let mut heartbeat_timer = tokio::time::interval(Duration::from_millis(heartbeat));
    heartbeat_timer.tick().await;

    loop {
        tokio::select! {
            _ = heartbeat_timer.tick() => {
                let seq = *seq.lock().await;
                let payload = if seq > 0 { json!({"op": 1, "d": seq}) } else { json!({"op": 1, "d": null}) };
                if write.send(Message::Text(payload.to_string().into())).await.is_err() {
                    break;
                }
            }
            message = read.next() => {
                let Some(Ok(message)) = message else { break };
                let text = match message {
                    Message::Text(text) => text.to_string(),
                    Message::Binary(data) => String::from_utf8_lossy(&data).to_string(),
                    Message::Close(_) => break,
                    _ => continue,
                };
                let Ok(value) = serde_json::from_str::<Value>(&text) else { continue };
                let op = value.get("op").and_then(|op| op.as_i64()).unwrap_or(-1);
                if let Some(s) = value.get("s").and_then(|s| s.as_i64()) {
                    *seq.lock().await = s;
                }

                match op {
                    0 => {
                        let t = value.get("t").and_then(|t| t.as_str()).unwrap_or("");
                        let d = value.get("d").cloned().unwrap_or_else(|| json!({}));
                        if t == "READY" {
                            eprintln!("qqbot: ready");
                            continue;
                        }
                        let event_id = value
                            .get("id")
                            .and_then(|id| id.as_str())
                            .unwrap_or("")
                            .to_string();
                        if let Some(event) = map_event(&shared.config, t, &d, &event_id) {
                            if let Some(channel) = event.get("channel").and_then(|channel| channel.get("id")).and_then(|id| id.as_str()) {
                                shared.replies.lock().await.insert(channel.to_string(), (event_id, Instant::now()));
                            }
                            emit_event(event).await;
                        }
                    }
                    7 | 9 => break,
                    11 => {}
                    _ => {}
                }
            }
            line = stdin.next_line() => {
                let Some(line) = line.map_err(|error| error.to_string())? else { break };
                handle_request(shared, &line).await;
            }
        }
    }

    Ok(())
}

#[derive(Clone)]
struct WebhookState {
    shared: Shared,
    emit_tx: tokio::sync::mpsc::Sender<Value>,
}

async fn webhook(State(state): State<WebhookState>, headers: HeaderMap, body: Bytes) -> impl IntoResponse {
    let Ok(value) = serde_json::from_slice::<Value>(&body) else {
        return (StatusCode::BAD_REQUEST, "invalid json".to_string());
    };

    if value.get("op").and_then(|op| op.as_i64()) == Some(13) {
        let data = value.get("d").cloned().unwrap_or_else(|| json!({}));
        let plain_token = data.get("plain_token").and_then(|value| value.as_str()).unwrap_or("");
        let event_ts = data.get("event_ts").and_then(|value| value.as_str()).unwrap_or("");
        let signature = validation_signature(&state.shared.config.secret, event_ts, plain_token);
        return (
            StatusCode::OK,
            json!({"plain_token": plain_token, "signature": signature}).to_string(),
        );
    }

    let signature = headers
        .get("x-signature-ed25519")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    let timestamp = headers
        .get("x-signature-timestamp")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");

    if !verify_signature(&state.shared.config.secret, timestamp, &body, signature) {
        return (StatusCode::UNAUTHORIZED, "invalid signature".to_string());
    }

    if value.get("op").and_then(|op| op.as_i64()) == Some(0) {
        let t = value.get("t").and_then(|t| t.as_str()).unwrap_or("");
        let d = value.get("d").cloned().unwrap_or_else(|| json!({}));
        let event_id = value.get("id").and_then(|id| id.as_str()).unwrap_or("").to_string();

        if let Some(event) = map_event(&state.shared.config, t, &d, &event_id) {
            if let Some(channel) = event
                .get("channel")
                .and_then(|channel| channel.get("id"))
                .and_then(|id| id.as_str())
            {
                state
                    .shared
                    .replies
                    .lock()
                    .await
                    .insert(channel.to_string(), (event_id, Instant::now()));
            }
            let _ = state.emit_tx.send(event).await;
        }
    }

    (StatusCode::OK, json!({"op": 12}).to_string())
}

async fn run_webhook(shared: Shared) {
    let (emit_tx, mut emit_rx) = tokio::sync::mpsc::channel::<Value>(256);
    tokio::spawn(async move {
        while let Some(event) = emit_rx.recv().await {
            emit_event(event).await;
        }
    });

    let app = Router::new()
        .route("/webhook/qqbot", post(webhook))
        .with_state(WebhookState {
            shared: shared.clone(),
            emit_tx,
        });

    let port = shared.config.webhook_port;
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port))
        .await
        .expect("bind webhook port");
    eprintln!("qqbot: webhook listening on 0.0.0.0:{port}/webhook/qqbot");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let mut stdin = tokio::io::BufReader::new(tokio::io::stdin()).lines();
    while let Some(line) = stdin.next_line().await.unwrap_or(None) {
        handle_request(&shared, &line).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verifies_roundtrip_signature() {
        let secret = "naOC0ocQE3shWLAfffVLB1rhYPG7";
        let body = br#"{ "op": 0,"d": {}, "t": "GATEWAY_EVENT_NAME"}"#;
        let timestamp = "1725442341";
        let signing = SigningKey::from_bytes(&seed_from_secret(secret));
        let mut message = timestamp.as_bytes().to_vec();
        message.extend_from_slice(body);
        let signature = hex::encode(signing.sign(&message).to_bytes());

        assert!(verify_signature(secret, timestamp, body, &signature));
    }

    #[test]
    fn signs_validation_example() {
        let secret = "DG5g3B4j9X2KOErG";
        let signature = validation_signature(secret, "1725442341", "Arq0D5A61EgUu4OxUvOp");

        assert_eq!(
            signature,
            "87befc99c42c651b3aac0278e71ada338433ae26fcb24307bdc5ad38c1adc2d01bcfcadc0842edac85e85205028a1132afe09280305f13aa6909ffc2d652c706"
        );
    }
}

pub async fn run() {
    println!(
        "{}",
        json!({"config_schema": {"type": "object", "properties": {
            "app_id": {"type": "string", "default": "", "description": "QQ 开放平台 AppID"},
            "secret": {"type": "string", "default": "", "description": "QQ 开放平台 AppSecret"},
            "mode": {"type": "string", "default": "ws", "description": "ws 或 webhook"},
            "webhook_port": {"type": "integer", "default": 8080, "description": "Webhook 监听端口"},
            "intents": {"type": "integer", "default": 33554432, "description": "事件订阅 intents"},
            "api_base": {"type": "string", "default": "https://api.bot.qq.com", "description": "API 地址"}
        }}})
    );
    let _ = std::io::Write::flush(&mut std::io::stdout());

    let config = load_config();
    if config.app_id.is_empty() || config.secret.is_empty() {
        eprintln!("qqbot: app_id/secret 未配置，插件等待配置");
    }

    let shared = Shared {
        config: config.clone(),
        client: reqwest::Client::new(),
        token: Arc::new(Mutex::new(None)),
        replies: Arc::new(Mutex::new(HashMap::new())),
    };

    if config.mode == "webhook" {
        run_webhook(shared).await;
        return;
    }

    loop {
        if let Err(error) = ws_session(&shared).await {
            eprintln!("qqbot: {error}");
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

#[cfg(test)]
mod mapping_tests {
    use super::*;

    fn test_config() -> Config {
        Config {
            app_id: "10000".to_string(),
            secret: String::new(),
            mode: "ws".to_string(),
            webhook_port: 0,
            intents: 1,
            api_base: "https://api.bot.qq.com".to_string(),
        }
    }

    #[test]
    fn maps_group_message() {
        let data = json!({
            "group_openid": "g1",
            "author": {"member_openid": "u1", "username": "小明"},
            "content": "hello"
        });
        let satori = map_event(&test_config(), "GROUP_AT_MESSAGE_CREATE", &data, "m1").unwrap();
        assert_eq!(satori["channel"]["id"], "group:g1");
        assert_eq!(satori["user"]["id"], "u1");
        assert!(satori["message"]["content"].as_str().unwrap().contains("hello"));
    }

    #[test]
    fn maps_c2c_message() {
        let data = json!({
            "author": {"user_openid": "u2", "username": "小红"},
            "content": "hi"
        });
        let satori = map_event(&test_config(), "C2C_MESSAGE_CREATE", &data, "m2").unwrap();
        assert_eq!(satori["channel"]["id"], "private:u2");
        assert_eq!(satori["channel"]["type"], 1);
    }
}
