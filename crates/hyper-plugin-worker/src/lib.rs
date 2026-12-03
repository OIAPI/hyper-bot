//! 插件 worker：独立进程，加载原生 .so 插件并执行钩子/命令。
//! 主程序只与 worker 通信；重载插件 = 重启本进程，主程序不重启。

use std::ffi::{CStr, CString, c_char, c_void};
use std::io::{BufRead, Write};
use std::time::{Duration, Instant};

use hyper_plugin_sdk::{ABI_VERSION, HookCallback, HostApi};
use serde_json::{Value, json};

struct Hook {
    name: String,
    callback: HookCallback,
    user: *mut c_void,
}

struct Command {
    name: String,
    options: Value,
    callback: HookCallback,
    user: *mut c_void,
    last_run: Option<Instant>,
}

#[derive(Default)]
struct Registry {
    hooks: Vec<Hook>,
    commands: Vec<Command>,
    config_schema: Option<Value>,
}

pub fn run_path(plugin_path: &str) -> Result<(), Box<dyn std::error::Error>> {
    unsafe {
        let library = libloading::Library::new(plugin_path)?;

        let abi: libloading::Symbol<extern "C" fn() -> u32> = library.get(b"hyper_plugin_abi")?;
        if abi() != ABI_VERSION {
            return Err(format!("plugin ABI mismatch: got {}, expected {ABI_VERSION}", abi()).into());
        }

        let init: libloading::Symbol<unsafe extern "C" fn(*const HostApi) -> *mut c_void> =
            library.get(b"hyper_plugin_init")?;
        let shutdown: libloading::Symbol<unsafe extern "C" fn(*mut c_void)> = library.get(b"hyper_plugin_shutdown")?;

        let mut registry = Registry::default();
        let host = HostApi {
            abi_version: ABI_VERSION,
            host_ctx: &mut registry as *mut Registry as *mut c_void,
            log: host_log,
            register_hook: host_register_hook,
            register_command: host_register_command,
            register_config: host_register_config,
            emit_action: host_emit_action,
            register_help: host_register_help,
        };

        let plugin_ctx = init(&host);
        eprintln!(
            "worker: plugin loaded, hooks={}, commands={}",
            registry.hooks.len(),
            registry.commands.len()
        );
        let _ = writeln!(
            std::io::stdout(),
            "{}",
            json!({
                "ready": true,
                "hooks": registry.hooks.len(),
                "commands": registry.commands.len(),
            })
        );
        let _ = std::io::stdout().flush();

        let stdin = std::io::stdin();
        for line in stdin.lock().lines() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            let Ok(value) = serde_json::from_str::<Value>(&line) else {
                continue;
            };

            match value.get("method").and_then(|method| method.as_str()) {
                Some("event") => {
                    let params = value.get("params").cloned().unwrap_or(Value::Null);
                    let event_id = params.get("event_id").cloned().unwrap_or(Value::Null);
                    let session = params.get("session").cloned().unwrap_or(params.clone());
                    let payload = serde_json::to_string(&session)?;

                    if run_commands(&mut registry.commands, &session, &payload, &event_id) {
                        continue;
                    }

                    dispatch(&registry.hooks, &payload, &event_id);
                }
                Some("command") => {
                    let params = value.get("params").cloned().unwrap_or(Value::Null);
                    let event_id = params.get("event_id").cloned().unwrap_or(Value::Null);
                    let payload = serde_json::to_string(&params)?;
                    for command in &mut registry.commands {
                        if let Some(action) = call_hook(command.callback, command.user, &payload) {
                            emit_action(&action, &event_id);
                            command.last_run = Some(Instant::now());
                        }
                    }
                }
                Some("shutdown") => break,
                _ => {}
            }
        }

        shutdown(plugin_ctx);
        drop(library);
    }

    Ok(())
}

fn run_commands(commands: &mut [Command], session: &Value, payload: &str, event_id: &Value) -> bool {
    let content = session
        .get("command_text")
        .and_then(|content| content.as_str())
        .filter(|content| !content.is_empty())
        .or_else(|| session.get("plain_text").and_then(|content| content.as_str()))
        .or_else(|| session.get("content").and_then(|content| content.as_str()))
        .unwrap_or("");

    for command in commands {
        let Some(arguments) = match_command(content, &command.name) else {
            continue;
        };

        if let Some(required) = command.options.get("permission").and_then(|value| value.as_str()) {
            let role = session.get("role").and_then(|role| role.as_str()).unwrap_or("member");
            if !role_allows(role, required) {
                continue;
            }
        }

        let cooldown = command
            .options
            .get("cooldown_ms")
            .and_then(|cooldown| cooldown.as_u64())
            .unwrap_or(0);
        if cooldown > 0
            && let Some(last_run) = command.last_run
            && last_run.elapsed() < Duration::from_millis(cooldown)
        {
            continue;
        }

        let mut command_session = session.clone();
        if let Some(object) = command_session.as_object_mut() {
            object.insert("content".to_string(), Value::String(arguments.clone()));
            object.insert("plain_text".to_string(), Value::String(arguments.clone()));
            object.insert("command_text".to_string(), Value::String(arguments));
        }
        let command_payload = serde_json::to_string(&command_session).unwrap_or_default();

        if let Some(action) = call_hook(command.callback, command.user, &command_payload) {
            emit_action(&action, event_id);
            command.last_run = Some(Instant::now());
            return true;
        }

        // 命令不处理时继续尝试其它命令 / 钩子
        let _ = payload;
    }

    false
}

