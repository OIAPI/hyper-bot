# Hyper Bot v4

Rust + Laravel Rust 重写的「万物皆插件」机器人框架，默认使用 Satori 协议。

- 主程序：Rust（Axum + Tokio），只负责生命周期、事件总线、存储、日志、插件监督。
- 插件：独立子进程，JSON-RPC（stdin/stdout）通信；plugin:reload 只重启插件进程，主程序不重启。
- 协议：Satori v1（WebSocket 事件 + HTTP API）默认；旧协议作为可选插件。
- 前端：Vue 3 + Vite（Phase 3 重写）。
- 存储：默认 SQLite（runtime/database.sqlite），可切 MySQL / PostgreSQL。
- 配置：.env + src/config/。

架构与分阶段计划见 docs/ARCHITECTURE-V4.md。

## 快速开始

~~~bash
cp .env.example .env
cargo build
cargo run -- migrate
cargo run -- doctor
cargo run -- plugin:list
cargo run
~~~

## CLI

~~~bash
cargo run -- plugin:install <git-url|dir|zip>
cargo run -- plugin:list|start|stop|reload|remove <id>
cargo run -- update:check
cargo run -- update:apply
cargo run -- logs:tail --lines 200
cargo run -- bot:run
~~~

旧 PHP 版本（3.3.x）保留在 git 历史与 dev 分支中；本分支是全新重写。
