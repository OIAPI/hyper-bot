use laravel::http::middleware::PreventRequestForgery;
use laravel::prelude::*;

use crate::http::handlers::{logs, plugins, settings, welcome};

pub fn routes(route: &mut Router) {
    route.get("/", welcome::show);
    route.get("/plugins", plugins::show);
    route.get("/logs", logs::show);
    route.get("/settings", settings::show);

    route
        .fallback(async || laravel::abort(404))
        .without_middleware::<PreventRequestForgery>();
}
