//! Msg 杂项插件（迁移自 legacy Msg.php）：
//! - 报表 / 宝宝 / 宝贝
//! - 奶龙 / 龙图 / 柴郡 表情包
//! - 访问 <url>
//! - 镜像 / 滚 / 幻影坦克（需要消息里带图片）
//! - douyin 链接解析
//!
//! 未迁移：合并转发、引用消息里的图片（需要 message.get）。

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
    #[serde(default = "default_douyin_url")]
    douyin_url: String,
    #[serde(default)]
    douyin_key: String,
}

fn default_douyin_url() -> String {
    "https://oiapi.net/api/DouYinAjax/".to_string()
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

fn images(session: &Session) -> Vec<String> {
    session
        .elements
        .iter()
        .filter(|element| element.kind == "img")
        .filter_map(|element| element.attr("src"))
        .map(str::to_string)
        .collect()
}

fn phantom(hyper: &Hyper, urls: &[String]) -> String {
    match hyper.http_post_json_bytes("http://oiapi.net/api/PhantomTank", json!({"urls": urls})) {
        Ok(bytes) => {
            let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
            action_image(&format!("data:image/png;base64,{encoded}"))
        }
        Err(error) => action_text(format!("幻影坦克失败：{error}")),
    }
}

fn douyin_url(text: &str) -> Option<&str> {
    for prefix in ["https://v.douyin.com/", "https://www.iesdouyin.com/share/"] {
        if let Some(start) = text.find(prefix) {
            let rest = &text[start..];
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            return Some(&rest[..end]);
        }
    }
    None
}

fn douyin(hyper: &Hyper, config: &Config, url: &str) -> String {
    let request = format!("{}?url={}", config.douyin_url.trim_end_matches('?'), url);
    let result = if config.douyin_key.is_empty() {
        hyper.http_get(&request)
    } else {
        hyper.http_get_with_headers(&request, &[("x-api-key", config.douyin_key.as_str())])
    };

    let body = match result {
        Ok(body) => body,
        Err(error) => return action_text(format!("douyin 请求失败：{error}")),
    };
    let value: serde_json::Value = match serde_json::from_str(&body) {
        Ok(value) => value,
        Err(error) => return action_text(format!("douyin 返回无法解析：{error}")),
    };
    if value.get("code").and_then(|code| code.as_i64()) != Some(1) {
        return action_text(
            value
                .get("message")
                .and_then(|message| message.as_str())
                .unwrap_or("douyin 解析失败"),
        );
    }

    let data = value.get("data").cloned().unwrap_or_else(|| json!({}));
    let text = |key: &str| data.get(key).and_then(|value| value.as_str()).unwrap_or("").to_string();

    let cover = text("cover");
    let desc = text("desc");
    let nickname = text("nickname");
    let share_url = text("share_url");
    let play_url = text("url");

    let mut content = String::new();
    if !cover.is_empty() {
        content.push_str(&format!(r#"<img src="{}"/>"#, cover));
    }
    if !desc.is_empty() {
        content.push_str(&format!("\n标题：{desc}"));
    }
    if !nickname.is_empty() {
        content.push_str(&format!("\n作者：{nickname}"));
    }
    if !share_url.is_empty() {
        content.push_str(&format!("\n在线地址：{share_url}"));
    }
    if !play_url.is_empty() {
        content.push_str(&format!("\n播放地址：{play_url}"));
    }

    if let Some(images) = data.get("images").and_then(|images| images.as_array()) {
        content.push_str(&format!("\n图集：{} 张", images.len()));
        for image in images.iter().take(3).filter_map(|image| image.as_str()) {
            content.push_str(&format!(r#"\n<img src="{image}"/>"#));
        }
    }

    if content.is_empty() {
        content = "douyin 解析成功，但没有可展示的内容".to_string();
    }

    json!({"type": "reply", "content": content}).to_string()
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
    match hyper.http_post_json_bytes("http://oiapi.net/api/Face_rotate", json!({"url": url, "type": "image"})) {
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

    if let Some(url) = douyin_url(text) {
        return Some(douyin(hyper, config, url));
    }

    if text.contains("幻影坦克") {
        let images = images(session);
        if images.len() < 2 {
            return Some(action_text("请携带两张图片"));
        }
        return Some(phantom(hyper, &images[..2]));
    }

    if text.contains("镜像") {
        let Some(image) = first_image(session) else {
            return Some(action_text("请携带图片或回复图片"));
        };
        return Some(mirror(hyper, &image, lower.contains("right")));
    }

    if text.contains("滚") {
        let Some(image) = first_image(session) else {
            return Some(action_text("请携带图片或回复图片"));
        };
        return Some(rotate(hyper, &image));
    }

    None
}

fn apply(hyper: &mut Hyper) {
    hyper.help(
        "Msg 杂项（msg）\n触发词：报表 / 宝宝 / 宝贝；奶龙 / 龙图 / 柴郡；访问 <url>；镜像；滚；幻影坦克；douyin 链接。\n需要图片的命令请随消息带图（幻影坦克需要两张）。",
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
            },
            "douyin_url": {
                "type": "string",
                "default": "https://oiapi.net/api/DouYinAjax/",
                "description": "douyin 解析接口地址"
            },
            "douyin_key": {
                "type": "string",
                "default": "",
                "description": "douyin 解析接口 x-api-key"
            }
        }
    }));

    let config: Config = hyper.config().unwrap_or(Config {
        report_key: String::new(),
        report_url: default_report_url(),
        douyin_url: default_douyin_url(),
        douyin_key: String::new(),
    });
    let hyper_handle = hyper.clone();

    hyper.on_message(move |session| handle(&hyper_handle, &config, session));
}

export_plugin!(apply);