fn role_allows(role: &str, required: &str) -> bool {
    let rank = |role: &str| match role {
        "owner" => 3,
        "admin" => 2,
        "member" => 1,
        _ => 0,
    };

    rank(role) >= rank(required)
}

fn match_command(content: &str, name: &str) -> Option<String> {
    let text = content.trim().trim_start_matches('/').trim();

    if text == name {
        return Some(String::new());
    }

    let rest = text.strip_prefix(name)?;
    if let Some(arguments) = rest.strip_prefix(' ') {
        return Some(arguments.trim().to_string());
    }

    None
}

fn dispatch(hooks: &[Hook], payload: &str, event_id: &Value) {
    for hook in hooks {
        if hook.name != "bot/message"
            && hook.name != "bot/event"
            && hook.name != "bot/notice"
            && hook.name != "bot/request"
        {
            continue;
        }

        if let Some(action) = call_hook(hook.callback, hook.user, payload) {
            emit_action(&action, event_id);
            return;
        }
    }
}

static EMIT_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn emit_action(action: &str, event_id: &Value) {
    let action = serde_json::from_str::<Value>(action).unwrap_or(Value::String(action.to_string()));
    let _guard = EMIT_LOCK.lock();
    let _ = writeln!(std::io::stdout(), "{}", json!({"event_id": event_id, "action": action}));
    let _ = std::io::stdout().flush();
}

fn call_hook(callback: HookCallback, user: *mut c_void, payload: &str) -> Option<String> {
    let payload = CString::new(payload).ok()?;
    let mut capacity = 8192usize;

    loop {
        let mut buffer = vec![0u8; capacity];
        let written = callback(user, payload.as_ptr(), buffer.as_mut_ptr() as *mut c_char, capacity);

        if written == 0 {
            return None;
        }

        if written > capacity {
            capacity = written;
            continue;
        }

        buffer.truncate(written);
        return Some(String::from_utf8_lossy(&buffer).to_string());
    }
}

extern "C" fn host_log(_ctx: *mut c_void, level: *const c_char, message: *const c_char) {
    let level = unsafe { CStr::from_ptr(level) }.to_string_lossy();
    let message = unsafe { CStr::from_ptr(message) }.to_string_lossy();
    eprintln!("[plugin:{level}] {message}");
}

extern "C" fn host_register_hook(
    ctx: *mut c_void,
    name: *const c_char,
    callback: HookCallback,
    user: *mut c_void,
) -> u64 {
    let registry = unsafe { &mut *(ctx as *mut Registry) };
    let name = unsafe { CStr::from_ptr(name) }.to_string_lossy().to_string();
    registry.hooks.push(Hook { name, callback, user });
    registry.hooks.len() as u64
}

extern "C" fn host_register_command(
    ctx: *mut c_void,
    name: *const c_char,
    _description: *const c_char,
    options: *const c_char,
    callback: HookCallback,
    user: *mut c_void,
) -> u64 {
    let registry = unsafe { &mut *(ctx as *mut Registry) };
    let name = unsafe { CStr::from_ptr(name) }.to_string_lossy().to_string();
    let options: Value = unsafe { CStr::from_ptr(options) }
        .to_str()
        .ok()
        .and_then(|text| serde_json::from_str(text).ok())
        .unwrap_or(json!({}));

    registry.commands.push(Command {
        name,
        options,
        callback,
        user,
        last_run: None,
    });
    registry.commands.len() as u64
}

extern "C" fn host_register_config(ctx: *mut c_void, schema: *const c_char) {
    let registry = unsafe { &mut *(ctx as *mut Registry) };
    let schema = unsafe { CStr::from_ptr(schema) }
        .to_str()
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(text).ok());

    if let Some(schema) = schema {
        registry.config_schema = Some(schema.clone());
        let _ = writeln!(std::io::stdout(), "{}", json!({"config_schema": schema}));
        let _ = std::io::stdout().flush();
    }
}

extern "C" fn host_register_help(_ctx: *mut c_void, text: *const c_char) {
    // 只在插件目录（有 plugin.toml）写 help.txt，避免手工测试污染当前目录。
    if !std::path::Path::new("plugin.toml").exists() {
        return;
    }
    let text = unsafe { CStr::from_ptr(text) }.to_string_lossy().to_string();
    let _ = std::fs::write("help.txt", text);
}

extern "C" fn host_emit_action(ctx: *mut c_void, action: *const c_char) {
    let _ = ctx;
    let action = unsafe { CStr::from_ptr(action) }.to_string_lossy().to_string();
    emit_action(&action, &Value::Null);
}
