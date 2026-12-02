use laravel::container::Inject;
use laravel::inertia::{self, Page, props};

use crate::services::hyper::log::HyperLog;

pub async fn show(log: Inject<HyperLog>) -> Page {
    let path = log.path().clone();
    let content = std::fs::read_to_string(&path).unwrap_or_default();
    let mut lines: Vec<String> = content.lines().rev().take(200).map(str::to_string).collect();
    lines.reverse();

    inertia::render("Logs", props! { lines })
}
