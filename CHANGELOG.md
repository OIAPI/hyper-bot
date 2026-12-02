# 更新日志

当前发布版本：**3.3.18**。

## 3.3.18

- 修复长期运行约 3 天后硬盘高读写、内存增长与循环空转导致服务器卡死的稳定性隐患：
  - **Swoole 日志与进程回收**（`controller/Server/HttpServer.php`、`bin/hyper.sh`）：
    - 将 Swoole 自身 `log_file` 从 `logger.log` 独立为 `swoole.log`，避免 `Utils\Logger` 按 8MB 轮转/清理时 Swoole 持续写入已删除 inode 造成隐形占盘；
    - 默认限制 `worker_num`（`min(2, cpu_num)`，可通过 `http.worker_num` 覆盖）与 `max_request = 10000`（可通过 `http.max_request` 覆盖），避免低内存机器多进程膨胀或长期运行内存碎片累积进 swap；
    - 调整 `onWorkerStart` 中 `Timer::clearAll()` 与定时任务 `Timer::tick(30000)` 的调用顺序，修复周期任务被立即清除的问题；
    - `Event::add(STDIN)` 在 `feof($fd)` 时主动摘除监听，`bin/hyper.sh` 启动前若 `hyper-<port>.log` 超过 16MB 自动轮转保留 1 份，保留控制台输出的同时避免无限增长。
  - **调试日志与消息日志保留策略**（`Include.php`、`utils/Logger.php`、`utils/MessageLog.php`）：
    - 移除 `Include.php` 硬编码的 `define('debug', true)`，`Utils\Logger::debug()` 改为在未定义常量时动态读取 `Core\Config::bool('app.debug', false)`；
    - `MessageLog` 新增按天过期清理（默认 `MAX_DAYS = 30`，按小时节流），避免 `runtime/message` 只增不减。
  - **数据库 / Redis 降级与高频写放大优化**（`core/Store/PdoStore.php`、`CachedStore.php`、`ResilientStore.php`、`core/Bot/EventLog.php`、`core/Bot/Dispatcher.php`）：
    - 为 `hyper_z` 补充 `(k, member(128))`（MySQL）与 `(k, md5(member))`（PgSQL）索引，`ztrim()` 改为按主键 `id` 分批（500/批）删除，`PdoStore::isConnectionLost()` 增加 PgSQL `57P01/57P02/57P03` 识别；
    - `EventLog::record()` 对 `ztrim()` 每 50 次写入节流裁剪一次，降低数据库事务与扫描压力；
    - `ResilientStore` 与 `CachedStore` 改为 30s 冷却后自动探测恢复主存储/Redis 缓存，避免短暂抖动后永久降级为 `FileStore` 触发扫盘风暴；
    - `Dispatcher::dispatch()` 内按插件类缓存单次分发的 `groupPluginConfig` 判定结果。
  - **协议常驻连接防护**（`protocol/QqBot/EventClient.php`、`protocol/OneBot/WsHub.php`、`protocol/Milky/EventClient.php`）：
    - 清理并限制 `QqBot\EventClient::$passive`（移除冗余 `raw` 报文）与 `WsHub::notice()` 静态表上限，`WsHub::callApi()` 用 `try/finally` 释放 `$pending`；
    - 为 WS/SSE 循环增加空帧、`WEBSOCKET_OPCODE_CLOSE` 及半关闭休眠保护，防止 0 延迟死循环。
- CI 与回归测试：
  - 新增 `tests/stability_guard_test.php`，修复 4 个测试脚本里的本机硬编码路径；
  - `.github/workflows/dev.yml` 新增 `php-tests`（PHP 8.5）自动化测试任务。

## 3.3.17

- 修复日志子系统在大文件下的内存放大（表现为长期运行内存涨、CPU 高，
  swap 只有 1G 的机器频繁抖动）：
  - JSONL 日志原先**没有任何轮转/清理**，app.debug = true 时每个 HTTP 请求、
    每条事件都写一行，长期运行可达数 GB；
  - `FileHandler::read()` 用 `file()` 整文件读入，实测 86MB 日志峰值 208MB、
    200MB 日志峰值 486MB；
  - 面板「消息记录」页把当天全部日志整文件读入 + 全量 json_decode + 全量排序
    后只取 50 条，实测 32MB 日志峰值 265MB、耗时 0.70s。
