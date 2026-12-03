# 成熟度与可维护性评估

结论：适合个人/小团队自用的 v4 版本，不是企业级成品。

## 做得好的

- 结构清晰：src（主程序）、crates（插件）、docs、resources 分离；
- 单二进制 + 插件进程，故障隔离；
- 统一事件模型，协议插件只做转换；
- 测试：SDK/命令解析/QQ 签名等单元测试，CI 跑 fmt/test/前端构建/release；
- 资源边界：日志/插件数/内存都有硬上限；
- 文档：零基础安装、插件编写、协议、QQ 官方、资源边界。

## 可维护性风险

- 插件 ABI 仍是 v2，未承诺跨版本兼容；
- 部分协议行为（QQ 富媒体、OneBot 专属接口）未完全覆盖；
- 缺少长期（72h+）浸泡测试与内存剖析；
- WebUI 认证只有 Basic/Bearer，没有会话登录页；
- 外部插件 data/ 与 SQLite 增长不受核心日志轮转约束；
- 部分错误路径使用字符串错误，缺少结构化错误码；
- 协议客户端没有自动化端到端测试进 CI（只有本地 mock 验证）。

## 代码检查

- cargo fmt --check：通过；
- cargo test --workspace：通过；
- cargo clippy --workspace --all-targets：0 error（修复了 ABI 宏的 raw pointer 警告），剩余若干风格 warning；
- release workspace 构建：通过。

## 建议

1. 给插件 ABI 做版本协商与兼容矩阵；
2. 把 mock 协议测试做成 CI 集成测试；
3. 增加 72h soak 与内存快照对比；
4. 外部插件 data/ 配额；
5. 稳定后再打 v4.0.0 tag 并写迁移指南。
