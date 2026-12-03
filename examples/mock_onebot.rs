//! 本地 mock OneBot：用于 soak/压力测试。
//! 环境变量：
//!   MOCK_HTTP_PORT=3400
//!   MOCK_WS_PORT=3401
//!   MOCK_RATE_MS=50
//!   MOCK_CONTENT=x

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use axum::{Json, Router, routing::post};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::accept_async;
use tokio_tungstenite::tungstenite::Message;

#[tokio::main]
async fn main() {
    let http_port: u16 = std::env::var("MOCK_HTTP_PORT")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(3400);
    let ws_port: u16 = std::env::var("MOCK_WS_PORT")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(3401);
    let rate_ms: u64 = std::env::var("MOCK_RATE_MS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(50);
    let content = std::env::var("MOCK_CONTENT").unwrap_or_else(|_| "x".to_string());

    let sent = Arc::new(AtomicU64::new(0));

    let app = Router::new()
        .route("/send_group_msg", post(ok))
        .route("/send_private_msg", post(ok))
        .route("/delete_msg", post(ok));
    let http_listener = TcpListener::bind(("127.0.0.1", http_port))
        .await
        .expect("bind mock http");
    println!("mock onebot http on {http_port}");
    tokio::spawn(async move {
        let _ = axum::serve(http_listener, app).await;
    });

    let listener = TcpListener::bind(("127.0.0.1", ws_port)).await.expect("bind mock ws");
    println!("mock onebot ws on {ws_port}");

    loop {
        let (stream, _) = listener.accept().await.expect("accept");
        let sent = sent.clone();
        let content = content.clone();

        tokio::spawn(async move {
            let Ok(ws) = accept_async(stream).await else {
                return;
            };
            let (mut write, _read) = ws.split();
            let mut index = 0u64;

            loop {
                let event = json!({
                    "post_type": "message",
                    "message_type": "group",
                    "self_id": 10000,
                    "group_id": 123456,
                    "user_id": 123,
                    "message_id": index,
                    "raw_message": content,
                    "message": [{"type": "text", "data": {"text": content}}],
                    "sender": {"nickname": "小明", "card": "小明"},
                });

                let Ok(text) = serde_json::to_string(&event) else {
                    break;
                };
                if write.send(Message::Text(text.into())).await.is_err() {
                    break;
                }

                index += 1;
                let total = sent.fetch_add(1, Ordering::Relaxed) + 1;
                if total % 1000 == 0 {
                    println!("sent {total}");
                }
                tokio::time::sleep(Duration::from_millis(rate_ms)).await;
            }
        });
    }
}

async fn ok() -> Json<Value> {
    Json(json!({"retcode": 0, "status": "ok", "data": {}}))
}
