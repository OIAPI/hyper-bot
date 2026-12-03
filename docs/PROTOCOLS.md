# 协议配置

Hyper Bot 把协议也做成了插件，默认全部关闭，选一个启用即可。

| 插件 | 适用 | 配置文件 |
|---|---|---|
| satori | 已有 Satori 协议端 | data/plugins/satori/config.json |
| onebot | NapCat / LLOneBot / go-cqhttp | data/plugins/onebot/config.json |
| milky | Milky 协议端 | data/plugins/milky/config.json |
| qqbot | QQ 官方机器人 | data/plugins/qqbot/config.json |

启用方式三选一：

1. WebUI →「插件」→「启用」；
2. cargo run -- plugin:enable satori；
3. 编辑 data/plugins/<id>/plugin.toml，把 enabled 改成 true。

同一时间建议只启用一个协议插件；回复会优先发回事件来源的协议端。

协议配置可以直接在 WebUI 插件页编辑：

- 有 schema 的显示表单；
- 没有 schema 的用“原始 JSON 配置”编辑；
- 保存后自动重载该协议插件。

## Satori

~~~json
{
  "endpoint": "https://your-satori-host",
  "token": "your-token",
  "platform": "qq"
}
~~~

## OneBot v11

先在 NapCat / LLOneBot 里开启正向 WebSocket 和 HTTP API，然后：

~~~json
{
  "ws_url": "ws://127.0.0.1:3001",
  "http_url": "http://127.0.0.1:3000",
  "token": ""
}
~~~

## Milky

在 Milky 协议端开启 HTTP 服务和 /event 事件推送，然后：

~~~json
{
  "ws_url": "ws://127.0.0.1:3010",
  "http_url": "http://127.0.0.1:3010",
  "token": ""
}
~~~

## QQ 官方机器人

见 [QQ-BOT.md](QQ-BOT.md)。

## 端口与安全

- 协议端建议只监听 127.0.0.1，或通过内网访问；
- 公网暴露时务必设置 token，并限制防火墙；
- QQ 官方 webhook 需要公网 HTTPS，见 QQ-BOT.md。