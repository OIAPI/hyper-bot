//! 词条回复插件：关键词 -> 回复。
//!
//! 命令：
//!   reply add <关键词> > <回复>
//!   reply del <关键词>
//!   reply clear
//!   reply list
//!
//! 回复文本支持占位符：{qq} {user_name} {group} {raw}

use hyper_plugin_sdk::{Hyper, Session, Storage, export_plugin};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::json;

const STORE_KEY: &str = "replys";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Entry {
    pattern: String,
    reply: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct ReplyStore {
    #[serde(default)]
    entries: Vec<Entry>,
}

fn action(text: impl Into<String>) -> String {
    json!({"type": "reply", "content": text.into()}).to_string()
}

fn load(storage: &Storage) -> ReplyStore {
    storage
        .get(STORE_KEY)
        .and_then(|text| serde_json::from_str::<ReplyStore>(&text).ok())
        .unwrap_or_default()
}

fn save(storage: &Storage, store: &ReplyStore) -> bool {
    serde_json::to_string(store)
        .map(|text| storage.set(STORE_KEY, &text))
        .unwrap_or(false)
}

fn expand(template: &str, session: &Session) -> String {
    template
        .replace("{qq}", &session.user_id)
        .replace("{user_name}", session.user_name())
        .replace("{group}", &session.channel_id)
        .replace(
            "{raw}",
            if session.plain_text.is_empty() {
                &session.content
            } else {
                &session.plain_text
            },
        )
}

fn is_owner(session: &Session) -> bool {
    session.role == "owner"
}

fn handle_command(storage: &Storage, session: &Session) -> Option<String> {
    let text = session.stripped_content().trim();
    let mut parts = text.splitn(2, char::is_whitespace);
    let verb = parts.next().unwrap_or("").to_ascii_lowercase();
    let rest = parts.next().unwrap_or("").trim();

    match verb.as_str() {
        "add" => {
            if !is_owner(session) {
                return Some(action("只有主人可以添加回复"));
            }

            let Some((pattern, reply)) = rest.split_once('>') else {
                return Some(action("格式：reply add 关键词 > 回复内容"));
            };

            let pattern = pattern.trim();
            let reply = reply.trim();
            if pattern.is_empty() || reply.is_empty() {
                return Some(action("关键词和回复都不能为空"));
            }
            if Regex::new(pattern).is_err() {
                return Some(action("关键词不是合法正则"));
            }

            let mut store = load(storage);
            if let Some(entry) = store.entries.iter_mut().find(|entry| entry.pattern == pattern) {
                entry.reply = reply.to_string();
            } else {
                store.entries.push(Entry {
                    pattern: pattern.to_string(),
                    reply: reply.to_string(),
                });
            }
            save(storage, &store);

            Some(action(format!("OK：{pattern}")))
        }
        "del" | "delete" => {
            if !is_owner(session) {
                return Some(action("只有主人可以删除回复"));
            }
            if rest.is_empty() {
                return Some(action("格式：reply del 关键词"));
            }

            let mut store = load(storage);
            let before = store.entries.len();
            store.entries.retain(|entry| entry.pattern != rest);
            if store.entries.len() == before {
                return Some(action("回复不存在"));
            }
            save(storage, &store);

            Some(action(format!("OK：{rest}")))
        }
        "clear" => {
            if !is_owner(session) {
                return Some(action("只有主人可以清空回复"));
            }
            save(storage, &ReplyStore::default());
            Some(action("OK：已清空"))
        }
        "list" | "" => {
            let store = load(storage);
            if store.entries.is_empty() {
                return Some(action("暂时还没有回复"));
            }
            let lines = store
                .entries
                .iter()
                .enumerate()
                .map(|(index, entry)| format!("{}. {} => {}", index + 1, entry.pattern, entry.reply))
                .collect::<Vec<_>>()
                .join("\n");
            Some(action(lines))
        }
        _ => Some(action(
            "用法：reply add 关键词 > 回复 / reply del 关键词 / reply list / reply clear",
        )),
    }
}

fn handle_message(storage: &Storage, session: &Session) -> Option<String> {
    let store = load(storage);
    let text = if session.plain_text.is_empty() {
        session.content.as_str()
    } else {
        session.plain_text.as_str()
    };

    for entry in &store.entries {
        let matched = match Regex::new(&entry.pattern) {
            Ok(regex) => regex.is_match(text),
            Err(_) => text.contains(&entry.pattern),
        };

        if matched {
            return Some(action(expand(&entry.reply, session)));
        }
    }

    None
}

fn apply(hyper: &mut Hyper) {
    hyper.help(
        "词条回复（reply）\n用法：\n  reply add 关键词 > 回复内容\n  reply del 关键词\n  reply list\n  reply clear\n发送任意匹配关键词的消息会自动回复；回复支持 {qq}/{user_name}/{group}/{raw} 占位符。",
    );

    let storage = hyper.storage();

    let command_storage = storage.clone();
    hyper.command("reply", "词条回复管理", move |session| {
        handle_command(&command_storage, session)
    });

    hyper.on_message(move |session| handle_message(&storage, session));
}

export_plugin!(apply);
