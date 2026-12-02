//! Hyper Bot 原生插件 SDK：插件作者只看到 Context / Session / 钩子，
//! 与宿主的通信由插件 worker 负责。

use std::ffi::{CStr, CString, c_char, c_void};

pub const ABI_VERSION: u32 = 1;

/// 宿主调用钩子时写入插件提供的缓冲区，避免跨分配器释放。
/// 返回 0 表示不处理；返回字节数表示已写入（不含 NUL）；
/// 返回值大于 out_cap 时表示所需字节数（含 NUL），宿主扩容后重试。
pub type HookCallback = extern "C" fn(
    user: *mut c_void,
    payload: *const c_char,
    out: *mut c_char,
    out_cap: usize,
) -> usize;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct HostApi {
    pub abi_version: u32,
    pub host_ctx: *mut c_void,
    pub log: extern "C" fn(*mut c_void, *const c_char, *const c_char),
    pub register_hook:
        extern "C" fn(*mut c_void, *const c_char, HookCallback, *mut c_void) -> u64,
    pub register_command: extern "C" fn(
        *mut c_void,
        *const c_char,
        *const c_char,
        HookCallback,
        *mut c_void,
    ) -> u64,
}

#[derive(Debug, Default, Clone, serde::Deserialize)]
pub struct Session {
    #[serde(default)]
    pub platform: String,
    #[serde(default)]
    pub self_id: String,
    #[serde(default)]
    pub channel_id: String,
    #[serde(default)]
    pub guild_id: String,
    #[serde(default)]
    pub user_id: String,
    #[serde(default)]
    pub message_id: String,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub is_direct: bool,
    #[serde(default)]
    pub user_name: String,
}

impl Session {
    /// 去掉开头对机器人的 @ 及空白（简化版，与 Satori 的 stripped content 对齐）。
    pub fn stripped_content(&self) -> &str {
        let mut text = self.content.trim_start();

        while let Some(rest) = text.strip_prefix("<at ") {
            match rest.find("/>") {
                Some(end) => text = rest[end + 2..].trim_start(),
                None => break,
            }
        }

        text
    }

    pub fn user_name(&self) -> &str {
        if self.user_name.is_empty() {
            &self.user_id
        } else {
            &self.user_name
        }
    }
}

pub struct Context {
    host: HostApi,
}

impl Context {
    pub fn new(host: HostApi) -> Self {
        Self { host }
    }

    pub fn log(&self, level: &str, message: &str) {
        let level = CString::new(level).unwrap_or_default();
        let message = CString::new(message).unwrap_or_default();
        unsafe {
            (self.host.log)(self.host.host_ctx, level.as_ptr(), message.as_ptr());
        }
    }

    /// 注册消息钩子：返回 None 表示不处理，返回 Some(JSON) 表示动作。
    pub fn on_message<F>(&mut self, handler: F)
    where
        F: Fn(&Session) -> Option<String> + Send + Sync + 'static,
    {
        self.register_hook("bot/message", handler);
    }

    /// 注册事件钩子（notice/request/meta 等）。
    pub fn on_event<F>(&mut self, handler: F)
    where
        F: Fn(&Session) -> Option<String> + Send + Sync + 'static,
    {
        self.register_hook("bot/event", handler);
    }

    pub fn register_hook<F>(&mut self, hook: &str, handler: F)
    where
        F: Fn(&Session) -> Option<String> + Send + Sync + 'static,
    {
        let name = CString::new(hook).unwrap_or_default();
        let user = Box::into_raw(Box::new(handler)) as *mut c_void;
        unsafe {
            (self.host.register_hook)(
                self.host.host_ctx,
                name.as_ptr(),
                trampoline::<F>,
                user,
            );
        }
    }

    /// 简单命令注册：命令文本直接作为 payload 的 content 传给回调。
    pub fn command<F>(&mut self, name: &str, description: &str, handler: F)
    where
        F: Fn(&Session) -> Option<String> + Send + Sync + 'static,
    {
        let name = CString::new(name).unwrap_or_default();
        let description = CString::new(description).unwrap_or_default();
        let user = Box::into_raw(Box::new(handler)) as *mut c_void;
        unsafe {
            (self.host.register_command)(
                self.host.host_ctx,
                name.as_ptr(),
                description.as_ptr(),
                trampoline::<F>,
                user,
            );
        }
    }
}

extern "C" fn trampoline<F>(
    user: *mut c_void,
    payload: *const c_char,
    out: *mut c_char,
    out_cap: usize,
) -> usize
where
    F: Fn(&Session) -> Option<String>,
{
    let text = unsafe { CStr::from_ptr(payload) }
        .to_str()
        .unwrap_or("{}");
    let session: Session = serde_json::from_str(text).unwrap_or_default();
    let handler = unsafe { &*(user as *const F) };
    let Some(response) = handler(&session) else {
        return 0;
    };
    let bytes = response.as_bytes();

    if bytes.len() + 1 > out_cap {
        return bytes.len() + 1;
    }

    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out as *mut u8, bytes.len());
        *(out as *mut u8).add(bytes.len()) = 0;
    }

    bytes.len()
}

#[macro_export]
macro_rules! export_plugin {
    ($apply:path) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn hyper_plugin_abi() -> u32 {
            $crate::ABI_VERSION
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn hyper_plugin_init(host: *const $crate::HostApi) -> *mut core::ffi::c_void {
            let api = unsafe { *host };
            if api.abi_version != $crate::ABI_VERSION {
                return core::ptr::null_mut();
            }
            let mut ctx = $crate::Context::new(api);
            $apply(&mut ctx);
            core::ptr::null_mut()
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn hyper_plugin_shutdown(_ctx: *mut core::ffi::c_void) {}
    };
}
