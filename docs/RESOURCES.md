# 资源边界与稳定性

## 单二进制

Satori / OneBot / Milky / QQ 官方机器人以及插件 worker 都已经编译进主程序：

~~~text
target/release/hyper-bot        # 只需要这一个可执行文件
~~~

- 协议：主程序用隐藏子命令 hyper-bot __protocol satori|onebot|milky|qqbot 启动；
- 外部 .so 插件：主程序用 hyper-bot __worker <so> 加载；
- 发布目录不再有 satori-plugin / onebot-plugin 等独立可执行文件。

## 内置业务插件

reply / msg / bottle / draw / fq / idea / help / hello 仍以 .so 形式存在，原因：

- 它们使用同一套插件 ABI，第三方插件可以复用；
- .so 在独立 worker 进程里加载，崩溃不会拖垮主程序；
- 内置插件 builtin=true：不能卸载，只能启用/停用。

发布包把 .so 放在可执行文件旁边的 builtin-plugins/，首次启动自动安装到 data/plugins/。
release 实测：hello/help 约 325 KB，带 HTTP 的插件约 1.5 MB，8 个内置插件合计约 9.4 MB。

## 其他外置插件方式

1. .so 原生插件：最快，需要 Rust ABI；
2. 子进程 JSON-RPC 插件（entry = ["bash","run.sh"]）：任何语言都能写，热重载只重启进程；
3. 未来可加 WASM 插件：沙箱更好，但会带来运行时体积。

热重载方式：停掉该插件 worker，再启动新 worker；主程序不重启。

## 内存边界

每个插件是独立进程，空闲 RSS 约 9-10 MB（实测 hello 插件），主程序约 40 MB。

| 变量 | 默认 | 作用 |
|---|---|---|
| HYPER_MAX_PLUGINS | 32 | 同时运行插件数量上限 |
| HYPER_PLUGIN_MEMORY_MB | 256 | 单插件 RSS 上限，超限停止 |
| HYPER_PLUGIN_TOTAL_MEMORY_MB | 1024 | 所有插件 RSS 合计上限 |
| HYPER_PLUGIN_DATA_MB | 100 | 单插件 data/ 磁盘上限 |

主程序每 30 秒读取 /proc/<pid>/status 的 VmRSS：

- 单插件超限：停掉该插件；
- 合计超限：按 RSS 从大到小停插件，直到低于上限。

注意：监控的是实际 RSS，不是虚拟地址空间（mimalloc 会预留很大的虚拟空间）。

实测（debug）：

- 10 个 hello 插件 + OneBot 协议：合计约 152 MB，60 秒无增长；
- 把合计上限设为 64 MB 后，自动停掉 4 个插件，剩余插件合计 57 MB。

release 实测（单二进制）：主程序约 17 MB，每个 worker 约 7.7 MB，10 个插件合计约 94.5 MB。

### 能把内存压缩到原来的 1% 吗

不能。当前 10 插件约 94.5 MB，1% 不到 1 MB，任何 Rust 服务 + 数据库连接 + 插件代码都做不到。

现实可做的方向：

- 共享 worker（一个进程加载多个内置 .so）可把 10 进程压到 1 个，预计 30-40 MB；
- 空闲插件自动卸载/按需启动，可降低待机内存，但会丢失事件；
- release + strip 已做，worker 从 10 MB 降到 7.7 MB。

## 多协议路由

- 每条会话事件会带上来源协议插件 id（protocol 字段）；
- 回复优先发回来源协议端；
- 只有来源不在运行时才回退到第一个运行中的协议插件。

## 崩溃与重启

- 插件进程崩溃后 5 秒内被发现；
- 自动重启退避：2/4/8/16/30 秒，连续 6 次后停止；
- 稳定运行 60 秒后重置重启计数；
- 显式停止（plugin:stop / 停用）不会被自动拉起；
- WebUI「重启服务」/ POST /api/restart 使用 detached shell 等待 2 秒再 exec，
  避免端口仍被占用；可用 HYPER_RESTART_CMD 交给 systemd。

## 日志与磁盘

日志默认按大小轮转：

| 变量 | 默认 | 作用 |
|---|---|---|
| HYPER_LOG_LEVEL | debug | debug/info/warn/error |
| HYPER_LOG_MAX_BYTES | 10 MB | 单个文件上限 |
| HYPER_LOG_MAX_FILES | 5 | 保留文件数 |

这些值都可以在 WebUI 设置页或 .env 中修改；保存后后台会自动热加载（日志轮转、认证、内存限制等），目录/数据库需重启。

最坏占用：10 MB × (5 + 1) = 60 MB 左右；单条消息超过 16 KB 会截断。

实测：把上限设为 64 KB / 3 个文件，灌 5000 条事件后：

~~~text
hyper.jsonl    49 KB
hyper.jsonl.1  64 KB
hyper.jsonl.2  64 KB
hyper.jsonl.3  64 KB
合计约 241 KB，不再增长
~~~

插件自己的 data/ 目录由插件负责；内置插件只存小 JSON。

## 已做的测试

| 场景 | 结果 |
|---|---|
| 5000 条事件洪泛 | 正常处理，日志按上限轮转 |
| 10 插件 + 协议 | 152 MB，60 秒无增长 |
| 64 MB 总内存上限 | 自动停 4 个，剩余 57 MB |
| 内置插件卸载 | 拒绝，只能停用 |
| .so 热重载 | 只重启 worker |
| 插件崩溃 | 自动退避重启，6 次后停止 |
| 90 秒持续洪泛（10 插件） | RSS 110.7 -> 111.8 MB，稳定 |
| CI | Rust/Frontend/Release 全部通过 |

## 仍有风险

- 长时间（数天）运行的内存泄漏没有做 72 小时浸泡测试；
- 外部插件自己的 data/ 和 SQLite 不受日志轮转约束；
- 插件进程崩溃不会影响主程序，但会丢失该插件当前状态。

## 更新

- update:apply 下载/解压发布包，备份当前二进制后原子替换；
- 同步 builtin-plugins/；
- data/、.env 不会被覆盖；
- --restart 会在替换后 detached 重启；
- --from <dir> 可用本地目录测试更新。

## 长时间浸泡

仓库自带 mock OneBot + 采集脚本：

~~~bash
# 默认 72 小时、10 个插件
bash scripts/soak.sh

# 快速冒烟：60 秒、3 个插件
SOAK_SECONDS=60 bash scripts/soak.sh 1 3
~~~

输出：

- RSS / 进程数 / 日志字节数 CSV；
- bot、mock 日志路径；
- 结束后自动清理。

脚本会把二进制和 .so 复制到 /tmp，兼容 /sdcard noexec。
