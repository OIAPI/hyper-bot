use hyper_plugin_sdk::{Hyper, export_plugin};

fn apply(hyper: &mut Hyper) {
    let storage = hyper.storage();

    hyper.on_message(move |session| {
        if session.stripped_content() == "ping" {
            return Some(r#"{"type":"reply","content":"pong"}"#.to_string());
        }

        if session.stripped_content() == "count" {
            let count = storage
                .get("count")
                .and_then(|value| value.parse::<u64>().ok())
                .unwrap_or(0)
                + 1;
            storage.set("count", &count.to_string());
            return Some(format!(
                r#"{{"type":"reply","content":"count={count}"}}"#
            ));
        }

        None
    });

    hyper.command("hello", "打个招呼", |session| {
        Some(format!(
            r#"{{"type":"reply","content":"你好，{}"}}"#,
            session.user_name()
        ))
    });
}

export_plugin!(apply);
