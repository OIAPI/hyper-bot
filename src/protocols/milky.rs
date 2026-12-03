//! Milky 协议插件（子进程）。
//!
//! 环境/配置：
//! - MILKY_WS_URL   默认 ws://127.0.0.1:3010
//! - MILKY_HTTP_URL 默认 http://127.0.0.1:3010
//! - MILKY_TOKEN    可选
//! 也可通过 data/plugins/milky/config.json 提供 ws_url/http_url/token。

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

fn incoming_content(data: &Value) -> String {
    let mut html = String::new();

    if let Some(segments) = data.get("segments").and_then(|segments| segments.as_array()) {
        for segment in segments {
            let kind = segment.get("type").and_then(|kind| kind.as_str()).unwrap_or("");
            let data = segment.get("data").cloned().unwrap_or_else(|| json!({}));
            match kind {
                "text" => {
                    if let Some(text) = data.get("text").and_then(|text| text.as_str()) {
                        html.push_str(&xml_escape(text));
                    }
                }
                "mention" => {
                    let id = data.get("user_id").map(|id| id.to_string()).unwrap_or_default();
                    let name = data.get("name").and_then(|name| name.as_str()).unwrap_or("");
                    html.push_str(&format!(
                        r#"<at id="{}" name="{}"/>"#,
                        xml_escape(&id),
                        xml_escape(name)
                    ));
                }
                "mention_all" => html.push_str("@全体成员"),
                "image" => {
                    if let Some(url) = data.get("temp_url").and_then(|url| url.as_str()) {
                        html.push_str(&format!(r#"<img src="{}"/>"#, xml_escape(url)));
                    }
                }
                "face" | "market_face" => html.push_str("[表情]"),
                "record" => html.push_str("[语音]"),
                "video" => html.push_str("[视频]"),
                "file" => html.push_str("[文件]"),
                "forward" => html.push_str("[合并转发]"),
                _ => {}
            }
        }
    }

    format!("<message>{html}</message>")
}

fn sender_name(data: &Value) -> String {
    data.get("group_member")
        .and_then(|member| member.get("card").or_else(|| member.get("nickname")))
        .or_else(|| {
            data.get("friend")
                .and_then(|friend| friend.get("nickname").or_else(|| friend.get("remark")))
        })
        .and_then(|name| name.as_str())
        .map(str::to_string)
        .unwrap_or_else(|| data.get("sender_id").map(|id| id.to_string()).unwrap_or_default())
}

fn satori_event(event: &Value) -> Option<Value> {
    if event.get("event_type").and_then(|value| value.as_str()) != Some("message_receive") {
        return None;
    }

    let data = event.get("data")?;
    let self_id = event.get("self_id").map(|id| id.to_string()).unwrap_or_default();
    let scene = data
        .get("message_scene")
        .and_then(|scene| scene.as_str())
        .unwrap_or("friend");
    let peer_id = data.get("peer_id").map(|id| id.to_string()).unwrap_or_default();
    let sender_id = data.get("sender_id").map(|id| id.to_string()).unwrap_or_default();
    let message_seq = data.get("message_seq").map(|id| id.to_string()).unwrap_or_default();

    let (channel_id, channel_type, guild_id) = match scene {
        "group" => (format!("group:{peer_id}"), 0, peer_id.clone()),
        "temp" => (format!("private:{sender_id}"), 1, String::new()),
        _ => (format!("private:{peer_id}"), 1, String::new()),
    };

    Some(json!({
        "type": "message-created",
        "login": {"platform": "qq", "user": {"id": self_id}},
        "channel": {"id": channel_id, "type": channel_type},
        "guild": {"id": guild_id},
        "user": {"id": sender_id, "name": sender_name(data)},
        "message": {"id": message_seq, "content": incoming_content(data)},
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
                if let Some(id) = attrs.get("id")
                    && let Ok(user_id) = id.parse::<i64>()
                {
                    segments.push(json!({"type": "mention", "data": {"user_id": user_id}}));
                }
            }
            "img" => {
                flush(&mut text, &mut segments);
                if let Some(src) = attrs.get("src") {
                    segments.push(json!({"type": "image", "data": {"uri": src}}));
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
            "api/send_group_message",
            json!({"group_id": group_id.parse::<i64>().unwrap_or(0), "message": segments}),
        )
    } else if let Some(user_id) = channel_id.strip_prefix("private:") {
        (
            "api/send_private_message",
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
            .and_then(|message| message.as_str())
            .unwrap_or("milky send failed")
            .to_string());
    }

    Ok(value)
}

async fn session(
    client: &reqwest::Client,
    ws_url: &str,
    http_url: &str,
    token: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut url = format!("{}/event", ws_url.trim_end_matches('/'));
    if !token.is_empty() {
        url.push_str(&format!("?access_token={token}"));
    }

    let (ws, _) = connect_async(&url).await?;
    let (_, mut stream) = ws.split();
    let mut stdin = tokio::io::BufReader::new(tokio::io::stdin()).lines();

    eprintln!("milky: connected {url}");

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

    Ok(())
}

pub async fn run() {
    println!(
        "{}",
        json!({"config_schema": {"type": "object", "properties": {
            "ws_url": {"type": "string", "default": "ws://127.0.0.1:3010", "description": "Milky WebSocket 地址"},
            "http_url": {"type": "string", "default": "http://127.0.0.1:3010", "description": "Milky HTTP API 地址"},
            "token": {"type": "string", "default": "", "description": "Milky access_token"}
        }}})
    );
    let _ = std::io::Write::flush(&mut std::io::stdout());

    let config = config();
    let ws_url = setting(&config, "ws_url", "MILKY_WS_URL", "ws://127.0.0.1:3010");
    let http_url = setting(&config, "http_url", "MILKY_HTTP_URL", "http://127.0.0.1:3010");
    let token = setting(&config, "token", "MILKY_TOKEN", "");
    let client = reqwest::Client::new();

    loop {
        if let Err(error) = session(&client, &ws_url, &http_url, &token).await {
            eprintln!("milky: {error}");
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
            "event_type": "message_receive",
            "self_id": 1,
            "data": {
                "message_scene": "group",
                "peer_id": 2,
                "sender_id": 3,
                "message_seq": 4,
                "segments": [{"type": "text", "data": {"text": "hi"}}],
                "group_member": {"card": "小明"}
            }
        });
        let satori = satori_event(&event).unwrap();
        assert_eq!(satori["channel"]["id"], "group:2");
        assert_eq!(satori["user"]["name"], "小明");
        assert!(satori["message"]["content"].as_str().unwrap().contains("hi"));
    }

    #[test]
    fn builds_mention_and_image_segments() {
        let segments = to_segments(r#"<message><at id="5"/> hi <img src="https://x/y.png"/></message>"#);
        assert_eq!(segments[0]["type"], "mention");
        assert_eq!(segments[1]["data"]["text"], " hi ");
        assert_eq!(segments[2]["data"]["uri"], "https://x/y.png");
    }
}
