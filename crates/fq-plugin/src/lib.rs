//! 番茄小说插件（迁移自 legacy Fq.php）。
//!
//! 用法：
//!   book_id=<id>       查看书籍详情
//!   番茄搜 <关键词>     搜索小说
//!   番茄选 <序号>       选择搜索结果并查看详情
//!   番茄第 <章节> 章    阅读指定章节（支持中文数字）
//!
//! 旧版用合并转发展示，这里改为单条文本（过长时截断）。

use hyper_plugin_sdk::{Hyper, Session, Storage, elements, export_plugin};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
struct Config {
    #[serde(default = "default_api")]
    api_url: String,
}

fn default_api() -> String {
    "https://oiapi.net/api/FqRead".to_string()
}

fn action(text: impl Into<String>) -> String {
    json!({"type": "reply", "content": text.into()}).to_string()
}

fn reply(html: String) -> String {
    json!({"type": "reply", "content": html}).to_string()
}

fn post(hyper: &Hyper, api: &str, body: serde_json::Value) -> Result<serde_json::Value, String> {
    let text = hyper.http_post_json(api, body)?;
    serde_json::from_str(&text).map_err(|error| error.to_string())
}

fn storage_key(prefix: &str, session: &Session) -> String {
    format!("{prefix}.{}.{}", session.channel_id, session.user_id)
}

fn book_id_from(content: &str) -> Option<String> {
    let start = content.find("book_id=")? + "book_id=".len();
    let digits: String = content[start..]
        .chars()
        .take_while(|ch| ch.is_ascii_digit())
        .collect();

    if (13..=32).contains(&digits.len()) {
        Some(digits)
    } else {
        None
    }
}

fn chinese_number(text: &str) -> Option<i64> {
    if let Ok(value) = text.parse::<i64>() {
        return Some(value);
    }

    let digit = |ch: char| match ch {
        '零' => Some(0i64),
        '一' => Some(1),
        '二' | '两' => Some(2),
        '三' => Some(3),
        '四' => Some(4),
        '五' => Some(5),
        '六' => Some(6),
        '七' => Some(7),
        '八' => Some(8),
        '九' => Some(9),
        _ => None,
    };

    let unit = |ch: char| match ch {
        '十' => Some(10i64),
        '百' => Some(100),
        '千' => Some(1000),
        '万' => Some(10_000),
        '亿' => Some(100_000_000),
        _ => None,
    };

    let mut total = 0i64;
    let mut section = 0i64;
    let mut number = 0i64;

    for ch in text.chars() {
        if let Some(value) = digit(ch) {
            number = value;
        } else if let Some(value) = unit(ch) {
            if value >= 10_000 {
                section += number;
                total += section * value;
                section = 0;
            } else {
                if number == 0 {
                    number = 1;
                }
                section += number * value;
            }
            number = 0;
        } else {
            return None;
        }
    }

    Some(total + section + number)
}

fn format_book(book: &serde_json::Value) -> String {
    let text = |key: &str| {
        book.get(key)
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string()
    };
    let number = |key: &str| {
        book.get(key)
            .and_then(|value| value.as_i64())
            .or_else(|| {
                book.get(key)
                    .and_then(|value| value.as_str())
                    .and_then(|value| value.parse().ok())
            })
            .unwrap_or(0)
    };

    let title = text("title");
    let author = text("author");
    let id = text("id");
    let docs = {
        let docs = text("docs");
        if docs.is_empty() {
            text("abstract")
        } else {
            docs
        }
    };
    let serial = if number("serial") > 0 {
        number("serial")
    } else {
        number("serialCount")
    };
    let words = if number("word_number") > 0 {
        number("word_number")
    } else {
        number("wordCount")
    };
    let readers = if number("read_count") > 0 {
        number("read_count")
    } else {
        number("readCount")
    };

    let mut lines = vec![
        format!("小说ID：{id}"),
        format!("书名：《{title}》"),
        format!("作者：{author}"),
        format!("连载至第{serial}章"),
        format!("字数：{words} 字"),
        format!("读者：{readers} 人"),
    ];

    if !docs.is_empty() {
        lines.push(format!("简介：{}", docs.chars().take(300).collect::<String>()));
    }

    lines.join("\n")
}

fn fetch_book(hyper: &Hyper, config: &Config, storage: &Storage, session: &Session, id: &str) -> String {
    let value = match post(hyper, &config.api_url, json!({"id": id})) {
        Ok(value) => value,
        Err(error) => return action(format!("请求失败：{error}")),
    };

    if value.get("code").and_then(|code| code.as_i64()) != Some(1) {
        let message = value
            .get("message")
            .and_then(|message| message.as_str())
            .unwrap_or("接口返回错误");
        return action(message);
    }

    let book = value
        .get("data")
        .and_then(|data| data.get("book"))
        .cloned()
        .unwrap_or(serde_json::Value::Null);

    storage.set(&storage_key("book", session), id);

    let thumb = book
        .get("thumb")
        .and_then(|thumb| thumb.as_str())
        .unwrap_or("");
    let details = format_book(&book);

    if thumb.is_empty() {
        action(details)
    } else {
        reply(format!(
            r#"<img src="{}"/>
{}"#,
            elements::escape_attr(thumb),
            details
        ))
    }
}

