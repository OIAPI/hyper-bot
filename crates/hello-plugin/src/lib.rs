use hyper_plugin_sdk::{Context, export_plugin};

fn apply(ctx: &mut Context) {
    ctx.on_message(|session| {
        if session.stripped_content() == "ping" {
            Some(r#"{"type":"reply","content":"pong"}"#.to_string())
        } else {
            None
        }
    });

    ctx.command("hello", "打个招呼", |session| {
        Some(format!(
            r#"{{"type":"reply","content":"你好，{}"}}"#,
            session.user_name()
        ))
    });
}

export_plugin!(apply);
