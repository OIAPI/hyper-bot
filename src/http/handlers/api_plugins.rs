use laravel::container::Inject;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::services::hyper::plugin::PluginHost;

pub async fn index(plugins: Inject<PluginHost>) -> Json<Value> {
    Json(json!({ "items": plugins.statuses().await }))
}

pub async fn enable(Params(id): Params<String>, plugins: Inject<PluginHost>) -> laravel::Result<Json<Value>> {
    plugins.set_enabled(&id, true).await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn disable(Params(id): Params<String>, plugins: Inject<PluginHost>) -> laravel::Result<Json<Value>> {
    plugins.set_enabled(&id, false).await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn reload(Params(id): Params<String>, plugins: Inject<PluginHost>) -> laravel::Result<Json<Value>> {
    plugins.reload(Some(&id)).await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn help(Params(id): Params<String>, plugins: Inject<PluginHost>) -> Json<Value> {
    Json(json!({ "help": plugins.help(&id) }))
}

pub async fn config(Params(id): Params<String>, plugins: Inject<PluginHost>) -> Json<Value> {
    Json(json!({
        "schema": plugins.config_schema(&id).await,
        "config": plugins.load_config(&id),
    }))
}

pub async fn save_config(
    Params(id): Params<String>,
    plugins: Inject<PluginHost>,
    request: Request,
) -> laravel::Result<Json<Value>> {
    let value: Value = request.json()?;
    plugins.save_config(&id, &value)?;
    let _ = plugins.reload(Some(&id)).await;

    Ok(Json(json!({ "ok": true })))
}
