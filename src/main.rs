use std::process::ExitCode;

// mimalloc handles a server's many small, short-lived allocations across threads faster than the system allocator.
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();

    if args.len() >= 3 {
        match args[1].as_str() {
            "__protocol" => {
                let id = args[2].clone();
                let runtime = tokio::runtime::Runtime::new().expect("tokio runtime");
                runtime.block_on(app::protocols::run(&id));
                return ExitCode::SUCCESS;
            }
            "__worker" => {
                if let Err(error) = hyper_plugin_worker::run_path(&args[2]) {
                    eprintln!("worker failed: {error}");
                }
                return ExitCode::SUCCESS;
            }
            _ => {}
        }
    }

    if let Err(error) = app::services::hyper::env_file::ensure_env_file() {
        eprintln!("生成 .env 失败：{error}");
    }
    maybe_prompt_admin_secret();
    app::configure().run()
}

/// 首次交互式启动且未设置后台密钥时，提示用户设置一个。
fn maybe_prompt_admin_secret() {
    use std::io::{IsTerminal, Write};

    let args: Vec<String> = std::env::args().collect();
    let is_serve = args.len() <= 1 || args.get(1).map(String::as_str) == Some("serve");
    if !is_serve || !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        return;
    }

    if !std::path::Path::new(".env").exists() {
        return;
    }

    let env = app::http::handlers::settings::read_env();
    let has_auth = ["HYPER_ADMIN_PASSWORD", "HYPER_ADMIN_TOKEN", "HYPER_ADMIN_USER"]
        .iter()
        .any(|key| env.get(*key).map(|value| !value.is_empty()).unwrap_or(false));
    if has_auth {
        return;
    }

    eprintln!("未设置 WebUI/API 登录密钥。");
    eprintln!("直接回车跳过（仅本机使用），或输入一个密钥：");
    print!("后台密钥: ");
    let _ = std::io::stdout().flush();

    let mut value = String::new();
    if std::io::stdin().read_line(&mut value).is_ok() {
        let value = value.trim();
        if !value.is_empty() {
            let _ = app::http::handlers::settings::set_env_value("HYPER_ADMIN_PASSWORD", value);
            eprintln!("已设置后台密钥，下次启动 WebUI 需要登录。");
        }
    }
}
