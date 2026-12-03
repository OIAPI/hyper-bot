use laravel::prelude::*;
use serde_json::json;

use crate::http::handlers::{api_plugins, settings};

pub fn routes(route: &mut Router) {
    route.get("/version", async || Json(json!({ "laravel": laravel::VERSION })));

    route.get("/plugins", api_plugins::index);
    route.post("/plugins/{id}/enable", api_plugins::enable);
    route.post("/plugins/{id}/disable", api_plugins::disable);
    route.post("/plugins/{id}/reload", api_plugins::reload);
    route.get("/plugins/{id}/config", api_plugins::config);
    route.get("/plugins/{id}/help", api_plugins::help);

    route.get("/settings", settings::index);
    route.put("/settings", settings::update);
    route.get("/settings/raw", settings::raw);
    route.put("/settings/raw", settings::save_raw);
    route.post("/restart", settings::restart);
    route.put("/plugins/{id}/config", api_plugins::save_config);

    route.fallback(async || laravel::abort(404));
}
