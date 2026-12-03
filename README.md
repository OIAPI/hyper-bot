# Hyper Bot v4

一个用 Rust 重写的「万物皆插件」QQ / 群聊机器人框架。

- 主程序只负责：生命周期、事件总线、日志、存储、插件监督。
- 协议、业务功能全部是插件：Satori、OneBot v11、Milky、QQ 官方机器人、词条回复、抽奖、小说……
- 插件是独立进程：重载插件只重启插件 worker，主程序不重启。
- 前端是 Vue 3 + Inertia，插件管理、配置、日志都在网页里。

> 设计目标：**开箱即用、傻瓜式写插件、傻瓜式配置**。

## 5 分钟跑起来

### 1. 准备环境

- Linux（Ubuntu 22.04+ / Debian 12+，ARM 或 x86 都可以）
- Rust 1.85+：`curl --proto "=https" --tlsv1.2 -sSf https://sh.rustup.rs | sh`
- 至少 512 MB 内存、1 GB 磁盘；生产建议 1 GB 内存

### 2. 编译并初始化

```bash
git clone https://github.com/OIAPI/hyper-bot.git
cd hyper-bot
cargo build --release  # .env 会在首次启动时自动生成
./target/release/hyper-bot key:generate
./target/release/hyper-bot migrate
```

### 3. 打开 WebUI

```bash
./target/release/hyper-bot
```

浏览器打开 `http://127.0.0.1:8000`，进入「插件」页。

### 4. 选一个协议并启用

所有协议默认关闭，按你用的平台选一个：

| 协议 | 适合 | 需要准备 |
|---|---|---|
| Satori | 已经有 Satori 协议端 | endpoint + token |
| OneBot v11 | NapCat / LLOneBot / go-cqhttp | WS 地址 + HTTP 地址 |
| Milky | Milky 协议端 | WS 地址 + HTTP 地址 |
| QQ 官方机器人 | QQ 开放平台官方 Bot | app_id + secret |

在「插件」页点「配置」填地址，再点「启用」；或者改 `data/plugins/<id>/config.json`。

详细步骤见 [docs/QUICKSTART.md](docs/QUICKSTART.md) 和 [docs/PROTOCOLS.md](docs/PROTOCOLS.md)。

### 5. 发一条消息测试

机器人收到 `hello 小明` 会回复「你好，小明」（示例 hello 插件）。

## 目录结构

```text
hyper-bot/
├── src/                  # 主程序（Rust）
├── crates/               # 原生插件（Rust cdylib）
│   ├── hyper-plugin-sdk/ # 插件 SDK
│   ├── hyper-plugin-worker/
│   ├── reply-plugin/     # 词条回复
│   ├── msg-plugin/       # 报表/表情包/镜像
│   ├── bottle-plugin/    # 漂流瓶
│   ├── draw-plugin/      # 抽奖/抽签
│   ├── fq-plugin/        # 番茄小说
│   └── idea-plugin/      # 报时/系统状态/Linux 搜索
├── resources/js/         # Vue 3 WebUI
└── data/                 # 运行数据（永不提交、升级不覆盖）
    ├── plugins/<id>/     # 已安装插件 + config.json + data/
    ├── logs/hyper.jsonl
    └── database.sqlite
```

## 常用命令

```bash
cargo run -- doctor                 # 环境自检
cargo run -- plugin:list            # 插件列表
cargo run -- plugin:enable satori   # 启用协议/插件
cargo run -- plugin:disable onebot  # 停用
cargo run -- plugin:reload reply    # 只重启该插件
cargo run -- plugin:new my-plugin   # 生成原生插件模板
cargo run -- auth:set               # 交互式设置 WebUI 登录密钥
cargo run -- logs:tail --lines 200  # 查看日志
cargo run -- event:emit "hello 小明" # 本地模拟一条消息
cargo run -- bot:run                # 前台运行机器人
```

## 文档

- [零基础安装与使用](docs/QUICKSTART.md)
- [写自己的插件](docs/PLUGINS.md)
- [协议配置（Satori/OneBot/Milky/QQ）](docs/PROTOCOLS.md)
- [QQ 官方机器人配置](docs/QQ-BOT.md)
- [用户消息参数解析](docs/ARGS.md)
- [资源边界与稳定性](docs/RESOURCES.md)
- [架构说明](docs/ARCHITECTURE-V4.md)

## 单二进制与资源边界

- 协议和插件 worker 都编译进主程序，发布目录只有 hyper-bot；
- 内置插件不能卸载，只能启用/停用；
- 默认 32 个插件、单插件 256 MB、合计 1024 MB、日志 10 MB x 5 轮转。

详见 [docs/RESOURCES.md](docs/RESOURCES.md)。

## 特性

- 原生 Rust 插件：`cdylib`，热重载只重启 worker；
- 插件间互不拖累：worker 崩溃不影响主程序，并自动退避重启；
- 统一事件模型：所有协议都转换成 Satori 事件，插件只写一次；
- 插件配置自动生成 WebUI 表单（JSON Schema 子集）；
- 直接内容触发（on_text / on_text_contains）、命令权限、冷却、正则/占位符；
- SQLite 默认，MySQL / PostgreSQL 可选；
- 发布版二进制经 LTO + strip 优化，体积远小于 debug。

## 旧版本

旧 PHP 版本（3.3.x）保留在 git 历史与 `dev` 分支；本仓库 `v4` 是全新重写。