use std::collections::BTreeMap;

use laravel::container::Inject;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::services::hyper::runtime::BotRuntime;

const FIELDS: &[(&str, &str, bool)] = &[
    ("HYPER_DATA_DIR", "数据目录", true),
    ("HYPER_PLUGINS_DIR", "插件目录", true),
    ("HYPER_LOG_FILE", "日志文件", true),
    ("DATABASE_URL", "数据库连接", true),
    ("HYPER_OWNERS", "主人 ID（逗号分隔）", false),
    ("HYPER_AUTOSTART", "开机自动启动机器人", true),
    ("HYPER_DEFAULT_PROTOCOL", "默认协议（仅展示）", true),
    ("HYPER_SATORI_ENDPOINT", "Satori endpoint", true),
    ("HYPER_SATORI_TOKEN", "Satori token", true),
    ("HYPER_ADMIN_USER", "WebUI 用户名（Basic）", true),
    ("HYPER_ADMIN_PASSWORD", "WebUI 密码（Basic）", true),
    ("HYPER_ADMIN_TOKEN", "WebUI Bearer Token", true),
    ("HYPER_LOG_MAX_BYTES", "日志单文件上限（字节）", true),
    ("HYPER_LOG_MAX_FILES", "日志保留文件数", true),
    ("HYPER_MAX_PLUGINS", "插件数量上限", true),
    ("HYPER_PLUGIN_MEMORY_MB", "单插件内存上限（MB）", true),
    ("HYPER_PLUGIN_TOTAL_MEMORY_MB", "插件内存合计上限（MB）", true),
    ("HYPER_GITHUB_TOKEN", "GitHub Token（更新检查）", true),
];

pub fn read_env() -> BTreeMap<String, String> {
    let mut values = BTreeMap::new();
    let Ok(text) = std::fs::read_to_string(".env") else {
        return values;
    };
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            let value = value.trim().trim_matches('"').trim_matches('\'').to_string();
            values.insert(key.trim().to_string(), value);
        }
    }
    values
}

fn quote(value: &str) -> String {
    if value.is_empty() {
        return String::new();
    }
    if value
        .chars()
        .any(|ch| ch.is_whitespace() || ch == '#' || ch == '"' || ch == '\'')
    {
        format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        value.to_string()
    }
}

pub fn write_env(updates: &BTreeMap<String, String>) -> std::io::Result<()> {
    let path = std::path::Path::new(".env");
    let mut text = std::fs::read_to_string(path).unwrap_or_default();
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();

    for (key, value) in updates {
        let new_line = format!("{key}={}", quote(value));
        let mut replaced = false;
        for line in &mut lines {
            if line.trim_start().starts_with(&format!("{key}=")) {
                *line = new_line.clone();
                replaced = true;
                break;
            }
        }
        if !replaced {
            lines.push(new_line);
        }
    }

    text = lines.join("\n");
    if !text.ends_with('\n') {
        text.push('\n');
    }
    std::fs::write(path, text)
}

fn fields_json() -> Vec<Value> {
    let env = read_env();
    FIELDS
        .iter()
        .map(|(key, label, restart)| {
            json!({
                "key": key,
                "label": label,
                "value": env.get(*key).cloned().unwrap_or_default(),
                "restart": restart,
            })
        })
        .collect()
}

pub async fn show(runtime: Inject<BotRuntime>) -> Page {
    let fields = fields_json();
    let _ = runtime;

    inertia::render("Settings", props! { fields })
}

pub async fn index() -> Json<Value> {
    Json(json!({ "fields": fields_json() }))
}

pub async fn update(runtime: Inject<BotRuntime>, request: Request) -> laravel::Result<Json<Value>> {
    let updates: BTreeMap<String, String> = request.json()?;
    let mut accepted = BTreeMap::new();
    let mut restart_required = Vec::new();

    for (key, value) in updates {
        if let Some((_, _, restart)) = FIELDS.iter().find(|(field, _, _)| *field == key) {
            if *restart {
                restart_required.push(key.clone());
            }
            accepted.insert(key, value);
        }
    }

    if let Some(owners) = accepted.get("HYPER_OWNERS") {
        runtime.set_owners(
            owners
                .split(',')
                .map(str::trim)
                .filter(|owner| !owner.is_empty())
                .map(str::to_string)
                .collect(),
        );
    }

    write_env(&accepted)?;

    Ok(Json(json!({
        "ok": true,
        "restart_required": restart_required,
    })))
}

/// 设置单个 .env 变量（供 CLI / 首次启动使用）。
pub fn set_env_value(key: &str, value: &str) -> std::io::Result<()> {
    let mut updates = BTreeMap::new();
    updates.insert(key.to_string(), value.to_string());
    write_env(&updates)
}

pub async fn raw() -> Json<Value> {
    let content = std::fs::read_to_string(".env").unwrap_or_default();
    Json(json!({ "content": content }))
}

pub async fn save_raw(request: Request) -> laravel::Result<Json<Value>> {
    let value: Value = request.json()?;
    let content = value.get("content").and_then(|content| content.as_str()).unwrap_or("");

    if content.is_empty() {
        return Ok(Json(json!({ "ok": false, "message": "内容为空" })));
    }

    std::fs::write(".env", content)?;
    Ok(Json(json!({ "ok": true, "restart_required": true })))
}

pub async fn restart() -> laravel::Result<Json<Value>> {
    let exe = std::env::current_exe()?;
    let args: Vec<String> = std::env::args().skip(1).collect();

    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        let _ = std::process::Command::new(exe).args(args).spawn();
        std::process::exit(0);
    });

    Ok(Json(json!({ "ok": true })))
}
