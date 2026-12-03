# 零基础安装与使用

这篇文档假设你完全没接触过 Linux 和机器人，照着复制命令即可。

## 你需要什么

- 一台 Linux 服务器（Ubuntu 22.04+ / Debian 12+，1 核 512 MB 就能跑）
- 一个 SSH 终端
- 想接入的平台：Satori / OneBot / Milky / QQ 官方机器人，四选一

## 第 1 步：安装 Rust

~~~bash
curl --proto "=https" --tlsv1.2 -sSf https://sh.rustup.rs | sh
source "$HOME/.cargo/env"
rustc --version
~~~

看到 1.85.0 以上即可。

## 第 2 步：下载并编译

~~~bash
git clone https://github.com/OIAPI/hyper-bot.git
cd hyper-bot
cargo build --release  # .env 会自动生成，不用手写
~~~

首次编译要几分钟；之后升级只需替换二进制。

## 配置热加载

WebUI 保存设置后，后台每 2 秒检测 .env 变化：

- 自动热加载：认证、主人 ID、日志轮转、插件数量/内存限制、Satori 地址；
- 需要重启：数据目录、插件目录、数据库连接、日志文件路径。

也可以直接改 .env，效果一样。

## 第 3 步：初始化

~~~bash
./target/release/hyper-bot key:generate
./target/release/hyper-bot migrate
./target/release/hyper-bot doctor
~~~

doctor 里所有项都是 OK 就可以继续。

## 第 4 步：启动网页

~~~bash
./target/release/hyper-bot
~~~

浏览器打开：http://你的服务器IP:8000

打不开就检查防火墙和云厂商安全组是否放行 8000。

## 第 5 步：启用一个协议

网页 →「插件」→ 找到协议插件 →「配置」填地址 →「启用」。

或者命令行：

~~~bash
cargo run -- plugin:enable satori
~~~

把 satori 换成 onebot / milky / qqbot 即可。详细配置见 PROTOCOLS.md。

## 第 6 步：测试

在群里发 help，机器人会列出所有插件和触发词。
发 hello 小明 会得到「你好，小明」。

## 常用命令

| 想做什么 | 命令 |
|---|---|
| 看插件 | cargo run -- plugin:list |
| 启用/停用 | plugin:enable <id> / plugin:disable <id> |
| 重载插件 | plugin:reload <id> |
| 看日志 | cargo run -- logs:tail --lines 200 |
| 模拟消息 | cargo run -- event:emit "hello 小明" |
| 前台运行 | cargo run -- bot:run |

## 出问题怎么办

1. 跑 doctor 看环境；
2. 跑 logs:tail 看报错；
3. 检查协议插件配置的地址、token；
4. 检查协议端（NapCat/Milky/Satori）是否在线并登录。

## 给 WebUI 加密码

第一次交互式启动如果没有密钥，程序会提示你设置；也可以随时运行：

~~~bash
cargo run -- auth:set
~~~

然后按提示输入密钥（回车跳过）。

也可以直接在 .env 或 WebUI 设置页填写：

~~~bash
HYPER_ADMIN_USER=admin
HYPER_ADMIN_PASSWORD=换成你的密码
~~~

重启后打开网页会弹出登录框；也可以只填 HYPER_ADMIN_TOKEN，用 Bearer Token 访问 API。留空则不校验，适合只在本机自用。

## 备份与升级

- 所有数据在 data/，备份这一个目录即可；
- 升级：停止程序 → 替换二进制 → 启动，data/ 不会被覆盖；
- 插件配置在 data/plugins/<id>/config.json。

## 开机自启（systemd）

~~~ini
[Unit]
Description=Hyper Bot
After=network.target

[Service]
WorkingDirectory=/opt/hyper-bot
ExecStart=/opt/hyper-bot/target/release/hyper-bot
Restart=always
RestartSec=5

[Install]
WantedBy=multi-user.target
~~~

保存为 /etc/systemd/system/hyper-bot.service，然后：

~~~bash
systemctl daemon-reload
systemctl enable --now hyper-bot
~~~