- 修复内容：
  - `core/Log/FileHandler`：单文件 32MB 轮转、保留 3 个备份、默认保留 30 天，
    过期日志与空月份目录自动清理（按小时节流，不在读路径扫盘）；
  - `read()` 改为从文件尾部按 64KB 块倒着读，凑够 limit 即停，
    内存峰值与文件大小无关；当前文件不够时按时间倒序补轮转备份；
  - `days()` 只认主文件名 `YYYY-MM-DD.jsonl`，不再把轮转备份当成新的一天；
  - `LogsController::messages()` 改为逐行流式解析 + 环形裁剪，
    不再整文件载入与全量排序。
- 实测优化：`read()` 200MB 日志 486MB → 2MB；
  `messages()` 32MB 日志 265MB/0.70s → 2MB/0.12s。
- 新增 log_rotate_test（11 项）、log_memory_test（3 项）。

## 3.3.16

- 修复 PdoStore 长时间运行后数据库连接永久失效、必须重启进程才恢复：
  - 现象：跑一段时间后所有事件报
    `SQLSTATE[HY000]: General error: 2006 MySQL server has gone away`，
    重启后恢复；
  - 根因：PdoStore 只处理了「Swoole worker fork 导致 PID 变化」这一种失效，
    没有处理「同一进程内连接被服务端断开」。MySQL 的 `wait_timeout`
    （默认 8 小时）到点、服务端重启、网络闪断都会让长连接在客户端无感知地死掉，
    而 PDO 不会自己重连，于是之后每次查询都报 2006/2013 直到进程重启；
  - 修复：与 RedisStore 对齐，所有方法统一走 `run()`，命中连接类错误
    （SQLSTATE `08` 类、驱动码 2002/2006/2013/2055、或消息匹配 gone away /
    lost connection 等）就丢弃连接、用 factory 重建并**重试一次**；
  - 重连后重新应用 PDO 属性并补建表，不会因为新连接没建表而报错；
  - 非连接类错误（如 SQL 语法错、唯一键冲突）照常抛出，不会被误判重试；
  - 无 factory（外部直接 new PDO）时无法重连，如实抛出断线错误，
    不静默返回空值；
  - incr / zadd 在独立事务内完成，断线重连后整段重试，不会读到半途状态；
  - ztrim 改为单条连接内完成（原先嵌套调用 zcard/zrem，内层重连会让外层
    持有失效连接）。
- pdo_store_test 增加断线自愈回归用例（共 33 项），用 PDO 子类模拟
  「连接已建立后被服务端掐断」的真实故障。

## 3.3.15

- 修复 PdoStore 在部分 PDO/MySQL 配置下的错误：
  - 强制 `PDO::ATTR_DEFAULT_FETCH_MODE = FETCH_ASSOC`，不再出现
    `Undefined array key "k" / "v" / "expires_at"`；
  - MySQL 连接强制开启 `MYSQL_ATTR_USE_BUFFERED_QUERY`；
  - get/zcard 取一行后 closeCursor，zrange/keys/ztrim 显式 fetchAll，
    避免 2014 "Cannot execute queries while other unbuffered queries are active"；
- PdoStore 增加 PID 感知，Swoole worker fork 后自动重连并补建表；
- pdo_store_test 增加直接 new PDO / PID 重连用例（共 20 项）。

## 3.3.14

- 修复 v1 插件访问 `$this->input->message[0]->type` / `->data->id` 时
  `Undefined property: Core\Bot\Event::$message`：
  - Event 增加 `__get` / `__isset`，数组递归转 stdClass，列表保持数组；
  - 缺失字段返回 null，不再触发未定义属性告警；
  - `toArray()` / 类型化访问器保持原样；
  - 实现 JsonSerializable / __debugInfo，json_encode(input) 返回事件字段。
- 新增 event_input_test 8 项。

## 3.3.13

- WebUI 消息记录：
  - 读取 `MessageLog::dir()` 实际目录，不再硬编码 runtime/message；
  - 兼容历史上大写 `Message.log` 文件名；
  - 审计落库提前到插件过滤之前，被插件丢弃的事件也能查到；
  - 空列表返回 `hint`，界面提示「没有消息日志/该日期无消息」。
- Redis 连接：
  - 新增 PID 感知：Swoole worker fork 后会自动重建连接，不再继承 master 的同一个 socket；
  - 命令异常 / set 返回 false 时自动重连并重试一次；
  - Redis 缓存连接也补上重连 factory；
  - 仍是每进程长连接，不是每请求短连接。

## 3.3.12

