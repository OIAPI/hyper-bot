# Hyper Bot v4 架构（Rust + Laravel Rust + 万物皆插件 + Satori 优先）

> 状态：Phase 1 骨架已可编译运行；主程序与插件进程分离，插件可热重载。
> 决策来源：2026-12-02 与用户确认（Rust 核心 + 子进程插件；laravel-rust；Vue 3 重写前端；SQLite 默认 + 可选 MySQL/PgSQL；TOML 配置）。

---

## 1. 一句话架构

Rust 主程序（Laravel Rust / Axum + Tokio）只负责「生命周期 + 事件总线 + 存储 + 日志 + 插件监督」；
协议、WebUI 页面、CLI 命令、定时任务、更新、日志查看都由插件提供；
插件是独立子进程，通过 JSON-RPC（stdin/stdout 逐行）与主程序通信。
**改插件 = 重启该插件进程，主程序不重启。**

---

## 2. 目录

```
hyper-bot/
├── Cargo.toml
├── .env                         # APP_* / DB_* / HYPER_*
├── data/                     # 运行时数据（升级永不覆盖）
│   ├── plugins/<id>/            # 已安装插件（plugin.toml + 入口）
│   ├── logs/hyper.jsonl         # 结构化日志
│   ├── update/                  # 更新下载与解压暂存
│   └── database.sqlite          # 默认 SQLite
├── src/
│   ├── app.rs                   # 服务注册、路由、boot 钩子
│   ├── config/hyper.rs          # HYPER_* 配置段
│   ├── console/hyper.rs         # CLI：plugin:* / update:* / logs:tail / doctor / bot:run
│   ├── services/hyper/
│   │   ├── log.rs               # JSONL 结构化日志
│   │   ├── plugin.rs            # 插件清单 + 子进程监督 + JSON-RPC + 协议路由
│   │   └── runtime.rs           # 事件分发到所有插件
│   └── bin/
│       └── satori-plugin.rs     # Satori 协议插件（子进程）
├── crates/
│   ├── hyper-plugin-sdk/        # 原生插件 SDK（Context/Session/钩子宏）
│   ├── hyper-plugin-worker/     # 插件 worker：加载 .so、执行钩子
│   └── hello-plugin/            # 原生插件示例（cdylib）
│   ├── http/                    # WebUI/API 处理器
│   └── routes/                  # web / api / channels
├── database/migrations/         # hyper_kv / hyper_zset / hyper_logs / hyper_plugins
└── resources/                   # 前端（Phase 3 重写为 Vue 3）
```

---

## 3. 插件协议（JSON-RPC 2.0，逐行）

### 3.1 清单 `data/plugins/<id>/plugin.toml`

```toml
id = "echo"
name = "Echo Plugin"
version = "0.1.0"
description = "示例插件"
entry = ["bash", "run.sh"]      # 任意可执行：Rust / PHP / Go / Shell
enabled = true
auto_start = true
hooks = ["message", "notice"]   # 主程序分发的钩子
```

### 3.2 握手

主程序启动插件后发送：

```json
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"id":"echo","core":"hyper-bot/0.1","protocol":"satori"}}
```

插件可回 `result`，并主动发 `ready` 通知。

### 3.3 事件

主程序推送：

```json
{"jsonrpc":"2.0","method":"event","params":{"sn":1,"type":"message-created","channel":{"id":"..."},"message":{"content":"..."}}}
```

插件向主程序发：

```json
{"jsonrpc":"2.0","method":"log","params":{"level":"info","message":"处理完成"}}
{"jsonrpc":"2.0","method":"message.send","params":{"channel_id":"...","content":"..."}}
{"jsonrpc":"2.0","method":"storage.get","params":{"key":"foo"}}
```

（`message.send` / `storage.*` 在 Phase 2 接到主程序能力层。）

### 3.4 原生插件（.so + 插件 worker）

业务插件优先用 Rust 原生 ABI，写法与 LuckyLilliaBot 的 `apply(ctx)` 类似：

```rust
use hyper_plugin_sdk::{Hyper, export_plugin};

fn apply(hyper: &mut Hyper) {
    hyper.on_message(|session| {
        if session.stripped_content() == "ping" {
            Some(r#"{"type":"reply","content":"pong"}"#.to_string())
        } else {
            None
        }
    });
}

export_plugin!(apply);
```

- 返回 `Some(action)` = 消费该事件；返回 `None` = 交给后续插件（等价于 `next()`）；
- 钩子：`on_message` / `on_event` / `on_notice` / `on_request` / `command` / `command_with`；
- 能力：`hyper.log`、`hyper.storage()`（插件目录下 data/ 的 JSON 文件）、
  `hyper.http_get`、`hyper.http_post_json`、`hyper.interval`、`hyper.config::<T>()`、
  `hyper.config_schema(json!({...}))`；
- 命令选项：`cooldown_ms` 已生效；`permission` / 参数 schema 后续接入；
- 插件配置：`data/plugins/<id>/config.json` 会以 `HYPER_PLUGIN_CONFIG` 传给 worker；
- Satori 事件在主程序侧转换为扁平 Session（platform/self_id/channel_id/guild_id/
  user_id/user_name/message_id/content/is_direct）。

- 编译为 `cdylib`（`libhello_plugin.so`），清单 `entry = ["libhello_plugin.so"]`；
- 主程序不直接 dlopen：由 `hyper-plugin-worker` 独立进程加载 `.so`、注册钩子、执行回调；
- 主程序只与 worker 通信；**重载插件 = 重启该 worker 进程**，主程序不重启；
- ABI 版本由 `hyper_plugin_abi()` 校验；目前只接受同版本 Rust SDK；
- 回调通过宿主提供的缓冲区返回 JSON（避免跨分配器释放）；
- 动作类型：`{"type":"reply","content":"..."}` / `{"type":"send","channel_id":"...","content":"..."}`，主程序补全会话并交给协议插件发送。

