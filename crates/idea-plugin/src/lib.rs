//! Idea 杂项插件（迁移自 legacy Idea.php 的一部分）。
//!
//! 已迁移：
//! - 开启报时 / 关闭报时（每 30 分钟整点）
//! - 运行时间
//! - 土豆（CPU/内存/进程数）
//! - 性别鉴定 <名字>
//! - 发图 <url>
//! - 转 大/中/小（目前只回原图）
//! - Linux搜索 / Linux[上|下]一页 / Linux选择 N / Linux列表
//! - 开始填充 / 填充（猜单词）
//!
//! 未迁移：grey tip、撤回测试、测试回调、Yargs。

use std::time::{SystemTime, UNIX_EPOCH};

use hyper_plugin_sdk::{Hyper, Session, Storage, export_plugin};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Clone, Deserialize)]
struct Config {
    #[serde(default = "default_linux_api")]
    linux_api: String,
}

fn default_linux_api() -> String {
    "https://oiapi.net/API/LinuxCommon/".to_string()
}

fn action(text: impl Into<String>) -> String {
    json!({"type": "reply", "content": text.into()}).to_string()
}

fn action_image(src: &str) -> String {
    json!({"type": "reply", "content": format!(r#"<img src="{}"/>"#, src)}).to_string()
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn key(channel: &str, user: &str) -> String {
    format!("{channel}:{user}")
}

fn load_reminders(storage: &Storage) -> Vec<String> {
    storage
        .get("reminders")
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn save_reminders(storage: &Storage, reminders: &[String]) {
    let _ = storage.set("reminders", &serde_json::to_string(reminders).unwrap_or_default());
}

fn is_admin(session: &Session) -> bool {
    matches!(session.role.as_str(), "owner" | "admin")
}

fn uptime_text() -> String {
    let Ok(uptime) = std::fs::read_to_string("/proc/uptime") else {
        return "server run time unknown".to_string();
    };
    let seconds = uptime
        .split_whitespace()
        .next()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0);

    let days = seconds / 86_400;
    let hours = (seconds % 86_400) / 3_600;
    let minutes = (seconds % 3_600) / 60;
    format!("server run time {days}天{hours}小时{minutes}分")
}

fn memory_mb(key: &str) -> u64 {
    let Ok(text) = std::fs::read_to_string("/proc/meminfo") else {
        return 0;
    };
    for line in text.lines() {
        if line.starts_with(key) {
            let kb = line
                .split_whitespace()
                .nth(1)
                .and_then(|value| value.parse::<u64>().ok())
                .unwrap_or(0);
            return kb / 1024;
        }
    }
    0
}

fn process_count() -> usize {
    std::fs::read_dir("/proc")
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .filter(|entry| {
                    entry
                        .file_name()
                        .to_string_lossy()
                        .chars()
                        .all(|ch| ch.is_ascii_digit())
                })
                .count()
        })
        .unwrap_or(0)
}

fn status_text() -> String {
    let load = std::fs::read_to_string("/proc/loadavg")
        .unwrap_or_default()
        .split_whitespace()
        .next()
        .unwrap_or("0")
        .to_string();
    let total = memory_mb("MemTotal:");
    let available = memory_mb("MemAvailable:");
    let used = total.saturating_sub(available);
    let percent = if total > 0 { used * 100 / total } else { 0 };

    format!(
        "CPU 负载：{load}\n内存占用：{used} MB / {total} MB（{percent}%）\n进程数量：{}",
        process_count()
    )
}

fn linux_request(hyper: &Hyper, config: &Config, command: &str, page: u64, n: &str) -> Result<String, String> {
    let mut url = format!(
        "{}?command={}&page={}&type=text",
        config.linux_api.trim_end_matches('/'),
        command,
        page
    );
    if !n.is_empty() {
        url.push_str(&format!("&n={n}"));
    }

    let text = hyper.http_get(&url)?;
    let value: serde_json::Value = serde_json::from_str(&text).map_err(|error| error.to_string())?;
    if value.get("code").and_then(|code| code.as_i64()) != Some(1) {
        return Err(value
            .get("message")
            .and_then(|message| message.as_str())
            .unwrap_or("Linux 接口返回错误")
            .to_string());
    }

    Ok(value
        .get("message")
        .and_then(|message| message.as_str())
        .unwrap_or("")
        .to_string())
}

fn linux_state(storage: &Storage, session: &Session) -> (String, u64) {
    let value: serde_json::Value = storage
        .get(&key(&session.channel_id, &session.user_id))
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_else(|| json!({}));
    let command = value
        .get("command")
        .and_then(|command| command.as_str())
        .unwrap_or("")
        .to_string();
    let page = value.get("page").and_then(|page| page.as_u64()).unwrap_or(1);
    (command, page)
}

fn set_linux_state(storage: &Storage, session: &Session, command: &str, page: u64) {
    let _ = storage.set(
        &key(&session.channel_id, &session.user_id),
        &json!({"command": command, "page": page}).to_string(),
    );
}

fn handle(hyper: &Hyper, config: &Config, storage: &Storage, session: &Session) -> Option<String> {
    let text = session.stripped_content().trim().to_string();

    match text.as_str() {
        "开启报时" => {
            if !is_admin(session) {
                return Some(action("只有管理员可以开启报时"));
            }
            let mut reminders = load_reminders(storage);
            if reminders.contains(&session.channel_id) {
                return Some(action("报时已开启！请不要重复发送！"));
            }
            reminders.push(session.channel_id.clone());
            save_reminders(storage, &reminders);
            Some(action("报时已开启！"))
        }
        "关闭报时" => {
            if !is_admin(session) {
                return Some(action("只有管理员可以关闭报时"));
            }
            let mut reminders = load_reminders(storage);
            if !reminders.contains(&session.channel_id) {
                return Some(action("当前未开启报时"));
            }
            reminders.retain(|channel| channel != &session.channel_id);
            save_reminders(storage, &reminders);
            Some(action("报时已关闭"))
        }
        "运行时间" => Some(action(uptime_text())),
        "土豆" => Some(action(status_text())),

        "转 大" | "转 中" | "转 小" | "转大" | "转中" | "转小" => {
            match session
                .elements
                .iter()
                .find(|element| element.kind == "img")
                .and_then(|element| element.attr("src"))
            {
                Some(src) => Some(action_image(src)),
                None => Some(action("请携带图片或回复图片")),
            }
        }
        "Linux列表" => {
            let (command, page) = linux_state(storage, session);
            if command.is_empty() {
                return Some(action("请先发送：Linux搜索 + 命令"));
            }
            Some(match linux_request(hyper, config, &command, page, "") {
                Ok(message) => action(format!("{message}\n\n**Linux选择 + 序号**\n**Linux [上下]一页**")),
                Err(error) => action(format!("请求失败：{error}")),
            })
        }
        "Linux上一页" | "Linux下一页" => {
            let (command, mut page) = linux_state(storage, session);
            if command.is_empty() {
                return Some(action("请先发送：Linux搜索 + 命令"));
            }
            if text.ends_with("上一页") {
                if page <= 1 {
                    return Some(action("当前已经是第一页"));
                }
                page -= 1;
            } else {
                page += 1;
            }
            set_linux_state(storage, session, &command, page);
            Some(match linux_request(hyper, config, &command, page, "") {
                Ok(message) => action(format!("{message}\n\n**Linux选择 + 序号**\n**Linux [上下]一页**")),
                Err(error) => action(format!("请求失败：{error}")),
            })
        }
        _ => {
            if let Some(rest) = text.strip_prefix("Linux搜索") {
                let command = rest.trim();
                if command.is_empty() {
                    return Some(action("用法：Linux搜索 + 命令"));
                }
                set_linux_state(storage, session, command, 1);
                return Some(match linux_request(hyper, config, command, 1, "") {
                    Ok(message) => action(format!("{message}\n\n**Linux选择 + 序号**\n**Linux [上下]一页**")),
                    Err(error) => action(format!("请求失败：{error}")),
                });
            }

            if let Some(rest) = text.strip_prefix("Linux选择") {
                let n = rest.trim();
                let (command, page) = linux_state(storage, session);
                if command.is_empty() {
                    return Some(action("请先发送：Linux搜索 + 命令"));
                }
                return Some(match linux_request(hyper, config, &command, page, n) {
                    Ok(message) => action(message),
                    Err(error) => action(format!("请求失败：{error}")),
                });
            }

            if let Some(name) = text.strip_prefix("性别鉴定") {
                let name = name.trim();
                if name.is_empty() {
                    return Some(action("用法：性别鉴定 <名字>"));
                }
                return Some(action(format!("她（{name}）的性别是 女♀")));
            }

            if let Some(url) = text.strip_prefix("发图") {
                let url = url.trim();
                if url.is_empty() {
                    return Some(action("用法：发图 <图片链接>"));
                }
                return Some(action_image(url));
            }

            None
        }
    }
}

const WORDS: &[(&str, &str)] = &[
    ("apple", "苹果"),
    ("bread", "面包"),
    ("cloud", "云"),
    ("dream", "梦想"),
    ("earth", "地球"),
    ("flame", "火焰"),
    ("green", "绿色"),
    ("heart", "心"),
    ("light", "光"),
    ("music", "音乐"),
    ("night", "夜晚"),
    ("ocean", "海洋"),
    ("paper", "纸"),
    ("quiet", "安静"),
    ("river", "河流"),
    ("smile", "微笑"),
    ("stone", "石头"),
    ("tiger", "老虎"),
    ("water", "水"),
    ("world", "世界"),
];

#[derive(Serialize, Deserialize)]
struct FillState {
    word: String,
    translation: String,
    guesses: Vec<String>,
}

fn fill_key(session: &Session) -> String {
    format!("fill.{}.{}", session.channel_id, session.user_id)
}

fn fill_start(storage: &Storage, session: &Session) -> String {
    let index = (now() as usize) % WORDS.len();
    let (word, translation) = WORDS[index];
    let state = FillState {
        word: word.to_string(),
        translation: translation.to_string(),
        guesses: Vec::new(),
    };
    let _ = storage.set(&fill_key(session), &serde_json::to_string(&state).unwrap_or_default());

    format!("开始填充！单词长度 {}，发送「填充 + 单词」来猜。", word.len())
}

fn fill_guess(storage: &Storage, session: &Session, arguments: &str) -> String {
    let key = fill_key(session);
    let Some(text) = storage.get(&key) else {
        return "还没有开始，发送「开始填充」。".to_string();
    };
    let Ok(mut state) = serde_json::from_str::<FillState>(&text) else {
        return "状态损坏，请重新发送「开始填充」。".to_string();
    };

    let guess = arguments.trim().to_ascii_lowercase();
    if guess.is_empty() {
        return "用法：填充 + 单词".to_string();
    }
    if !guess.chars().all(|ch| ch.is_ascii_alphabetic()) {
        return "只能猜英文字母".to_string();
    }
    if guess.len() != state.word.len() {
        return format!("长度不对，应该是 {} 个字母", state.word.len());
    }

    if guess == state.word {
        let _ = storage.del(&key);
        return format!("恭喜！答案是 {}（{}）", state.word, state.translation);
    }

    state.guesses.push(guess);
    if state.guesses.len() >= state.word.len() {
        let _ = storage.del(&key);
        return format!("次数用完了，正确答案是 {}（{}）", state.word, state.translation);
    }

    let hint = if state.guesses.len() >= 2 {
        format!(
            "\n提示：以 {} 开头，释义：{}",
            state.word.chars().next().unwrap_or('?'),
            state.translation
        )
    } else {
        String::new()
    };
    let _ = storage.set(&key, &serde_json::to_string(&state).unwrap_or_default());

    format!("不对，继续猜（已猜 {} 次）{hint}", state.guesses.len())
}

fn apply(hyper: &mut Hyper) {
    hyper.help(
        "Idea 杂项（idea）\n触发词：\n  开启报时 / 关闭报时（管理员）\n  运行时间 / 土豆\n  性别鉴定 <名字>\n  发图 <url>\n  转 大/中/小\n  Linux搜索 <命令>、Linux上一页、Linux下一页、Linux选择 <序号>、Linux列表\n  开始填充 / 填充 <单词>",
    );

    hyper.config_schema(json!({
        "type": "object",
        "properties": {
            "linux_api": {
                "type": "string",
                "default": "https://oiapi.net/API/LinuxCommon/",
                "description": "Linux 命令搜索接口"
            }
        }
    }));

    let config: Config = hyper.config().unwrap_or(Config {
        linux_api: default_linux_api(),
    });
    let storage = hyper.storage();
    let hyper_handle = hyper.clone();

    // 报时：每 30 分钟整点发送一次
    let timer_hyper = hyper.clone();
    let timer_storage = storage.clone();
    hyper.interval(60_000, move || {
        let now = chrono_like_now();
        if now.0 % 30 != 0 || now.1 != 0 {
            return;
        }
        let reminders = load_reminders(&timer_storage);
        for channel in reminders {
            timer_hyper.emit(json!({
                "type": "send",
                "channel_id": channel,
                "content": format!("报时啦！！{}", now.2),
            }));
        }
    });

    let command_config = config.clone();
    let command_storage = storage.clone();
    let command_hyper = hyper_handle.clone();
    hyper.command("开启报时", "每 30 分钟报时", move |session| {
        handle(&command_hyper, &command_config, &command_storage, session)
    });

    let fill_storage_start = storage.clone();
    hyper.command("开始填充", "开始猜单词", move |session| {
        Some(action(fill_start(&fill_storage_start, session)))
    });

    let fill_storage_guess = storage.clone();
    hyper.command("填充", "猜单词", move |session| {
        Some(action(fill_guess(
            &fill_storage_guess,
            session,
            session.stripped_content(),
        )))
    });
    // 其余以普通消息钩子处理
    let hook_hyper = hyper_handle.clone();
    let hook_storage = storage.clone();
    hyper.on_message(move |session| handle(&hook_hyper, &config, &hook_storage, session));
}

fn chrono_like_now() -> (u64, u64, String) {
    let seconds = now();
    // 本地时区依赖系统；用 UTC 偏移近似，报时只用于整点判断。
    let minutes = (seconds / 60) % 60;
    let hours = (seconds / 3600) % 24;
    let text = format!("{}", format_args!("{:02}:{:02}:{:02}", hours, minutes, seconds % 60));
    (minutes, seconds % 60, text)
}

export_plugin!(apply);
