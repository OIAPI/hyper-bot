//! 抽奖 / 抽签插件（迁移自 legacy Draw.php）。
//!
//! 已迁移：
//! - 抽奖（每日 3 次，5 秒冷却）
//! - 超级抽奖（一次消耗 3 次机会）
//! - 抽罚 / 超级抽罚
//! - 抽签 / 运势（oiapi Yun 图片）
//!
//! 受限说明：
//! - 旧版红包通过 QQ 红包接口真实发放，这里只回复文本；
//! - 旧版禁言通过 OneBot setGroupBan 执行，这里只回复文本；
//! - 旧版音乐用 JSON ark 卡片，这里回复文字。

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::Local;
use hyper_plugin_sdk::{Hyper, Session, Storage, export_plugin};
use serde::{Deserialize, Serialize};
use serde_json::json;

const STORE_KEY: &str = "draw";
const DAILY_CHANCES: i64 = 3;
const COOLDOWN_SECS: u64 = 5;

#[derive(Debug, Default, Serialize, Deserialize)]
struct DrawStore {
    #[serde(default)]
    users: HashMap<String, UserState>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct UserState {
    date: String,
    remaining: i64,
    last_draw: u64,
}

fn action(text: impl Into<String>) -> String {
    json!({"type": "reply", "content": text.into()}).to_string()
}

fn action_image(src: &str) -> String {
    json!({"type": "reply", "content": format!(r#"<img src="{}"/>"#, src)}).to_string()
}

fn load(storage: &Storage) -> DrawStore {
    storage
        .get(STORE_KEY)
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn save(storage: &Storage, store: &DrawStore) -> bool {
    serde_json::to_string(store)
        .map(|text| storage.set(STORE_KEY, &text))
        .unwrap_or(false)
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn today() -> String {
    Local::now().format("%Y%m%d").to_string()
}

fn random_mute(super_mode: bool) -> u64 {
    if super_mode {
        fastrand::u64(1..=2_592_000)
    } else {
        fastrand::u64(10..=120)
    }
}

fn reward_text(super_mode: bool) -> String {
    let roll = if super_mode {
        fastrand::u32(1..=25)
    } else {
        fastrand::u32(1..=20)
    };

    let red_packet = if super_mode {
        matches!(roll, 1 | 16 | 8)
    } else {
        roll == 1
    };
    let nothing = roll == 2;
    let music = if super_mode { matches!(roll, 6 | 20) } else { roll == 6 };

    if red_packet {
        let amount = fastrand::u32(1..=10) as f64 / 100.0;
        format!("抽到红包奖励，奖励红包{amount:.2}元（红包接口未接入，仅文本）")
    } else if nothing {
        "没抽到任何东西！".to_string()
    } else if music {
        "奖励你一首周董的高质量音乐（音乐卡片未接入，仅文本）".to_string()
    } else {
        format!(
            "抽到禁言奖励，奖励禁言{}秒（禁言接口未接入，仅文本）",
            random_mute(super_mode)
        )
    }
}

fn draw(storage: &Storage, session: &Session, super_mode: bool) -> String {
    let mut store = load(storage);
    let key = format!("{}:{}", session.channel_id, session.user_id);
    let date = today();
    let now = now_secs();

    let state = store.users.entry(key).or_insert_with(|| UserState {
        date: date.clone(),
        remaining: DAILY_CHANCES,
        last_draw: 0,
    });

    if state.date != date {
        state.date = date;
        state.remaining = DAILY_CHANCES;
    }

    if state.last_draw > 0 && now.saturating_sub(state.last_draw) < COOLDOWN_SECS {
        let wait = COOLDOWN_SECS - now.saturating_sub(state.last_draw);
        return action(format!("冷却中！请在 {wait} 秒后抽奖"));
    }

    let cost = if super_mode { 3 } else { 1 };
    if state.remaining < cost {
        return action("今天的抽奖次数已经用光了");
    }

    state.remaining -= cost;
    state.last_draw = now;
    save(storage, &store);

    action(reward_text(super_mode))
}

fn punish(session: &Session, super_mode: bool) -> String {
    let seconds = random_mute(super_mode);
    match session.role.as_str() {
        "owner" | "admin" => "抽到禁言奖励，但你是管理，约等于没有奖。".to_string(),
        _ => format!("抽到禁言奖励，奖励禁言{seconds}秒（禁言接口未接入，仅文本）"),
    }
}

fn fortune(hyper: &Hyper, session: &Session) -> String {
    let url = format!("http://oiapi.net/api/Yun/?let={}", session.user_id);

    match hyper.http_get(&url) {
        Ok(body) => {
            let value: serde_json::Value = serde_json::from_str(&body).unwrap_or(serde_json::Value::Null);
            let data = value.get("data");
            let image = data
                .and_then(|data| data.get("url"))
                .and_then(|url| url.as_str())
                .map(str::to_string)
                .or_else(|| {
                    data.and_then(|data| data.get("base64"))
                        .and_then(|base64| base64.as_str())
                        .map(|base64| format!("data:image/jpeg;base64,{base64}"))
                });

            match image {
                Some(image) => action_image(&image),
                None => action("抽签接口没有返回图片"),
            }
        }
        Err(error) => action(format!("抽签失败：{error}")),
    }
}

fn apply(hyper: &mut Hyper) {
    hyper.help(
        "抽奖 / 抽签（draw）\n触发词：\n  抽奖（每日 3 次，5 秒冷却）\n  超级抽奖（一次 3 次机会）\n  抽罚 / 超级抽罚\n  抽签 / 运势",
    );

    let storage = hyper.storage();
    let hyper_handle = hyper.clone();

    let storage_draw = storage.clone();
    hyper.command("抽奖", "每日抽奖（3 次机会）", move |session| {
        Some(draw(&storage_draw, session, false))
    });

    let storage_super = storage.clone();
    hyper.command("超级抽奖", "一次消耗 3 次机会", move |session| {
        Some(draw(&storage_super, session, true))
    });

    hyper.command("抽罚", "随机禁言奖励", |session| {
        Some(action(punish(session, false)))
    });

    hyper.command("超级抽罚", "随机大额禁言奖励", |session| {
        Some(action(punish(session, true)))
    });

    let hyper_fortune = hyper_handle.clone();
    hyper.command("抽签", "每日运势图片", move |session| {
        Some(fortune(&hyper_fortune, session))
    });

    hyper.command("运势", "每日运势图片", move |session| {
        Some(fortune(&hyper_handle, session))
    });
}

export_plugin!(apply);
