//! 漂流瓶插件（迁移自 legacy Bottle.php）。
//!
//! 用法：
//!   bottle -r / bottle random        随机捞一个
//!   bottle -f / bottle info          瓶子统计
//!   bottle -g <id>                   查看瓶子
//!   bottle -s -c <内容> [-n 昵称]     丢瓶子
//!   bottle -p <id> -c <内容> [-n 昵称] 回复瓶子
//!
//! 注意：旧版 get/random 用合并转发展示，这里改为普通文本。

use hyper_plugin_sdk::args::{Matches, Parser};
use hyper_plugin_sdk::{Hyper, Session, export_plugin};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
struct Config {
    #[serde(default = "default_api")]
    api_url: String,
}

fn default_api() -> String {
    "http://oiapi.net/api/DriftBottle".to_string()
}

fn action_text(text: impl Into<String>) -> String {
    json!({"type": "reply", "content": text.into()}).to_string()
}

fn parser() -> Parser {
    Parser::new("bottle")
        .flag("random", Some('r'), "随机捞一个")
        .flag("info", Some('f'), "瓶子统计")
        .string("get", Some('g'), "查看瓶子 ID")
        .flag("send", Some('s'), "丢瓶子")
        .string("name", Some('n'), "昵称")
        .string("content", Some('c'), "内容")
        .string("reply", Some('p'), "回复瓶子 ID")
        .string("id", Some('i'), "回复瓶子 ID")
        .positional("format")
}

fn nickname(matches: &Matches, session: &Session) -> String {
    matches
        .value("name")
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| session.user_name().to_string())
}

#[derive(Deserialize)]
struct ApiResponse {
    code: i64,
    #[serde(default)]
    message: String,
    data: Option<serde_json::Value>,
}

fn call(hyper: &Hyper, api: &str, path: &str, body: Option<serde_json::Value>) -> Result<ApiResponse, String> {
    let url = format!("{}{}", api.trim_end_matches('/'), path);

    let text = match body {
        Some(body) => hyper.http_post_json(&url, body)?,
        None => hyper.http_get(&url)?,
    };

    serde_json::from_str::<ApiResponse>(&text).map_err(|error| error.to_string())
}

fn format_bottle(data: &serde_json::Value) -> String {
    let id = data.get("id").and_then(|value| value.as_i64()).unwrap_or(0);
    let nickname = data.get("nickname").and_then(|value| value.as_str()).unwrap_or("");
    let content = data.get("content").and_then(|value| value.as_str()).unwrap_or("");
    let create_time = data.get("create_time").and_then(|value| value.as_str()).unwrap_or("");

    let mut lines = vec![
        "═══════════════".to_string(),
        format!("📝 帖子 # {id}"),
        format!("👤 作者: {nickname}"),
        format!("💬 内容: {content}"),
        format!("⏰ 时间: {create_time}"),
        "═══════════════".to_string(),
    ];

    if let Some(replies) = data.get("replies").and_then(|value| value.as_array()) {
        lines.push(format!("💭 共有回复 ({} 条):", replies.len()));
        for reply in replies {
            let nickname = reply.get("nickname").and_then(|value| value.as_str()).unwrap_or("");
            let content = reply.get("content").and_then(|value| value.as_str()).unwrap_or("");
            let create_time = reply.get("create_time").and_then(|value| value.as_str()).unwrap_or("");
            lines.push("───────────".to_string());
            lines.push(format!("👤 {nickname} 说："));
            lines.push(content.to_string());
            lines.push(format!("⏰ {create_time}"));
        }
    }

    lines.join("\n")
}

