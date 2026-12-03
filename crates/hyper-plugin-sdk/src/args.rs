//! 用户消息参数解析（替代 Yargs 的轻量版本）。
//!
//! 支持：
//! - 位置参数：bottle random
//! - 短选项：-r、-c "内容"、-n小明
//! - 长选项：--random、--content=内容、--content 内容
//! - 引号：双引号/单引号，支持空格
//! - 组合短选项：-rs
//! - 负数字符串：-5 作为位置参数/值
//! - required/default/choices 校验

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

#[derive(Clone, Debug)]
pub struct ParseError {
    pub message: String,
}

impl ParseError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for ParseError {}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Flag,
    String,
    Int,
    Float,
}

#[derive(Clone)]
struct OptionSpec {
    long: String,
    short: Option<char>,
    description: String,
    kind: Kind,
    required: bool,
    default: Option<String>,
    choices: Vec<String>,
}

#[derive(Clone)]
pub struct Parser {
    name: String,
    options: Vec<OptionSpec>,
    positionals: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Matches {
    values: BTreeMap<String, String>,
    flags: BTreeSet<String>,
    positionals: Vec<String>,
}

impl Matches {
    pub fn flag(&self, name: &str) -> bool {
        self.flags.contains(name)
    }

    pub fn value(&self, name: &str) -> Option<&str> {
        self.values.get(name).map(String::as_str)
    }

    pub fn int(&self, name: &str) -> Option<i64> {
        self.value(name).and_then(|value| value.parse().ok())
    }

    pub fn float(&self, name: &str) -> Option<f64> {
        self.value(name).and_then(|value| value.parse().ok())
    }

    pub fn positional(&self, index: usize) -> Option<&str> {
        self.positionals.get(index).map(String::as_str)
    }

    pub fn positionals(&self) -> &[String] {
        &self.positionals
    }

    pub fn string(&self, name: &str) -> Option<String> {
        self.value(name).map(str::to_string)
    }
}

impl Parser {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            options: Vec::new(),
            positionals: Vec::new(),
        }
    }

    fn option(mut self, long: &str, short: Option<char>, description: &str, kind: Kind) -> Self {
        self.options.push(OptionSpec {
            long: long.to_string(),
            short,
            description: description.to_string(),
            kind,
            required: false,
            default: None,
            choices: Vec::new(),
        });
        self
    }

    pub fn flag(self, long: &str, short: Option<char>, description: &str) -> Self {
        self.option(long, short, description, Kind::Flag)
    }

    pub fn string(self, long: &str, short: Option<char>, description: &str) -> Self {
        self.option(long, short, description, Kind::String)
    }

    pub fn int(self, long: &str, short: Option<char>, description: &str) -> Self {
        self.option(long, short, description, Kind::Int)
    }

    pub fn float(self, long: &str, short: Option<char>, description: &str) -> Self {
        self.option(long, short, description, Kind::Float)
    }

    pub fn required(mut self, long: &str) -> Self {
        if let Some(option) = self.options.iter_mut().find(|option| option.long == long) {
            option.required = true;
        }
        self
    }

    pub fn default(mut self, long: &str, value: &str) -> Self {
        if let Some(option) = self.options.iter_mut().find(|option| option.long == long) {
            option.default = Some(value.to_string());
        }
        self
    }

    pub fn choices(mut self, long: &str, choices: &[&str]) -> Self {
        if let Some(option) = self.options.iter_mut().find(|option| option.long == long) {
            option.choices = choices.iter().map(|choice| choice.to_string()).collect();
        }
        self
    }

    pub fn positional(mut self, name: &str) -> Self {
        self.positionals.push(name.to_string());
        self
    }

    fn find_long(&self, name: &str) -> Option<&OptionSpec> {
        self.options.iter().find(|option| option.long == name)
    }

    fn find_short(&self, name: char) -> Option<&OptionSpec> {
        self.options.iter().find(|option| option.short == Some(name))
    }

    pub fn parse(&self, input: &str) -> Result<Matches, ParseError> {
        let tokens = tokenize(input)?;
        let mut matches = Matches::default();
        let mut index = 0;
        let mut flags_enabled = true;

        while index < tokens.len() {
            let token = &tokens[index];

            if flags_enabled && token == "--" {
                flags_enabled = false;
                index += 1;
                continue;
            }

            if flags_enabled && token.starts_with("--") && token.len() > 2 {
                let raw = &token[2..];
                let (name, inline) = match raw.split_once('=') {
                    Some((name, value)) => (name, Some(value.to_string())),
                    None => (raw, None),
                };

                let Some(spec) = self.find_long(name) else {
                    return Err(ParseError::new(format!("未知选项：--{name}")));
                };

                if spec.kind == Kind::Flag {
                    if inline.is_some() {
                        return Err(ParseError::new(format!("--{name} 不需要值")));
                    }
                    matches.flags.insert(spec.long.clone());
                } else {
                    let value = match inline {
                        Some(value) => value,
                        None => {
                            index += 1;
                            tokens
                                .get(index)
                                .cloned()
                                .ok_or_else(|| ParseError::new(format!("--{name} 缺少值")))?
                        }
                    };
                    matches.values.insert(spec.long.clone(), value);
                }

                index += 1;
                continue;
            }

            if flags_enabled && token.starts_with('-') && token.len() > 1 && !is_negative_number(token) {
                let chars: Vec<char> = token[1..].chars().collect();
                let mut offset = 0;

                while offset < chars.len() {
                    let short = chars[offset];
                    let Some(spec) = self.find_short(short) else {
                        return Err(ParseError::new(format!("未知选项：-{short}")));
                    };

                    if spec.kind == Kind::Flag {
                        matches.flags.insert(spec.long.clone());
                        offset += 1;
                    } else {
                        let rest: String = chars[offset + 1..].iter().collect();
                        let value = if !rest.is_empty() {
                            rest.trim_start_matches('=').to_string()
                        } else {
                            index += 1;
                            tokens
                                .get(index)
                                .cloned()
                                .ok_or_else(|| ParseError::new(format!("-{short} 缺少值")))?
                        };
                        matches.values.insert(spec.long.clone(), value);
                        break;
                    }
                }

                index += 1;
                continue;
            }

            matches.positionals.push(token.clone());
            index += 1;
        }

        for option in &self.options {
            if option.kind == Kind::Flag {
                continue;
            }

            if !matches.values.contains_key(&option.long) {
                if let Some(default) = &option.default {
                    matches.values.insert(option.long.clone(), default.clone());
                } else if option.required {
                    return Err(ParseError::new(format!("缺少必填选项：--{}", option.long)));
                }
            }

            if let Some(value) = matches.values.get(&option.long) {
                match option.kind {
                    Kind::Int => {
                        if value.parse::<i64>().is_err() {
                            return Err(ParseError::new(format!("--{} 必须是整数，收到：{value}", option.long)));
                        }
                    }
                    Kind::Float => {
                        if value.parse::<f64>().is_err() {
                            return Err(ParseError::new(format!("--{} 必须是数字，收到：{value}", option.long)));
                        }
                    }
                    _ => {}
                }

                if !option.choices.is_empty() && !option.choices.contains(value) {
                    return Err(ParseError::new(format!(
                        "--{} 只能是：{}",
                        option.long,
                        option.choices.join(" / ")
                    )));
                }
            }
        }

        Ok(matches)
    }

    pub fn parse_with_help(&self, input: &str) -> Result<Matches, String> {
        self.parse(input).map_err(|error| format!("{error}\n\n{}", self.help()))
    }

    pub fn help(&self) -> String {
        let mut output = format!("用法：{} [选项]", self.name);
        for positional in &self.positionals {
            output.push_str(&format!(" [{positional}]"));
        }
        output.push('\n');

        if !self.options.is_empty() {
            output.push_str("\n选项：\n");
        }

        for option in &self.options {
            let mut line = String::from("  ");
            if let Some(short) = option.short {
                line.push_str(&format!("-{short}, "));
            }
            line.push_str(&format!("--{}", option.long));
            if option.kind != Kind::Flag {
                line.push_str(" <值>");
            }
            line.push_str(&format!("\t{}", option.description));
            if option.required {
                line.push_str("（必填）");
            }
            if let Some(default) = &option.default {
                line.push_str(&format!("（默认：{default}）"));
            }
            output.push_str(&line);
            output.push('\n');
        }

        if !self.positionals.is_empty() {
            output.push_str(&format!("\n位置参数：{}\n", self.positionals.join(" ")));
        }

        output
    }
}

