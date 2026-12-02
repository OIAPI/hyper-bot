//! 帮助插件：扫描 data/plugins/<id>/help.txt，列出插件用法。
//!
//! 触发：help / 帮助 / 菜单
//! 详情：help <插件id>

use hyper_plugin_sdk::{Hyper, export_plugin};
use serde_json::json;
use std::path::PathBuf;

fn plugins_root() -> PathBuf {
    std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("data/plugins"))
}

fn read_help(id: &str) -> Option<String> {
    std::fs::read_to_string(plugins_root().join(id).join("help.txt")).ok()
}

fn list_help() -> String {
    let root = plugins_root();
    let Ok(entries) = std::fs::read_dir(&root) else {
        return "帮助目录不存在".to_string();
    };

    let mut items = Vec::new();
    for entry in entries.flatten() {
        if !entry.path().is_dir() {
            continue;
        }
        let id = entry.file_name().to_string_lossy().to_string();
        if id == "help" {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(entry.path().join("help.txt")) else {
            continue;
        };
        let first = text.lines().next().unwrap_or("").trim();
        if first.is_empty() {
            continue;
        }
        items.push((id, first.to_string()));
    }

    if items.is_empty() {
        return "还没有插件注册帮助。".to_string();
    }

    items.sort_by(|a, b| a.0.cmp(&b.0));
    let mut output = String::from("📖 Hyper Bot 帮助\n");
    for (id, title) in items {
        output.push_str(&format!("\n• {title}\n  id: {id} → help {id}"));
    }
    output.push_str("\n\n发送 help <插件id> 查看详细用法。");
    output
}

fn handle(args: &str) -> String {
    let id = args.trim();
    if id.is_empty() {
        return list_help();
    }

    match read_help(id) {
        Some(text) => text.trim().to_string(),
        None => format!("没有找到插件「{id}」的帮助。发送 help 查看全部插件。"),
    }
}

fn apply(hyper: &mut Hyper) {
    hyper.help("帮助（help）\n用法：\n  help / 帮助 / 菜单  列出全部插件\n  help <插件id>  查看某个插件的详细用法");

    let answer = |session: &hyper_plugin_sdk::Session| {
        Some(json!({"type": "reply", "content": handle(session.stripped_content())}).to_string())
    };

    hyper.command("help", "列出插件帮助", answer);
    hyper.command("帮助", "列出插件帮助", answer);
    hyper.command("菜单", "列出插件帮助", answer);
}

export_plugin!(apply);
