//! .env 读写、自动生成与热加载。
//!
//! 用户不需要手写 .env：WebUI 保存后写入文件，后台每 2 秒检测 mtime，
//! 把能热更新的键同步到进程环境；需要重启的键会在设置页提示。

use std::collections::BTreeMap;
use std::sync::Mutex;

use base64::Engine;

/// 修改进程环境变量需要串行化（std::env::set_var 在 Rust 2024 是 unsafe）。
static ENV_LOCK: Mutex<()> = Mutex::new(());

/// 支持热更新的键。
pub const HOT_KEYS: &[&str] = &[
    "HYPER_ADMIN_USER",
    "HYPER_ADMIN_PASSWORD",
    "HYPER_ADMIN_TOKEN",
    "HYPER_OWNERS",
    "HYPER_LOG_LEVEL",
    "HYPER_LOG_MAX_BYTES",
    "HYPER_LOG_MAX_FILES",
    "HYPER_MAX_PLUGINS",
    "HYPER_PLUGIN_MEMORY_MB",
    "HYPER_PLUGIN_TOTAL_MEMORY_MB",
    "HYPER_PLUGIN_DATA_MB",
    "HYPER_SATORI_ENDPOINT",
    "HYPER_SATORI_TOKEN",
    "HYPER_DEFAULT_PROTOCOL",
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
        .any(|ch| ch.is_whitespace() || ch == '#' || ch == '"' || ch == '\\')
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

pub fn set_env_value(key: &str, value: &str) -> std::io::Result<()> {
    let mut updates = BTreeMap::new();
    updates.insert(key.to_string(), value.to_string());
    write_env(&updates)
}

/// 把支持热更新的键写入进程环境。
pub fn apply_hot_env(values: &BTreeMap<String, String>) {
    let Ok(_guard) = ENV_LOCK.lock() else {
        return;
    };

    for key in HOT_KEYS {
        // Safety: ENV_LOCK 串行化所有 set_var / remove_var 调用。
        unsafe {
            if let Some(value) = values.get(*key) {
                std::env::set_var(key, value);
            } else {
                std::env::remove_var(key);
            }
        }
    }
}

fn generate_key() -> String {
    let mut bytes = [0u8; 32];
    if let Ok(raw) = std::fs::read("/dev/urandom") {
        if raw.len() >= 32 {
            bytes.copy_from_slice(&raw[..32]);
        }
    } else {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        for (index, byte) in bytes.iter_mut().enumerate() {
            *byte = ((now >> (index % 16 * 8)) as u8) ^ (index as u8 * 31);
        }
    }

    format!("base64:{}", base64::engine::general_purpose::STANDARD.encode(bytes))
}

/// 没有 .env 时自动从 .env.example 生成，并补一个 APP_KEY。
pub fn ensure_env_file() -> std::io::Result<()> {
    if std::path::Path::new(".env").exists() {
        return Ok(());
    }

    if let Ok(example) = std::fs::read_to_string(".env.example") {
        std::fs::write(".env", example)?;
    }

    let current = read_env();
    let key = current
        .get("APP_KEY")
        .filter(|value| !value.is_empty())
        .cloned()
        .unwrap_or_else(generate_key);

    set_env_value("APP_KEY", &key)?;
    Ok(())
}
