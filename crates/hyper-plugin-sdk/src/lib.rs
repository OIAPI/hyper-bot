//! Hyper Bot 原生插件 SDK：插件作者只看到 Hyper / Session / 钩子，
//! 与宿主的通信由插件 worker 负责。

use std::ffi::{CStr, CString, c_char, c_void};
use std::path::PathBuf;

pub mod args;
pub mod elements;

pub const ABI_VERSION: u32 = 2;

/// 宿主调用钩子时写入插件提供的缓冲区，避免跨分配器释放。
/// 返回 0 表示不处理；返回字节数表示已写入（不含 NUL）；
/// 返回值大于 out_cap 时表示所需字节数（含 NUL），宿主扩容后重试。
pub type HookCallback =
    extern "C" fn(user: *mut c_void, payload: *const c_char, out: *mut c_char, out_cap: usize) -> usize;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct HostApi {
    pub abi_version: u32,
    pub host_ctx: *mut c_void,
    pub log: extern "C" fn(*mut c_void, *const c_char, *const c_char),
    pub register_hook: extern "C" fn(*mut c_void, *const c_char, HookCallback, *mut c_void) -> u64,
    pub register_command:
        extern "C" fn(*mut c_void, *const c_char, *const c_char, *const c_char, HookCallback, *mut c_void) -> u64,
    pub register_config: extern "C" fn(*mut c_void, *const c_char),
    pub emit_action: extern "C" fn(*mut c_void, *const c_char),
    /// 注册插件帮助文本（写入插件目录 help.txt，供 help 插件/CLI 读取）。
    pub register_help: extern "C" fn(*mut c_void, *const c_char),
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
    /// 去掉标签后的纯文本（由主程序计算）
    #[serde(default)]
    pub plain_text: String,
    /// 命令匹配用文本（已去掉开头 @机器人）
    #[serde(default)]
    pub command_text: String,
    #[serde(default)]
    pub self_name: String,
    #[serde(default)]
    pub mentions: Vec<String>,
    #[serde(default)]
    pub elements: Vec<elements::Element>,
    #[serde(default)]
    pub is_direct: bool,
    #[serde(default)]
    pub user_name: String,
    /// owner / admin / member
    #[serde(default)]
    pub role: String,
}

impl Session {
    /// 去掉标签、开头对机器人的 @ 及空白后的文本。
    pub fn stripped_content(&self) -> &str {
        if !self.command_text.is_empty() {
            return self.command_text.trim();
        }

        let text = if self.plain_text.is_empty() {
            self.content.trim_start()
        } else {
            self.plain_text.trim()
        };

        if self.self_name.is_empty() {
            return text;
        }

        text.strip_prefix(&format!("@{}", self.self_name))
            .unwrap_or(text)
            .trim_start()
    }

    pub fn user_name(&self) -> &str {
        if self.user_name.is_empty() {
            &self.user_id
        } else {
            &self.user_name
        }
    }
}

/// 插件上下文。钩子返回 Some(action) 表示消费这条事件；
/// 返回 None 表示交给后续插件（等价于 LuckyLilliaBot 的 next()）。
#[derive(Clone)]
pub struct Hyper {
    host: HostApi,
}

// Safety: Hyper only stores the host API table + opaque context pointer.
// Plugin callbacks run on the worker's main thread (or SDK timer threads);
// host functions are thread-safe: log uses stderr, emit serializes stdout,
// register_* only runs during plugin init.
unsafe impl Send for Hyper {}
unsafe impl Sync for Hyper {}

impl Hyper {
    pub fn new(host: HostApi) -> Self {
        Self { host }
    }

    /// 插件自己的数据目录（插件目录下的 data/）。
    pub fn data_dir(&self) -> PathBuf {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join("data")
    }

    pub fn log(&self, level: &str, message: &str) {
        let level = CString::new(level).unwrap_or_default();
        let message = CString::new(message).unwrap_or_default();
        (self.host.log)(self.host.host_ctx, level.as_ptr(), message.as_ptr());
    }

    /// 注册消息钩子：返回 None 表示不处理，返回 Some(JSON) 表示动作。
    pub fn on_message<F>(&mut self, handler: F)
    where
        F: Fn(&Session) -> Option<String> + Send + Sync + 'static,
    {
        self.register_hook("bot/message", handler);
    }

    /// 直接内容精确触发：用户发 "你好" 就回复。
    /// 回复支持 {user_name} {user_id} {channel_id} {content} 占位符。
    pub fn on_text(&mut self, text: &str, reply: &str) {
        let text = text.to_string();
        let reply = reply.to_string();
        self.on_message(move |session| {
            if session.stripped_content() == text.as_str() {
                Some(reply_action(render_template(&reply, session)))
            } else {
                None
            }
        });
    }

