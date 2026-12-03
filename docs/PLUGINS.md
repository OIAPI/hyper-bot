# 写自己的插件

Hyper Bot v4 的插件默认用 Rust 写，编译成 .so，由独立的 worker 进程加载。
主程序不会因为插件崩溃而退出；重载插件只重启该 worker。

## 一分钟生成模板

~~~bash
cargo run -- plugin:new my-plugin
~~~

它会生成：

~~~text
crates/my-plugin-plugin/
├── Cargo.toml
├── plugin.toml
└── src/lib.rs
~~~

然后编辑 crates/my-plugin-plugin/src/lib.rs。

## 最小插件

~~~rust
use hyper_plugin_sdk::{Hyper, export_plugin};

fn apply(hyper: &mut Hyper) {
    hyper.help("示例（my-plugin）\n发送 ping 回复 pong。");

    hyper.on_message(|session| {
        if session.stripped_content() == "ping" {
            Some(r#"{"type":"reply","content":"pong"}"#.to_string())
        } else {
            None
        }
    });
}

export_plugin!(apply);
~~~

plugin.toml：

~~~toml
id = "my-plugin"
name = "我的插件"
version = "0.1.0"
kind = "extension"
entry = ["libmy_plugin_plugin.so"]
enabled = true
auto_start = true
hooks = ["bot/message"]
~~~

## 直接内容触发

不需要命令前缀，用户发什么就触发：

~~~rust
fn apply(hyper: &mut Hyper) {
    hyper.on_text("你好", "你好呀，{user_name}");
    hyper.on_text_contains("天气", "今天天气不错");
}
~~~

- on_text：完全匹配 stripped_content；
- on_text_contains：包含即可；
- 回复支持 {user_name} {user_id} {channel_id} {content}；
- 返回 None 时继续交给后续插件。

## 钩子

| 方法 | 触发 |
|---|---|
| on_message | 收到消息 |
| on_event | 所有事件 |
| on_notice | 通知类事件 |
| on_request | 请求类事件 |
| command / command_with | 命令 |

回调返回 Some(action) 表示消费这条事件；返回 None 表示交给后续插件
（等价于 next()）。

## 动作格式

~~~json
{"type":"reply","content":"文本或 <img src=\"...\"/>"}
~~~

~~~json
{"type":"send","channel_id":"group:123","content":"主动消息"}
~~~

reply 会自动补上当前会话的 channel_id。

## Session 常用字段

| 字段 | 说明 |
|---|---|
| content | 原始内容（含 XML 元素） |
| plain_text | 去标签后的纯文本 |
| command_text | 命令匹配用（去掉 @机器人） |
| user_id / user_name / role | 发送者与权限 |
| channel_id / guild_id | 会话 |
| message_id | 消息 ID |
| elements | 元素列表（img/at 等） |

stripped_content() 会返回适合阅读/匹配的文本。

## 命令

~~~rust
hyper.command("hello", "打个招呼", |session| {
    Some(r#"{"type":"reply","content":"你好"}"#.to_string())
});

hyper.command_with(
    "管理",
    "管理员命令",
    serde_json::json!({"permission":"owner","cooldown_ms":3000}),
    |session| {
        Some(r#"{"type":"reply","content":"ok"}"#.to_string())
    },
);
~~~

- permission：owner / admin / member；
- cooldown_ms：命令冷却；
- 命令参数在 session.stripped_content() 里。

## 参数解析

不要手写 split/flag 解析，直接用 SDK：

~~~rust
use hyper_plugin_sdk::args::Parser;

let parser = Parser::new("my")
    .flag("random", Some('r'), "随机")
    .string("content", Some('c'), "内容")
    .positional("format");
~~~

详见 [ARGS.md](ARGS.md)。

## 配置

~~~rust
hyper.config_schema(serde_json::json!({
  "type":"object",
  "properties": {
    "token": {"type":"string","default":"","description":"接口令牌"}
  }
}));

#[derive(serde::Deserialize)]
struct Config { token: String }

let config: Config = hyper.config().unwrap_or(Config { token: String::new() });
~~~

WebUI 的「配置」按钮会根据 schema 自动生成表单；也可以直接编辑原始 JSON。保存到
data/plugins/<id>/config.json。

## 存储 / HTTP / 定时器

~~~rust
let storage = hyper.storage();
storage.set("count", "1");
let count = storage.get("count");

let body = hyper.http_get("https://example.com")?;
let json = hyper.http_post_json("https://example.com/api", serde_json::json!({"a":1}))?;

hyper.interval(60_000, move || {
    // 每分钟执行一次
});
~~~

## 帮助

~~~rust
hyper.help("我的插件（my-plugin）\n触发词：ping");
~~~

首行会出现在 help 菜单里，详情用 help my-plugin 查看。

## 编译与安装（推荐）

本地开发直接用：

~~~bash
cargo run -- plugin:build my-plugin
~~~

它会：

1. 找到 crates/my-plugin-plugin；
2. cargo build --release；
3. 复制 .so 和 plugin.toml 到 data/plugins/<id>/；
4. 启动或热重载插件。

从 git / zip 安装：

~~~bash
cargo run -- plugin:install <git-url|dir|zip>
~~~

原生插件要求目录里已有 .so，或 target/release、target/debug 里有同名 .so；
否则会提示先运行 plugin:build。

## 手动安装

~~~bash
cargo build -p my-plugin-plugin
cp target/debug/libmy_plugin_plugin.so data/plugins/my-plugin/
cp crates/my-plugin-plugin/plugin.toml data/plugins/my-plugin/
cargo run -- plugin:enable my-plugin
~~~

## 调试

~~~bash
cargo run -- event:emit "ping"
cargo run -- logs:tail --lines 200
cargo run -- plugin:reload my-plugin
~~~

## 发布

把插件目录（Cargo.toml、plugin.toml、src）推到 Git 仓库，
用户用 plugin:install <git-url> 安装后自行编译；
或者直接发布编译好的 .so 与 plugin.toml。