### 3.5 内置协议插件（默认关闭）

Satori、OneBot v11、Milky、QQ 官方机器人编译进主程序，用隐藏子命令 __protocol 启动；发布时不需要额外可执行文件：

| 插件 | protocol | 默认 | 配置 |
|---|---|---|---|
| satori | satori | 关闭 | endpoint / token / platform |
| onebot | onebot | 关闭 | ws_url / http_url / token |
| milky | milky | 关闭 | ws_url / http_url / token |
| qqbot | qqbot | 关闭 | app_id / secret / mode / webhook_port |
| qqbot | qqbot | 关闭 | app_id / secret / mode / webhook_port |

- 首次启动会把 manifest/run.sh/config.json 写入 data/plugins/<id>/，已存在则不覆盖；
- 开启方式：WebUI 插件页「启用」，或 cargo run -- plugin:enable satori|onebot|milky；
- 协议插件都把事件转换成 Satori 事件格式，扩展插件无需关心底层协议；
- 同一时间建议只启用一个协议插件（发送动作默认路由到当前运行的协议插件）。

## 3.6 热重载 / 软重启

- `plugin:reload <id>`：停止该插件进程 → 重新拉起（主程序不动）；
- `plugin:reload`：全部插件重载；
- 插件进程崩溃时由监督器重启并写日志；
- 主程序可继续服务 WebUI 与其它插件。

---

## 4. 协议：Satori 默认（协议插件）

协议也是插件：主程序不包含任何 Satori 代码。`kind = "protocol"` 的插件负责连接 SDK；
它通过 JSON-RPC 把事件上报给主程序，主程序只做转发：

- 协议插件 → 主程序：`{"method":"event","params":<Satori 事件>}`
- 主程序 → 协议插件：`{"method":"send","params":{"channel_id":"...","content":"<message>..."}}`
- 主程序 → 其它插件：`{"method":"event","params":<Satori 事件>}`
- 协议插件不会收到自己的事件（避免回环）

Satori 协议细节：

- 事件：`ws(s)://<endpoint>/v1/events`
  - 连接后 10s 内发 `IDENTIFY(op=3, body={token, sn})`
  - 每 10s 发 `PING(op=1)`，收 `PONG(op=2)`
  - `EVENT(op=0)` 的 `body` 即 Satori 事件
  - `sn` 用于断线会话恢复
- API：`POST /v1/{resource}.{method}`
  - 头：`Authorization: Bearer <token>`、`Satori-Platform`、`Satori-User-ID`
  - 消息编码：XML 风格元素（`<at id="..."/>`、`<img src="..."/>` 等）
- 旧协议（OneBot / Milky / QQ 官方）作为**可选插件**，默认不启用；OneBot 仅保留兼容层。

---

## 5. 日志

结构化 JSONL，每行：

```json
{"ts":1796223647291,"level":"info","channel":"plugin","message":"插件 echo 已启动","fields":{}}
```

- channel：`runtime` / `plugin` / `satori` / `update` / `cli` / `storage`
- CLI：`hyper logs:tail --lines 200`
- WebUI：Phase 3 日志页（过滤 channel/level、实时 tail）
- 需要记录的关键动作：插件启停/重载、更新检查、更新下载、解压、协议连接/断开、事件分发、CLI 每条命令的执行结果。

---

## 6. CLI

```bash
hyper doctor
hyper migrate
hyper plugin:list
hyper plugin:install <git-url|dir|zip> [--id name] [--no-start]
hyper plugin:start|stop|reload|remove <id>
hyper update:check
hyper update:apply
hyper logs:tail --lines 200
hyper bot:run            # 前台跑机器人（插件 + Satori）
hyper                    # 默认：HTTP 服务 + WebUI + 机器人
```

插件安装目标为 `data/plugins/<id>/`；旧的 `help.php` 安装命令将改为调用同一套安装逻辑（Phase 2）。

---

## 7. 数据库

默认 SQLite（`data/database.sqlite`），`Cargo.toml` 切 feature 可换 MySQL/PgSQL。

表：

- `hyper_kv(k PRIMARY KEY, v TEXT, expires_at BIGINT)`
- `hyper_zset(id, k, member, score_micros)` + `(k, score_micros)` 索引
- `hyper_logs(id, level, channel, message, fields, created_at)`
- `hyper_plugins(id, name, version, status, enabled, updated_at)`

账号作用域沿用 `acct:{账号}:` 前缀（Phase 2 接入）。

---

## 8. 分阶段

- **Phase 1（已完成）**：Rust 核心、配置、迁移、JSONL 日志、插件监督 + JSON-RPC、Satori 协议插件（WS 事件 + message.create）、CLI（plugin/update/logs/doctor/message:send）。
- **Phase 2（进行中）**：插件能力层（storage、http、schedule、config、ui、消息发送）、事件钩子与账号作用域、更新替换/回滚、PHP 插件宿主（可选）。
- **Phase 3**：Vue 3 + Vite 前端重写、WebUI API、日志/插件/协议页面、Inertia 接入。
- **Phase 4**：内置插件迁移（Bottle/Draw/Fq/Idea/Msg/Reply → 新钩子），发布流程。

---

## 9. 已知取舍

- laravel-rust 目前是 0.x beta，API 可能破坏性变化；Cargo.lock 需锁定版本，升级前先跑测试。
- 子进程插件有进程间开销，但换来真正的热重载与语言无关；高频路径（协议收发）保留在主程序内。
- 前端构建使用 Node（仅构建期），运行期不依赖 Node/Python。
