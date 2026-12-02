//! Satori 消息元素的最小解析/生成工具。
//!
//! Satori 用 XML 风格字符串表示消息，例如：
//! `<at id="123" name="小明"/> 你好 <img src="https://..."/>`
//! 这里只做扁平解析（元素 + 文本），不构建树；覆盖常见元素。

use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Element {
    pub kind: String,
    pub attrs: BTreeMap<String, String>,
}

impl Element {
    pub fn attr(&self, key: &str) -> Option<&str> {
        self.attrs.get(key).map(String::as_str)
    }
}

/// 解析消息中的元素（忽略闭合标签与纯文本）。
pub fn parse(content: &str) -> Vec<Element> {
    let mut elements = Vec::new();
    let bytes = content.as_bytes();
    let mut index = 0;

    while index < bytes.len() {
        if bytes[index] != b'<' {
            index += 1;
            continue;
        }

        let Some(end) = content[index..].find('>') else {
            break;
        };
        let inner = &content[index + 1..index + end];
        index += end + 1;

        if inner.starts_with('/') || inner.trim().is_empty() {
            continue;
        }

        let inner = inner.trim_end_matches('/').trim();
        let mut parts = inner.splitn(2, char::is_whitespace);
        let kind = parts.next().unwrap_or("").to_string();
        if kind.is_empty() {
            continue;
        }

        let mut attrs = BTreeMap::new();
        if let Some(rest) = parts.next() {
            parse_attrs(rest, &mut attrs);
        }

        elements.push(Element { kind, attrs });
    }

    elements
}

/// 提取纯文本：at -> @name，img/audio/video/file -> 占位，br/p -> 换行，其余标签去掉。
pub fn plain_text(content: &str) -> String {
    let mut output = String::new();
    let mut rest = content;

    while let Some(start) = rest.find('<') {
        output.push_str(&rest[..start]);

        let Some(end) = rest[start..].find('>') else {
            output.push_str(&rest[start..]);
            return decode_entities(&output);
        };

        let inner = &rest[start + 1..start + end];
        rest = &rest[start + end + 1..];

        if inner.starts_with('/') {
            if inner.starts_with("/p") || inner.starts_with("/br") {
                output.push('\n');
            }
            continue;
        }

        let inner = inner.trim_end_matches('/').trim();
        let mut parts = inner.splitn(2, char::is_whitespace);
        let kind = parts.next().unwrap_or("");
        let mut attrs = BTreeMap::new();
        if let Some(attributes) = parts.next() {
            parse_attrs(attributes, &mut attrs);
        }

        match kind {
            "at" => {
                let label = attrs
                    .get("name")
                    .or_else(|| attrs.get("id"))
                    .cloned()
                    .unwrap_or_default();
                if !label.is_empty() {
                    output.push('@');
                    output.push_str(&label);
                }
            }
            "sharp" => {
                if let Some(id) = attrs.get("id") {
                    output.push('#');
                    output.push_str(id);
                }
            }
            "emoji" => {
                if let Some(name) = attrs.get("name").or_else(|| attrs.get("id")) {
                    output.push(':');
                    output.push_str(name);
                    output.push(':');
                }
            }
            "img" => output.push_str("[图片]"),
            "audio" => output.push_str("[语音]"),
            "video" => output.push_str("[视频]"),
            "file" => output.push_str("[文件]"),
            "br" | "p" => output.push('\n'),
            _ => {}
        }
    }

    output.push_str(rest);
    decode_entities(&output)
}

fn parse_attrs(text: &str, attrs: &mut BTreeMap<String, String>) {
    let bytes = text.as_bytes();
    let mut index = 0;

    while index < bytes.len() {
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }

        let key_start = index;
        while index < bytes.len() && bytes[index] != b'=' && !bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        if key_start == index {
            break;
        }
        let key = text[key_start..index].to_string();

        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        if index >= bytes.len() || bytes[index] != b'=' {
            attrs.insert(key, String::new());
            continue;
        }
        index += 1;
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        if index >= bytes.len() {
            break;
        }

        let quote = bytes[index];
        let value = if quote == b'"' || quote == b'\'' {
            index += 1;
            let start = index;
            while index < bytes.len() && bytes[index] != quote {
                index += 1;
            }
            let value = decode_entities(&text[start..index]);
            if index < bytes.len() {
                index += 1;
            }
            value
        } else {
            let start = index;
            while index < bytes.len() && !bytes[index].is_ascii_whitespace() {
                index += 1;
            }
            decode_entities(&text[start..index])
        };

        attrs.insert(key, value);
    }
}

fn decode_entities(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

/// 生成 `<at id="..."/>`
pub fn at(id: &str) -> String {
    format!(r#"<at id="{}"/>"#, escape_attr(id))
}

/// 生成 `<img src="..."/>`
pub fn image(src: &str) -> String {
    format!(r#"<img src="{}"/>"#, escape_attr(src))
}

pub fn escape_attr(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_common_elements() {
        let content = r#"<at id="1" name="小明"/> 你好 <img src="https://x/y.png"/><br>结束"#;
        let elements = parse(content);
        assert_eq!(elements.len(), 3);
        assert_eq!(elements[0].kind, "at");
        assert_eq!(elements[0].attr("id"), Some("1"));
        assert_eq!(elements[1].kind, "img");
        assert_eq!(elements[2].kind, "br");

        let text = plain_text(content);
        assert!(text.contains("@小明"));
        assert!(text.contains("[图片]"));
        assert!(text.contains("你好"));
    }

    #[test]
    fn decodes_entities() {
        assert_eq!(plain_text("a &amp; b &lt;c&gt;"), "a & b <c>");
    }
}
