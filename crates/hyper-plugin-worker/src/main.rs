//! 插件 worker：独立进程，加载原生 .so 插件并执行钩子。
//! 主程序只与 worker 通信；重载插件 = 重启本进程，主程序不重启。

use std::ffi::{CStr, CString, c_char, c_void};
use std::io::{BufRead, Write};

use hyper_plugin_sdk::{ABI_VERSION, HostApi, HookCallback};
use serde_json::{Value, json};

struct Hook {
    name: String,
    callback: HookCallback,
    user: *mut c_void,
}

struct Command {
    callback: HookCallback,
    user: *mut c_void,
}

#[derive(Default)]
struct Registry {
    hooks: Vec<Hook>,
    commands: Vec<Command>,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let plugin_path = args.next().ok_or("usage: hyper-plugin-worker <plugin.so>")?;

    unsafe {
        let library = libloading::Library::new(&plugin_path)?;

        let abi: libloading::Symbol<extern "C" fn() -> u32> = library.get(b"hyper_plugin_abi")?;
        if abi() != ABI_VERSION {
            return Err(format!("plugin ABI mismatch: got {}, expected {ABI_VERSION}", abi()).into());
        }

        let init: libloading::Symbol<extern "C" fn(*const HostApi) -> *mut c_void> =
            library.get(b"hyper_plugin_init")?;
        let shutdown: libloading::Symbol<extern "C" fn(*mut c_void)> =
            library.get(b"hyper_plugin_shutdown")?;

        let mut registry = Registry::default();
        let host = HostApi {
            abi_version: ABI_VERSION,
            host_ctx: &mut registry as *mut Registry as *mut c_void,
            log: host_log,
            register_hook: host_register_hook,
            register_command: host_register_command,
        };

        let plugin_ctx = init(&host);
        eprintln!(
            "worker: plugin loaded, hooks={}, commands={}",
            registry.hooks.len(),
            registry.commands.len()
        );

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
                    dispatch(&registry.hooks, &payload, &event_id);
                }
                Some("command") => {
                    let params = value.get("params").cloned().unwrap_or(Value::Null);
                    let event_id = params.get("event_id").cloned().unwrap_or(Value::Null);
                    let payload = serde_json::to_string(&params)?;
                    for command in &registry.commands {
                        if let Some(action) = call_hook(command.callback, command.user, &payload) {
                            emit_action(&action, &event_id);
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

fn emit_action(action: &str, event_id: &Value) {
    let action = serde_json::from_str::<Value>(action).unwrap_or(Value::String(action.to_string()));
    let _ = writeln!(
        std::io::stdout(),
        "{}",
        json!({"event_id": event_id, "action": action})
    );
    let _ = std::io::stdout().flush();
}

fn call_hook(callback: HookCallback, user: *mut c_void, payload: &str) -> Option<String> {
    let payload = CString::new(payload).ok()?;
    let mut capacity = 8192usize;

    loop {
        let mut buffer = vec![0u8; capacity];
        let written = callback(
            user,
            payload.as_ptr(),
            buffer.as_mut_ptr() as *mut c_char,
            capacity,
        );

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
    registry.hooks.push(Hook {
        name,
        callback,
        user,
    });
    registry.hooks.len() as u64
}

extern "C" fn host_register_command(
    ctx: *mut c_void,
    _name: *const c_char,
    _description: *const c_char,
    callback: HookCallback,
    user: *mut c_void,
) -> u64 {
    let registry = unsafe { &mut *(ctx as *mut Registry) };
    registry.commands.push(Command { callback, user });
    registry.commands.len() as u64
}