- 修复 3.3.11 仍无法 reload 插件代码的遗漏：
  - 启动横幅在 Swoole master 里调用 `registry->plugins()`，仍会 class_exists 把所有插件类加载进 master；
  - Swoole 下横幅不再读取插件数量，改为「Worker 启动时加载」；
  - master 保持不加载插件类，reload worker 才能 fork 出最新代码。

## 3.3.11

- 修复插件改代码后 reload/restart 仍加载旧代码：
  - Swoole master 不再提前加载插件类，插件改为 WorkerStart 内加载；
  - WorkerStart / reload 前清理插件文件 OPcache；
  - WebUI「重新加载」在 Swoole 下会延迟给 master 发 SIGUSR1 重启 worker；
  - Sys 插件 reload、控制台 reload/restart 共用 PluginReloader，走同一套清缓存和重启逻辑；
  - PHP/webui 架构每次请求重新加载插件。

## 3.3.10

- WebUI 升级保留本地修改：Git 工作区改动、upstream.json 哈希、preserve 规则；
- 面板显示「保留 N 个本地修改」，被覆盖旧文件仍备份。

## 3.3.9

- 发布流程改为 tag 自动触发：普通 push 只同步源码，不构建、不打包、不发 Release；
- 需要 build 包时推送 v<版本> tag，工作流自动校验 VERSION、构建、打包并创建 Release；
- 手动 Actions → release → Run workflow 保留为兜底。

## 3.3.8

- 新增配置项支持一次添加多个：同一小节下多行键名/类型/值，统一校验后逐项写入；
- 保持 Config.ini 自动备份、plugin.xxx 小节和 Config::string 读取方式不变。

## 3.3.7

- 新增 MySQL / PostgreSQL / SQLite 持久层（PdoStore），键值 + 有序集合自动建表；
- 新增 CachedStore：数据库做持久层，Redis 只做读缓存，缓存异常自动直读数据库；
- Redis 读超时 1.5 秒，避免长时间空闲连接假死拖住 worker；
- 群同步按协议分流：
  - OneBot / Milky 调用 get_group_list；
  - QQ 官方只按消息/事件记录刷新，不调用受限接口；
  - 群列表按协议过滤（官方 32 位 openid / OneBot、Milky 纯数字），不再互相混入；
- 多账号同步必须指定 account，避免写错账号；
- 新增 [store] 配置说明和数据库部署文档。

## 3.3.6

- QQ 官方机器人补流式单聊 stream_messages；
- 补分片上传 prepare / part_finish；本地 >5MB 富媒体自动走官方分片流程；
- 补 get_gateway / get_self_info。

## 3.3.5

- QQ 官方机器人补入群自动审批策略（查询/创建/修改/删除/执行/白名单）；
- 补指令面板详情/修改/删除/关联目标；
- 补群成员批量禁言、频道（Guild）相关接口。

## 3.3.4

- QQ 官方机器人使用 get_group_info 同步群名；
- get_group_info 补 group_openid / group_tags，群简介为空时补备注。

## 3.3.3

- 修复 #[Notice('group_increase')] 这类原始类型名被当正则导致的
  invalid hook regex / Internal error，入群/退群通知恢复触发；
- 带分隔符的 /regex/ 写法保持可用。

## 3.3.2

- 群管理弹窗支持修改群名 / 备注 / 标签；
- 官方机器人没有群列表接口时群名可手动填写，群页增加提示；
- 事件里携带 group_name 时群列表直接展示。

## 3.3.1

- 修复移除群后旧事件又把群拉回来、时间被清空的问题（按账号记移除墓碑）；
- 单账号事件 self_id 对不上时回退到唯一启用账号，避免插件数据掉回全局键；
- 多账号仍严格按 self_id，不猜测。

## 3.3.0

- 机器人账号作用域：群开关、群级插件开关、群名/备注/标签、成员权限、
  按群订阅覆盖、事件流、插件通过 $Redis 写的配置缓存，全部按账号隔离；
- WebUI 顶栏全局账号选择器，请求自动带 X-Account-Id，Kernel 注入 AccountContext；
- 单账号升级兼容：群/权限/订阅/事件回退旧全局键；
- 配置页支持删除单项或整个小节（DELETE /settings），自动备份；
- QQ 官方机器人：只用账号配置，API 固定生产/沙箱，账号页新增沙箱开关；
- 修复官方机器人自建回复不走协议桥、openid self_id、Gateway 读超时。