fn handle(hyper: &Hyper, config: &Config, session: &Session) -> Option<String> {
    let text = session.stripped_content().trim();
    let matches = match parser().parse(text) {
        Ok(matches) => matches,
        Err(error) => {
            return Some(action_text(format!("{error}\n\n{}", parser().help())));
        }
    };

    let positional = matches
        .positional(0)
        .map(|value| value.to_ascii_lowercase())
        .unwrap_or_default();

    if positional == "random" || positional == "r" || positional == "rand" || matches.flag("random") {
        return Some(match call(hyper, &config.api_url, "/random", None) {
            Ok(response) if response.code == 1 => match response.data.as_ref() {
                Some(data) => action_text(format_bottle(data)),
                None => action_text("接口没有返回瓶子"),
            },
            Ok(response) => action_text(response.message),
            Err(error) => action_text(format!("请求失败：{error}")),
        });
    }

    if positional == "info" || positional == "i" || positional == "f" || matches.flag("info") {
        return Some(match call(hyper, &config.api_url, "/info", None) {
            Ok(response) => action_text(response.message),
            Err(error) => action_text(format!("请求失败：{error}")),
        });
    }

    if let Some(id) = matches.value("get") {
        let Ok(id) = id.parse::<i64>() else {
            return Some(action_text("请输入正确的 id"));
        };
        if id < 0 {
            return Some(action_text("请输入正确的 id"));
        }

        return Some(match call(hyper, &config.api_url, "/get", Some(json!({"id": id}))) {
            Ok(response) if response.code == 1 => match response.data.as_ref() {
                Some(data) => action_text(format_bottle(data)),
                None => action_text("瓶子不存在"),
            },
            Ok(response) => action_text(response.message),
            Err(error) => action_text(format!("请求失败：{error}")),
        });
    }

    if matches.flag("send") {
        let Some(content) = matches.value("content") else {
            return Some(action_text("至少输入 content"));
        };
        let nickname = nickname(&matches, session);

        return Some(
            match call(
                hyper,
                &config.api_url,
                "/send",
                Some(json!({"nickname": nickname, "content": content})),
            ) {
                Ok(response) if response.code == 1 => {
                    let id = response
                        .data
                        .as_ref()
                        .and_then(|data| data.get("id"))
                        .and_then(|id| id.as_i64())
                        .unwrap_or(0);
                    action_text(format!("发送成功，请收好 id：{id}"))
                }
                Ok(response) => action_text(response.message),
                Err(error) => action_text(format!("请求失败：{error}")),
            },
        );
    }

    if let Some(reply_id) = matches.value("reply") {
        let id = if let Ok(id) = reply_id.parse::<i64>() {
            id
        } else {
            matches.int("id").unwrap_or(-1)
        };
        if id < 0 {
            return Some(action_text("请输入 id"));
        }

        let Some(content) = matches.value("content") else {
            return Some(action_text("至少输入 content"));
        };
        let nickname = nickname(&matches, session);

        return Some(
            match call(
                hyper,
                &config.api_url,
                "/reply",
                Some(json!({"id": id, "nickname": nickname, "content": content})),
            ) {
                Ok(response) if response.code == 1 => action_text(format!("回复发送成功，回复 id：{id}")),
                Ok(response) => action_text(response.message),
                Err(error) => action_text(format!("请求失败：{error}")),
            },
        );
    }

    Some(action_text(parser().help()))
}

fn apply(hyper: &mut Hyper) {
    hyper.help(
        "漂流瓶（bottle）\n用法：\n  bottle -r 随机捞一个\n  bottle -f 瓶子统计\n  bottle -g <id> 查看瓶子\n  bottle -s -c <内容> [-n 昵称] 丢瓶子\n  bottle -p <id> -c <内容> 回复瓶子",
    );

    hyper.config_schema(json!({
        "type": "object",
        "properties": {
            "api_url": {
                "type": "string",
                "default": "https://oiapi.net/api/DriftBottle",
                "description": "漂流瓶接口地址"
            }
        }
    }));

    let config: Config = hyper.config().unwrap_or(Config { api_url: default_api() });
    let hyper_handle = hyper.clone();

    hyper.command("bottle", "漂流瓶", move |session| {
        handle(&hyper_handle, &config, session)
    });
}

export_plugin!(apply);