fn search(hyper: &Hyper, config: &Config, storage: &Storage, session: &Session, keyword: &str) -> String {
    let value = match post(hyper, &config.api_url, json!({"keyword": keyword})) {
        Ok(value) => value,
        Err(error) => return action(format!("搜索失败：{error}")),
    };

    if value.get("code").and_then(|code| code.as_i64()) != Some(1) {
        let message = value
            .get("message")
            .and_then(|message| message.as_str())
            .unwrap_or("搜索失败");
        return action(message);
    }

    let items = value
        .get("data")
        .and_then(|data| data.get("items"))
        .and_then(|items| items.as_array())
        .cloned()
        .unwrap_or_default();

    storage.set(
        &storage_key("search", session),
        &serde_json::to_string(&items).unwrap_or_else(|_| "[]".to_string()),
    );

    if items.is_empty() {
        return action(format!("没有搜索到「{keyword}」相关小说"));
    }

    let mut lines = vec![format!("共搜索到 {} 条数据：", items.len())];
    for (index, item) in items.iter().take(10).enumerate() {
        let title = item
            .get("title")
            .and_then(|title| title.as_str())
            .unwrap_or("");
        let author = item
            .get("author")
            .and_then(|author| author.as_str())
            .unwrap_or("");
        let id = item
            .get("id")
            .and_then(|id| id.as_str())
            .unwrap_or("");
        lines.push(format!("{}.《{title}》 {author}  id={id}", index + 1));
    }
    lines.push("\n发送「番茄选 <序号>」查看详情".to_string());

    action(lines.join("\n"))
}

fn chapter(
    hyper: &Hyper,
    config: &Config,
    storage: &Storage,
    session: &Session,
    number_text: &str,
) -> String {
    let Some(book_id) = storage.get(&storage_key("book", session)) else {
        return action("请先发送「番茄搜 关键词」并选书，或发送 book_id=<id>");
    };
    let Some(chapter) = chinese_number(number_text) else {
        return action("章节号无法识别");
    };
    if chapter < 1 {
        return action("章节号必须大于 0");
    }

    let value = match post(
        hyper,
        &config.api_url,
        json!({"id": book_id, "chapter": chapter.to_string()}),
    ) {
        Ok(value) => value,
        Err(error) => return action(format!("章节请求失败：{error}")),
    };

    if value.get("code").and_then(|code| code.as_i64()) != Some(1) {
        let message = value
            .get("message")
            .and_then(|message| message.as_str())
            .unwrap_or("章节不存在");
        return action(message);
    }

    let item = value
        .get("data")
        .and_then(|data| data.get("items"))
        .and_then(|items| items.as_array())
        .and_then(|items| items.first());

    let Some(item) = item else {
        return action("章节不存在");
    };

    let title = item
        .get("chapter_title")
        .or_else(|| item.get("title"))
        .and_then(|title| title.as_str())
        .unwrap_or("");
    let content = item
        .get("content")
        .and_then(|content| content.as_str())
        .unwrap_or("");

    let mut text = if content.starts_with(title) {
        content.to_string()
    } else {
        format!("{title}\n\n{content}")
    };
    let max = 1800;
    if text.chars().count() > max {
        text = text.chars().take(max).collect::<String>();
        text.push_str("\n……（已截断）");
    }

    action(text)
}

fn handle(hyper: &Hyper, config: &Config, storage: &Storage, session: &Session) -> Option<String> {
    let text = session.stripped_content().trim().to_string();

    if let Some(id) = book_id_from(&text) {
        return Some(fetch_book(hyper, config, storage, session, &id));
    }

    if let Some(rest) = text.strip_prefix("番茄搜") {
        let keyword = rest.trim();
        if keyword.is_empty() {
            return Some(action("用法：番茄搜 关键词"));
        }
        return Some(search(hyper, config, storage, session, keyword));
    }

    if let Some(rest) = text.strip_prefix("番茄选") {
        let Some(index) = chinese_number(rest.trim()) else {
            return Some(action("用法：番茄选 序号"));
        };
        let items: Vec<serde_json::Value> = storage
            .get(&storage_key("search", session))
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        let Some(item) = items.get((index - 1).max(0) as usize) else {
            return Some(action("选择不存在"));
        };
        let id = item
            .get("id")
            .and_then(|id| id.as_str())
            .unwrap_or("")
            .to_string();
        return Some(fetch_book(hyper, config, storage, session, &id));
    }

    if let Some(rest) = text.strip_prefix("番茄第") {
        let number_text = rest
            .trim()
            .trim_end_matches('章')
            .trim()
            .to_string();
        return Some(chapter(hyper, config, storage, session, &number_text));
    }

    None
}

fn apply(hyper: &mut Hyper) {
    hyper.config_schema(json!({
        "type": "object",
        "properties": {
            "api_url": {
                "type": "string",
                "default": "https://oiapi.net/api/FqRead",
                "description": "番茄小说接口地址"
            }
        }
    }));

    let config: Config = hyper.config().unwrap_or(Config {
        api_url: default_api(),
    });
    let storage = hyper.storage();
    let hyper_handle = hyper.clone();

    hyper.on_message(move |session| handle(&hyper_handle, &config, &storage, session));
}

export_plugin!(apply);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_chinese_numbers() {
        assert_eq!(chinese_number("1"), Some(1));
        assert_eq!(chinese_number("十"), Some(10));
        assert_eq!(chinese_number("二十三"), Some(23));
        assert_eq!(chinese_number("一百二十三"), Some(123));
        assert_eq!(chinese_number("一千零五"), Some(1005));
        assert_eq!(chinese_number("一万二千三百四十五"), Some(12345));
    }

    #[test]
    fn extracts_book_id() {
        assert_eq!(
            book_id_from("book_id=7677913087499848766"),
            Some("7677913087499848766".to_string())
        );
        assert_eq!(book_id_from("book_id=123"), None);
    }
}
