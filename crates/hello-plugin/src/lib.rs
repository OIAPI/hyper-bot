use hyper_plugin_sdk::{Hyper, export_plugin};
use serde::Deserialize;

#[derive(Deserialize)]
struct Config {
    #[serde(default = "default_greeting")]
    greeting: String,
}

fn default_greeting() -> String {
    "你好".to_string()
}

fn apply(hyper: &mut Hyper) {
    hyper.help("你好示例（hello）\n用法：发送 hello 小明；发送 ping 得到 pong；发送 count 计数。");

    hyper.config_schema(serde_json::json!({
        "type": "object",
        "properties": {
            "greeting": {
                "type": "string",
                "default": "你好",
                "description": "打招呼用的话"
            }
        }
    }));

    let config: Config = hyper.config().unwrap_or(Config {
        greeting: default_greeting(),
    });
    let storage = hyper.storage();

    // 直接内容触发：用户发 "你好" 就回复（不需要命令前缀）。
    hyper.on_text("你好", "你好呀，{user_name}");

    hyper.on_message(move |session| {
        if session.stripped_content() == "ping" {
            return Some(r#"{"type":"reply","content":"pong"}"#.to_string());
        }

        if session.stripped_content() == "count" {
            let count = storage
                .get("count")
                .and_then(|value| value.parse::<u64>().ok())
                .unwrap_or(0)
                + 1;
            storage.set("count", &count.to_string());
            return Some(format!(r#"{{"type":"reply","content":"count={count}"}}"#));
        }

        None
    });

    let greeting = config.greeting.clone();
    hyper.command_with(
        "hello",
        "打个招呼",
        serde_json::json!({"cooldown_ms": 3000, "permission": "owner"}),
        move |session| {
            let name = session.stripped_content();
            let name = if name.is_empty() {
                session.user_name().to_string()
            } else {
                name.to_string()
            };
            Some(format!(r#"{{"type":"reply","content":"{}，{}"}}"#, greeting, name))
        },
    );
}

export_plugin!(apply);
