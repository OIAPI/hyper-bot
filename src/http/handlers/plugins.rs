use laravel::container::Inject;
use laravel::inertia::{self, Page, props};

use crate::services::hyper::plugin::PluginHost;

pub async fn show(plugins: Inject<PluginHost>) -> Page {
    let plugins = plugins.statuses().await;

    inertia::render("Plugins", props! { plugins })
}
