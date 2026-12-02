//! Msg 杂项插件（迁移自 legacy Msg.php）：
//! - 报表 / 宝宝 / 宝贝
//! - 奶龙 / 龙图 / 柴郡 表情包
//! - 访问 <url>
//! - 镜像 / 滚（需要消息里带图片）
//!
//! 未迁移：douyin 解析、幻影坦克双图、合并转发（后续补）。

use base64::Engine;
use hyper_plugin_sdk::{Hyper, Session, export_plugin};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
struct Config {
    #[serde(default)]
    report_key: String,
    #[serde(default = "default_report_url")]
    report_url: String,
}

fn default_report_url() -> String {
    "https://oiapi.net/v1/admin/reports/summary?days=7".to_string()
}

fn action_text(text: impl Into<String>) -> String {
    json!({"type": "reply", "content": text.into()}).to_string()
}

fn action_image(src: &str) -> String {
    json!({"type": "reply", "content": format!(r#"<img src="{}"/>"#, src)}).to_string()
}

fn first_image(session: &Session) -> Option<String> {
    session
        .elements
        .iter()
        .find(|element| element.kind == "img")
        .and_then(|element| element.attr("src"))
        .map(str::to_string)
}

fn report(hyper: &Hyper, config: &Config) -> String {
    if config.report_key.is_empty() {
        return action_text("未配置 report_key（data/plugins/msg/config.json）");
    }

    match hyper.http_get_with_headers(&config.report_url, &[("x-api-key", config.report_key.as_str())]) {
        Ok(body) => {
            let value: serde_json::Value = serde_json::from_str(&body).unwrap_or(serde_json::Value::Null);
            let message = value
                .get("data")
                .and_then(|data| data.get("message"))
                .and_then(|message| message.as_str())
                .unwrap_or("报表接口没有返回 message");
            action_text(message)
        }
        Err(error) => action_text(format!("报表请求失败：{error}")),
    }
}

fn mirror(hyper: &Hyper, url: &str, right: bool) -> String {
    let endpoint = if right {
        "http://oiapi.net/api/MirrorImage?right=1"
    } else {
        "http://oiapi.net/api/MirrorImage"
    };

    match hyper.http_post_json_bytes(endpoint, json!({"url": url})) {
        Ok(bytes) => {
            let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
            action_image(&format!("data:image/png;base64,{encoded}"))
        }
        Err(error) => action_text(format!("镜像失败：{error}")),
    }
}

fn rotate(hyper: &Hyper, url: &str) -> String {
    match hyper.http_post_json_bytes("http://oiapi.net/api/FaceRotate", json!({"url": url, "type": "image"})) {
        Ok(bytes) => {
            let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
            action_image(&format!("data:image/png;base64,{encoded}"))
        }
        Err(error) => action_text(format!("滚动失败：{error}")),
    }
}

fn visit(hyper: &Hyper, url: &str) -> String {
    match hyper.http_get(url) {
        Ok(body) => {
            let trimmed: String = body.chars().take(800).collect();
            action_text(trimmed)
        }
        Err(error) => action_text(format!("访问失败：{error}")),
    }
}

fn handle(hyper: &Hyper, config: &Config, session: &Session) -> Option<String> {
    let text = session.stripped_content().trim();
    let lower = text.to_lowercase();

    if text == "报表" || text == "宝宝" || text == "宝贝" {
        return Some(report(hyper, config));
    }

    if matches!(lower.as_str(), "nailong" | "奶龙" | "宝批龙") {
        return Some(action_image("http://oiapi.net/api/FunBoxEmoji/nailong"));
    }

    if text == "龙图" {
        return Some(action_image("http://oiapi.net/api/FunBoxEmoji/"));
    }

    if lower.starts_with("柴郡") {
        return Some(action_image("http://oiapi.net/api/FunBoxEmoji/Cheshire"));
    }

    if let Some(url) = text.strip_prefix("访问 ") {
        return Some(visit(hyper, url.trim()));
    }

    if text.contains("镜像") {
        let Some(image) = first_image(session) else {
            return Some(action_text("请携带图片或回复图片"));
        };
        return Some(mirror(hyper, &image, lower.contains("right")));
    }

    if text == "滚" {
        let Some(image) = first_image(session) else {
            return Some(action_text("请携带图片或回复图片"));
        };
        return Some(rotate(hyper, &image));
    }

    None
}

fn apply(hyper: &mut Hyper) {
    hyper.help(
        "Msg 杂项（msg）\n触发词：报表 / 宝宝 / 宝贝；奶龙 / 龙图 / 柴郡；访问 <url>；镜像；滚。\n需要图片的命令请随消息带图。",
    );

    hyper.config_schema(json!({
        "type": "object",
        "properties": {
            "report_key": {
                "type": "string",
                "default": "",
                "description": "oiapi 报表接口的 x-api-key"
            },
            "report_url": {
                "type": "string",
                "default": "https://oiapi.net/v1/admin/reports/summary?days=7",
                "description": "报表接口地址"
            }
        }
    }));

    let config: Config = hyper.config().unwrap_or(Config {
        report_key: String::new(),
        report_url: default_report_url(),
    });
    let hyper_handle = hyper.clone();

    hyper.on_message(move |session| handle(&hyper_handle, &config, session));
}

export_plugin!(apply);