fn tokenize(input: &str) -> Result<Vec<String>, ParseError> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut started = false;

    for character in input.chars() {
        if escaped {
            current.push(character);
            escaped = false;
            started = true;
            continue;
        }

        if character == '\\' {
            escaped = true;
            started = true;
            continue;
        }

        if let Some(active) = quote {
            if character == active {
                quote = None;
            } else {
                current.push(character);
            }
            started = true;
            continue;
        }

        if character == '"' || character == '\'' {
            quote = Some(character);
            started = true;
            continue;
        }

        if character.is_whitespace() {
            if started {
                tokens.push(std::mem::take(&mut current));
                started = false;
            }
            continue;
        }

        current.push(character);
        started = true;
    }

    if quote.is_some() {
        return Err(ParseError::new("引号没有闭合"));
    }
    if escaped {
        current.push('\\');
    }
    if started {
        tokens.push(current);
    }

    Ok(tokens)
}

fn is_negative_number(token: &str) -> bool {
    let Some(rest) = token.strip_prefix('-') else {
        return false;
    };
    !rest.is_empty() && rest.chars().all(|ch| ch.is_ascii_digit() || ch == '.')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parser() -> Parser {
        Parser::new("bottle")
            .flag("random", Some('r'), "随机")
            .flag("send", Some('s'), "发送")
            .string("content", Some('c'), "内容")
            .int("get", Some('g'), "ID")
            .positional("format")
    }

    #[test]
    fn parses_flags_and_values() {
        let matches = parser().parse("-s -c \"你好 世界\" -g 12").unwrap();
        assert!(matches.flag("send"));
        assert_eq!(matches.value("content"), Some("你好 世界"));
        assert_eq!(matches.int("get"), Some(12));
    }

    #[test]
    fn parses_long_equals() {
        let matches = parser().parse("--content=hi --random").unwrap();
        assert_eq!(matches.value("content"), Some("hi"));
        assert!(matches.flag("random"));
    }

    #[test]
    fn parses_positionals_and_negative_numbers() {
        let matches = parser().parse("random -5").unwrap();
        assert_eq!(matches.positional(0), Some("random"));
        assert_eq!(matches.positional(1), Some("-5"));
    }

    #[test]
    fn rejects_unknown_option() {
        assert!(parser().parse("-x").is_err());
        assert!(parser().parse("--nope").is_err());
    }

    #[test]
    fn validates_required_and_choices() {
        let parser = Parser::new("test")
            .string("mode", Some('m'), "")
            .required("mode")
            .choices("mode", &["a", "b"]);
        assert!(parser.parse("").is_err());
        assert!(parser.parse("-m c").is_err());
        assert!(parser.parse("-m a").is_ok());
    }

    #[test]
    fn help_lists_options() {
        let help = parser().help();
        assert!(help.contains("--random"));
        assert!(help.contains("--content"));
        assert!(help.contains("位置参数"));
    }
}