    /// 直接内容包含触发（例如消息里出现 "你好"）。
    pub fn on_text_contains(&mut self, text: &str, reply: &str) {
        let text = text.to_string();
        let reply = reply.to_string();
        self.on_message(move |session| {
            if session.stripped_content().contains(&text) {
                Some(reply_action(render_template(&reply, session)))
            } else {
                None
            }
        });
    }

    /// 注册通用事件钩子（notice/request/meta 等）。
    pub fn on_event<F>(&mut self, handler: F)
    where
        F: Fn(&Session) -> Option<String> + Send + Sync + 'static,
    {
        self.register_hook("bot/event", handler);
    }

    pub fn on_notice<F>(&mut self, handler: F)
    where
        F: Fn(&Session) -> Option<String> + Send + Sync + 'static,
    {
        self.register_hook("bot/notice", handler);
    }

    pub fn on_request<F>(&mut self, handler: F)
    where
        F: Fn(&Session) -> Option<String> + Send + Sync + 'static,
    {
        self.register_hook("bot/request", handler);
    }

    /// 注册帮助文本：首行建议写「名称（id）」，供 help 插件展示。
    pub fn help(&self, text: &str) {
        let text = CString::new(text).unwrap_or_default();
        (self.host.register_help)(self.host.host_ctx, text.as_ptr());
    }

    /// 声明配置 schema（JSON Schema 子集），供 WebUI 生成表单。
    pub fn config_schema(&self, schema: serde_json::Value) {
        let text = CString::new(schema.to_string()).unwrap_or_default();
        (self.host.register_config)(self.host.host_ctx, text.as_ptr());
    }

    /// 读取宿主传入的插件配置（HYPER_PLUGIN_CONFIG）。
    pub fn config<T: serde::de::DeserializeOwned>(&self) -> Option<T> {
        let text = std::env::var("HYPER_PLUGIN_CONFIG").ok()?;
        serde_json::from_str(&text).ok()
    }

    /// 主动发送动作（定时器等后台逻辑使用）。
    pub fn emit(&self, action: serde_json::Value) {
        let text = CString::new(action.to_string()).unwrap_or_default();
        (self.host.emit_action)(self.host.host_ctx, text.as_ptr());
    }

    pub fn register_hook<F>(&mut self, hook: &str, handler: F)
    where
        F: Fn(&Session) -> Option<String> + Send + Sync + 'static,
    {
        let name = CString::new(hook).unwrap_or_default();
        let user = Box::into_raw(Box::new(handler)) as *mut c_void;
        (self.host.register_hook)(self.host.host_ctx, name.as_ptr(), trampoline::<F>, user);
    }

    /// 命令注册：命令文本作为 payload 的 content 传给回调。
    pub fn command<F>(&mut self, name: &str, description: &str, handler: F)
    where
        F: Fn(&Session) -> Option<String> + Send + Sync + 'static,
    {
        self.command_with(name, description, serde_json::json!({}), handler);
    }

    /// 带选项的命令：cooldown_ms / permission / pattern。
    pub fn command_with<F>(&mut self, name: &str, description: &str, options: serde_json::Value, handler: F)
    where
        F: Fn(&Session) -> Option<String> + Send + Sync + 'static,
    {
        let name = CString::new(name).unwrap_or_default();
        let description = CString::new(description).unwrap_or_default();
        let options = CString::new(options.to_string()).unwrap_or_default();
        let user = Box::into_raw(Box::new(handler)) as *mut c_void;
        (self.host.register_command)(
            self.host.host_ctx,
            name.as_ptr(),
            description.as_ptr(),
            options.as_ptr(),
            trampoline::<F>,
            user,
        );
    }

