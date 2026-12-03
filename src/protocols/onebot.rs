//! OneBot v11 协议插件（子进程）。
//!
//! 环境/配置：
//! - ONEBOT_WS_URL  默认 ws://127.0.0.1:3001
//! - ONEBOT_HTTP_URL 默认 http://127.0.0.1:3000
//! - ONEBOT_TOKEN   可选
//! 也可通过 data/plugins/onebot/config.json 提供 ws_url/http_url/token。

use std::time::Duration;

use futures_util::StreamExt;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;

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
        .map(str::to_string)
        .or_else(|| std::env::var(env).ok())
        .unwrap_or_else(|| default.to_string())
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

fn cq_to_xml(raw: &str) -> String {
    let mut output = String::new();
    let mut rest = raw;

    while let Some(start) = rest.find("[CQ:") {
        output.push_str(&xml_escape(&rest[..start]));
        let Some(end) = rest[start..].find(']') else {
            output.push_str(&xml_escape(&rest[start..]));
            return output;
        };
        let inner = &rest[start + 4..start + end];
        rest = &rest[start + end + 1..];

        let mut parts = inner.split(',');
        let kind = parts.next().unwrap_or("");
        let mut fields = std::collections::HashMap::new();
        for part in parts {
            if let Some((key, value)) = part.split_once('=') {
                fields.insert(key, value);
            }
        }

        match kind {
            "at" => {
                if let Some(qq) = fields.get("qq") {
                    output.push_str(&format!(r#"<at id="{qq}"/>"#));
                }
            }
            "image" => {
                if let Some(url) = fields.get("url").or_else(|| fields.get("file")) {
                    output.push_str(&format!(r#"<img src="{}"/>"#, xml_escape(url)));
                }
            }
            "face" => output.push_str("[表情]"),
            _ => {}
        }
    }

    output.push_str(&xml_escape(rest));
    output
}

fn onebot_content(event: &Value) -> String {
    if let Some(message) = event.get("message").and_then(|message| message.as_array()) {
        let mut html = String::new();
        for segment in message {
            let kind = segment.get("type").and_then(|kind| kind.as_str()).unwrap_or("");
            let data = segment.get("data").cloned().unwrap_or_else(|| json!({}));
            match kind {
                "text" => {
                    if let Some(text) = data.get("text").and_then(|text| text.as_str()) {
                        html.push_str(&xml_escape(text));
                    }
                }
                "at" => {
                    if let Some(qq) = data.get("qq").and_then(|qq| qq.as_str()) {
                        html.push_str(&format!(r#"<at id="{qq}"/>"#));
                    }
                }
                "image" => {
                    if let Some(url) = data
                        .get("url")
                        .or_else(|| data.get("file"))
                        .and_then(|url| url.as_str())
                    {
                        html.push_str(&format!(r#"<img src="{}"/>"#, xml_escape(url)));
                    }
                }
                "face" => html.push_str("[表情]"),
                "reply" => {}
                "forward" => html.push_str("[合并转发]"),
                "json" | "xml" => html.push_str("[卡片]"),
                _ => {}
            }
        }
        return format!("<message>{html}</message>");
    }

    let raw = event.get("raw_message").and_then(|raw| raw.as_str()).unwrap_or("");
    format!("<message>{}</message>", cq_to_xml(raw))
}

fn satori_event(event: &Value) -> Option<Value> {
    if event.get("post_type").and_then(|value| value.as_str()) != Some("message") {
        return None;
    }

    let self_id = event
        .get("self_id")
        .and_then(|value| value.as_i64())
        .unwrap_or(0)
        .to_string();
    let user_id = event
        .get("user_id")
        .and_then(|value| value.as_i64())
        .unwrap_or(0)
        .to_string();
    let group_id = event.get("group_id").and_then(|value| value.as_i64());
    let message_id = event
        .get("message_id")
        .map(|value| value.to_string())
        .unwrap_or_default();
    let sender_name = event
        .get("sender")
        .and_then(|sender| sender.get("card").or_else(|| sender.get("nickname")))
        .and_then(|name| name.as_str())
        .unwrap_or(&user_id)
        .to_string();

    let (channel_id, channel_type, guild_id) = match group_id {
        Some(group_id) => (format!("group:{group_id}"), 0, group_id.to_string()),
        None => (format!("private:{user_id}"), 1, String::new()),
    };

    Some(json!({
        "type": "message-created",
        "login": {"platform": "qq", "user": {"id": self_id}},
        "channel": {"id": channel_id, "type": channel_type},
        "guild": {"id": guild_id},
        "user": {"id": user_id, "name": sender_name},
        "message": {"id": message_id, "content": onebot_content(event)},
    }))
}

fn to_segments(content: &str) -> Vec<Value> {
    let mut segments = Vec::new();
    let mut rest = content;
    let mut text = String::new();

    let flush = |text: &mut String, segments: &mut Vec<Value>| {
        if !text.is_empty() {
            segments.push(json!({"type": "text", "data": {"text": std::mem::take(text)}}));
        }
    };

    while let Some(start) = rest.find('<') {
        text.push_str(&xml_unescape(&rest[..start]));
        let Some(end) = rest[start..].find('>') else {
            text.push_str(&xml_unescape(&rest[start..]));
            rest = "";
            break;
        };
        let inner = rest[start + 1..start + end].trim_end_matches('/').trim();
        rest = &rest[start + end + 1..];

        if inner.starts_with('/') {
            continue;
        }

        let mut parts = inner.splitn(2, char::is_whitespace);
        let kind = parts.next().unwrap_or("");
        let attrs_text = parts.next().unwrap_or("");
        let mut attrs = std::collections::HashMap::new();
        for part in attrs_text.split_whitespace() {
            if let Some((key, value)) = part.split_once('=') {
                attrs.insert(key, value.trim_matches('"').trim_matches('\''));
            }
        }

        match kind {
            "at" => {
                flush(&mut text, &mut segments);
                let id = attrs.get("id").copied().unwrap_or("");
                if !id.is_empty() {
                    segments.push(json!({"type": "at", "data": {"qq": id}}));
                }
            }
            "img" => {
                flush(&mut text, &mut segments);
                let src = attrs.get("src").copied().unwrap_or("");
                if !src.is_empty() {
                    segments.push(json!({"type": "image", "data": {"file": src}}));
                }
            }
            "br" => text.push('\n'),
            "message" | "p" | "quote" | "author" => {}
            _ => {}
        }
    }

    text.push_str(&xml_unescape(rest));
    flush(&mut text, &mut segments);
    segments
}

async fn emit_event(event: Value) {
    let line = json!({"jsonrpc": "2.0", "method": "event", "params": event});
    let mut stdout = tokio::io::stdout();
    let _ = stdout.write_all(format!("{line}\n").as_bytes()).await;
    let _ = stdout.flush().await;
}

async fn send_message(
    client: &reqwest::Client,
    http_url: &str,
    token: &str,
    channel_id: &str,
    content: &str,
) -> Result<Value, String> {
    let segments = to_segments(content);

    let (endpoint, body) = if let Some(group_id) = channel_id.strip_prefix("group:") {
        (
            "send_group_msg",
            json!({"group_id": group_id.parse::<i64>().unwrap_or(0), "message": segments}),
        )
    } else if let Some(user_id) = channel_id.strip_prefix("private:") {
        (
            "send_private_msg",
            json!({"user_id": user_id.parse::<i64>().unwrap_or(0), "message": segments}),
        )
    } else {
        return Err(format!("unsupported channel: {channel_id}"));
    };

    let mut request = client
        .post(format!("{}/{}", http_url.trim_end_matches('/'), endpoint))
        .json(&body);
    if !token.is_empty() {
        request = request.header("Authorization", format!("Bearer {token}"));
    }

    let response = request.send().await.map_err(|error| error.to_string())?;
    let value: Value = response.json().await.map_err(|error| error.to_string())?;

    if value.get("retcode").and_then(|code| code.as_i64()).unwrap_or(-1) != 0 {
        return Err(value
            .get("message")
            .or_else(|| value.get("wording"))
            .and_then(|message| message.as_str())
            .unwrap_or("onebot send failed")
            .to_string());
    }

    Ok(value)
}

async fn session(
    config: &Value,
    client: &reqwest::Client,
    ws_url: &str,
    http_url: &str,
    token: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let (ws, _) = connect_async(ws_url).await?;
    let (_, mut stream) = ws.split();
    let mut stdin = tokio::io::BufReader::new(tokio::io::stdin()).lines();

    eprintln!("onebot: connected {ws_url}");

    loop {
        tokio::select! {
            message = stream.next() => {
                match message {
                    Some(Ok(Message::Text(text))) => {
                        if let Ok(value) = serde_json::from_str::<Value>(&text)
                            && let Some(event) = satori_event(&value)
                        {
                            emit_event(event).await;
                        }
                    }
                    Some(Ok(Message::Binary(data))) => {
                        if let Ok(value) = serde_json::from_slice::<Value>(&data)
                            && let Some(event) = satori_event(&value)
                        {
                            emit_event(event).await;
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    _ => {}
                }
            }
            line = stdin.next_line() => {
                let Some(line) = line? else { break };
                let Ok(value) = serde_json::from_str::<Value>(&line) else { continue };
                let id = value.get("id").cloned().unwrap_or(Value::Null);
                let params = value.get("params").cloned().unwrap_or_else(|| json!({}));
                let channel_id = params.get("channel_id").and_then(|id| id.as_str()).unwrap_or("");
                let content = params.get("content").and_then(|content| content.as_str()).unwrap_or("");

                let response = match send_message(client, http_url, token, channel_id, content).await {
                    Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
                    Err(error) => json!({"jsonrpc": "2.0", "id": id, "error": {"message": error}}),
                };
                let mut stdout = tokio::io::stdout();
                let _ = stdout.write_all(format!("{response}\n").as_bytes()).await;
                let _ = stdout.flush().await;
            }
        }
    }

    let _ = config;
    Ok(())
}

pub async fn run() {
    println!(
        "{}",
        json!({"config_schema": {"type": "object", "properties": {
            "ws_url": {"type": "string", "default": "ws://127.0.0.1:3001", "description": "正向 WebSocket 地址"},
            "http_url": {"type": "string", "default": "http://127.0.0.1:3000", "description": "HTTP API 地址"},
            "token": {"type": "string", "default": "", "description": "OneBot token"}
        }}})
    );
    let _ = std::io::Write::flush(&mut std::io::stdout());

    let config = config();
    let ws_url = setting(&config, "ws_url", "ONEBOT_WS_URL", "ws://127.0.0.1:3001");
    let http_url = setting(&config, "http_url", "ONEBOT_HTTP_URL", "http://127.0.0.1:3000");
    let token = setting(&config, "token", "ONEBOT_TOKEN", "");
    let client = reqwest::Client::new();

    loop {
        if let Err(error) = session(&config, &client, &ws_url, &http_url, &token).await {
            eprintln!("onebot: {error}");
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_group_message() {
        let event = json!({
            "post_type": "message",
            "self_id": 10000,
            "group_id": 123,
            "user_id": 9,
            "message_id": 7,
            "raw_message": "hi",
            "sender": {"card": "小明"}
        });
        let satori = satori_event(&event).unwrap();
        assert_eq!(satori["channel"]["id"], "group:123");
        assert_eq!(satori["user"]["name"], "小明");
    }

    #[test]
    fn builds_at_and_image_segments() {
        let segments = to_segments(r#"<message><at id="1"/> hi <img src="https://x/y.png"/></message>"#);
        assert_eq!(segments.len(), 3);
        assert_eq!(segments[0]["type"], "at");
        assert_eq!(segments[2]["type"], "image");
    }
}
