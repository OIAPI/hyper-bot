# QQ 官方机器人配置

QQ 官方机器人与 OneBot 不同：它使用 OpenID，需要先在 QQ 开放平台创建机器人。

## 准备

1. 打开 QQ 开放平台（q.qq.com），创建机器人；
2. 拿到 AppID 和 AppSecret；
3. 在管理端配置事件订阅（群@消息 / 单聊消息）；
4. 机器人需要被添加到群，或用户主动私聊。

配置写在 data/plugins/qqbot/config.json：

~~~json
{
  "app_id": "你的AppID",
  "secret": "你的AppSecret",
  "mode": "ws",
  "webhook_port": 8080,
  "intents": 33554432,
  "api_base": "https://api.bot.qq.com"
}
~~~

然后 cargo run -- plugin:enable qqbot。

## WS 模式（推荐）

mode 保持 ws。插件会自动：

- 获取 access_token 并缓存刷新；
- 调用 /gateway 获取 WSS 地址；
- 发送 Identify、心跳、断线重连；
- 把群/单聊消息转成统一事件。

## Webhook 模式

mode 改成 webhook，并把平台回调地址设为：

~~~text
https://你的域名/webhook/qqbot
~~~

要求：

- 公网 HTTPS；
- 端口 80 / 443 / 8080 / 8443；
- 插件会自动处理平台的 op13 验证；
- 会自动校验 X-Signature-Ed25519 / X-Signature-Timestamp。

webhook_port 默认 8080，可改。

## 当前限制

- QQ 官方富媒体要先上传文件，当前图片以 [图片] 文本处理；
- Markdown / 键盘按钮暂未暴露给插件；
- 主动消息有频控，被动回复需在 5 分钟（群）/ 60 分钟（单聊）内。

## 测试

在群里 @机器人 发送：

~~~text
help
~~~

看到帮助菜单即接入成功。