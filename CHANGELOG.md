# Changelog

## v4.0.0

- Rust + laravel-rust 重写，单二进制。
- 万物皆插件：原生 .so + 子进程插件，热重载只重启 worker。
- 内置协议：Satori / OneBot v11 / Milky / QQ 官方机器人（WS + Webhook），默认关闭。
- 内置业务插件：reply / msg / bottle / draw / fq / idea / help。
- Vue 3 WebUI：插件启停/重载/配置/帮助、日志、系统设置、.env 直接编辑。
- 可选 WebUI/API 认证：Basic 或 Bearer；首次交互式启动提示设置密钥。
- 资源边界：日志轮转 10MB x 5、插件数量/单插件/总内存上限、RSS 监控。
- 发布体积：主程序 12MB，内置 .so 合计约 9.4MB。
