//! 可选的 WebUI / API 认证。
//!
//! .env 配置任意一项即启用：
//!   HYPER_ADMIN_USER + HYPER_ADMIN_PASSWORD（HTTP Basic）
//!   HYPER_ADMIN_TOKEN（Authorization: Bearer <token>）
//! 全部为空则不认证（适合本机自用）。

use base64::Engine;
use laravel::http::{Next, Request, Response, StatusCode, middleware};
use laravel::prelude::*;

fn unauthorized() -> Response {
    "Unauthorized"
        .with_status(StatusCode::UNAUTHORIZED)
        .with_header("www-authenticate", "Basic realm=\"Hyper Bot\"")
}

#[middleware]
pub async fn admin_auth(request: Request, next: Next) -> Response {
    let user = std::env::var("HYPER_ADMIN_USER").unwrap_or_default();
    let password = std::env::var("HYPER_ADMIN_PASSWORD").unwrap_or_default();
    let token = std::env::var("HYPER_ADMIN_TOKEN").unwrap_or_default();

    if user.is_empty() && password.is_empty() && token.is_empty() {
        return next.run(request).await;
    }

    let header = request.header("authorization").unwrap_or("");

    let bearer_ok = !token.is_empty()
        && header
            .strip_prefix("Bearer ")
            .map(|value| value == token)
            .unwrap_or(false);

    let basic_ok = !(user.is_empty() && password.is_empty())
        && header
            .strip_prefix("Basic ")
            .and_then(|encoded| base64::engine::general_purpose::STANDARD.decode(encoded).ok())
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .and_then(|text| {
                text.split_once(':').map(|(given_user, given_password)| {
                    given_password == password && (user.is_empty() || given_user == user)
                })
            })
            .unwrap_or(false);

    if !bearer_ok && !basic_ok {
        return unauthorized();
    }

    next.run(request).await
}
