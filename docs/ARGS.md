# 用户消息参数解析（替代 Yargs）

插件拿到的命令参数是纯文本，例如：

~~~text
bottle -s -c "你好 世界" -n 小明
~~~

SDK 提供 hyper_plugin_sdk::args::Parser，把它解析成选项/位置参数。

## 定义

~~~rust
use hyper_plugin_sdk::args::Parser;

let parser = Parser::new("bottle")
    .flag("random", Some('r'), "随机捞一个")
    .string("content", Some('c'), "内容")
    .int("get", Some('g'), "瓶子 ID")
    .string("name", Some('n'), "昵称")
    .positional("format");
~~~

## 解析

~~~rust
let matches = match parser.parse(session.stripped_content()) {
    Ok(matches) => matches,
    Err(error) => {
        return Some(action(format!("{error}\n\n{}", parser.help())));
    }
};

if matches.flag("random") { /* ... */ }
let content = matches.value("content").unwrap_or("");
let id = matches.int("get");
let first = matches.positional(0);
~~~

## 支持的写法

| 写法 | 说明 |
|---|---|
| -r | 短选项 |
| -c 内容 | 短选项带值 |
| -c"内容" | 短选项紧贴值 |
| -c=内容 | 等号 |
| -rs | 组合短选项 |
| --content=内容 | 长选项等号 |
| --content 内容 | 长选项空格 |
| "你好 世界" | 引号包住空格 |
| -- | 后面的全部当位置参数 |
| -5 | 负数字符串按位置参数处理 |

## 校验

~~~rust
let parser = Parser::new("test")
    .string("mode", Some('m'), "模式")
    .required("mode")
    .choices("mode", &["a", "b"])
    .int("count", None, "数量")
    .default("count", "1");
~~~

- required：缺失报错；
- default：自动补默认值；
- choices：限定可选值；
- int/float：类型校验。

## 帮助

parser.help() 生成：

~~~text
用法：bottle [选项] [format]

选项：
  -r, --random    随机捞一个
  -c, --content <值>    内容
~~~

建议在解析失败时把 error + help 一起回复给用户。

## 示例插件

crates/bottle-plugin 已从手写 Yargs 风格迁移到 Parser，可直接参考。