    /// 简单定时器：在插件进程内起线程，到点调用回调。
    pub fn interval<F>(&self, millis: u64, handler: F)
    where
        F: Fn() + Send + 'static,
    {
        let millis = millis.max(10);
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(std::time::Duration::from_millis(millis));
                handler();
            }
        });
    }

    // ---------------- 文件存储 ----------------

    /// 可克隆的存储句柄，便于在钩子闭包里使用（避免借用 hyper）。
    pub fn storage(&self) -> Storage {
        Storage { root: self.data_dir() }
    }

    fn storage_path(&self, key: &str) -> PathBuf {
        let safe: String = key
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        self.data_dir().join(format!("{safe}.json"))
    }

    pub fn storage_get(&self, key: &str) -> Option<String> {
        std::fs::read_to_string(self.storage_path(key)).ok()
    }

    pub fn storage_set(&self, key: &str, value: &str) -> bool {
        let path = self.storage_path(key);
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(path, value).is_ok()
    }

    pub fn storage_del(&self, key: &str) -> bool {
        std::fs::remove_file(self.storage_path(key)).is_ok()
    }

    // ---------------- HTTP（同步） ----------------

    #[cfg(feature = "http")]
    pub fn http_get(&self, url: &str) -> Result<String, String> {
        let response = ureq::get(url)
            .timeout(std::time::Duration::from_secs(10))
            .call()
            .map_err(|error| error.to_string())?;
        response.into_string().map_err(|error| error.to_string())
    }

    #[cfg(feature = "http")]
    pub fn http_get_with_headers(&self, url: &str, headers: &[(&str, &str)]) -> Result<String, String> {
        let mut request = ureq::get(url).timeout(std::time::Duration::from_secs(10));
        for (name, value) in headers {
            request = request.set(name, value);
        }
        let response = request.call().map_err(|error| error.to_string())?;
        response.into_string().map_err(|error| error.to_string())
    }

    #[cfg(feature = "http")]
    pub fn http_post_json(&self, url: &str, body: serde_json::Value) -> Result<String, String> {
        let response = ureq::post(url)
            .timeout(std::time::Duration::from_secs(10))
            .send_json(body)
            .map_err(|error| error.to_string())?;
        response.into_string().map_err(|error| error.to_string())
    }

    #[cfg(feature = "http")]
    pub fn http_post_json_bytes(&self, url: &str, body: serde_json::Value) -> Result<Vec<u8>, String> {
        let response = ureq::post(url)
            .timeout(std::time::Duration::from_secs(10))
            .send_json(body)
            .map_err(|error| error.to_string())?;
        let mut bytes = Vec::new();
        response
            .into_reader()
            .read_to_end(&mut bytes)
            .map_err(|error| error.to_string())?;
        Ok(bytes)
    }
}

#[derive(Clone)]
pub struct Storage {
    root: PathBuf,
}

impl Storage {
    fn path(&self, key: &str) -> PathBuf {
        let safe: String = key
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        self.root.join(format!("{safe}.json"))
    }

    pub fn get(&self, key: &str) -> Option<String> {
        std::fs::read_to_string(self.path(key)).ok()
    }

    pub fn set(&self, key: &str, value: &str) -> bool {
        let path = self.path(key);
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(path, value).is_ok()
    }

    pub fn del(&self, key: &str) -> bool {
        std::fs::remove_file(self.path(key)).is_ok()
    }
}

fn reply_action(text: String) -> String {
    serde_json::json!({"type": "reply", "content": text}).to_string()
}

fn render_template(template: &str, session: &Session) -> String {
    template
        .replace("{user_name}", session.user_name())
        .replace("{user_id}", &session.user_id)
        .replace("{channel_id}", &session.channel_id)
        .replace("{content}", session.stripped_content())
}

extern "C" fn trampoline<F>(user: *mut c_void, payload: *const c_char, out: *mut c_char, out_cap: usize) -> usize
where
    F: Fn(&Session) -> Option<String>,
{
    let text = unsafe { CStr::from_ptr(payload) }.to_str().unwrap_or("{}");
    let session: Session = serde_json::from_str(text).unwrap_or_default();
    let handler = unsafe { &*(user as *const F) };
    let Some(response) = handler(&session) else {
        return 0;
    };
    let bytes = response.as_bytes();

    if bytes.len() + 1 > out_cap {
        return bytes.len() + 1;
    }

    // c_char 在 x86_64 上是 i8、aarch64 上是 u8，显式转成 u8 保证可移植。
    let out = out.cast::<u8>();

    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out, bytes.len());
        *out.add(bytes.len()) = 0;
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

        #[allow(clippy::not_unsafe_ptr_arg_deref)]
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn hyper_plugin_init(host: *const $crate::HostApi) -> *mut core::ffi::c_void {
            let api = unsafe { *host };
            if api.abi_version != $crate::ABI_VERSION {
                return core::ptr::null_mut();
            }
            let mut hyper = $crate::Hyper::new(api);
            $apply(&mut hyper);
            core::ptr::null_mut()
        }

        #[allow(clippy::not_unsafe_ptr_arg_deref)]
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn hyper_plugin_shutdown(_ctx: *mut core::ffi::c_void) {}
    };
}
