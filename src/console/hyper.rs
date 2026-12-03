use std::path::{Path, PathBuf};
use std::time::Duration;

use laravel::console::{Console, command};
use laravel::container::Inject;
use laravel::http::client;
use laravel::process;

use crate::config::hyper::Hyper;
use crate::services::hyper::log::HyperLog;
use crate::services::hyper::plugin::PluginHost;
use crate::services::hyper::runtime::BotRuntime;

/// List installed plugins and their runtime state.
#[command("plugin:list")]
pub async fn plugin_list(plugins: Inject<PluginHost>, console: &mut Console) -> laravel::Result<()> {
    let statuses = plugins.statuses().await;

    if statuses.is_empty() {
        console.info(format!("没有已安装插件（目录：{}）", plugins.dir().display()));
        return Ok(());
    }

    console.line(format!(
        "{:<24} {:<10} {:<8} {:<8} {:<8} {}",
        "ID", "VERSION", "ENABLED", "RUNNING", "PID", "NAME"
    ));

    for status in statuses {
        console.line(format!(
            "{:<24} {:<10} {:<8} {:<8} {:<8} {}",
            status.id,
            if status.version.is_empty() {
                "-"
            } else {
                &status.version
            },
            status.enabled,
            status.running,
            status.pid.map(|pid| pid.to_string()).unwrap_or_else(|| "-".to_string()),
            status.name
        ));
    }

    Ok(())
}

/// Show plugin data/ disk usage.
#[command("plugin:data")]
pub async fn plugin_data(plugins: Inject<PluginHost>, console: &mut Console) -> laravel::Result<()> {
    let limit: u64 = std::env::var("HYPER_PLUGIN_DATA_MB")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(100);

    let usage = plugins.data_usage();
    if usage.is_empty() {
        console.info("没有插件 data/ 目录");
        return Ok(());
    }

    for (id, bytes) in usage {
        console.line(format!("{id}	{} MB", bytes / 1024 / 1024));
    }
    console.line(format!("上限：{limit} MB/插件（HYPER_PLUGIN_DATA_MB）"));

    Ok(())
}

/// Install a plugin from a git URL, a local directory, or a zip archive.
#[command("plugin:install")]
pub async fn plugin_install(
    source: String,
    #[arg(long)] id: Option<String>,
    #[arg(long)] no_start: bool,
    plugins: Inject<PluginHost>,
    console: &mut Console,
) -> laravel::Result<()> {
    let plugin_id = id.unwrap_or_else(|| derive_id(&source));
    let target = plugins.dir().join(&plugin_id);

    if target.exists() {
        console.error(format!("目标目录已存在：{}", target.display()));
        return Ok(());
    }

    console.info(format!("安装插件 {plugin_id} <- {source}"));

    if source.starts_with("http://")
        || source.starts_with("https://")
        || source.starts_with("git@")
        || source.ends_with(".git")
    {
        let target_text = target.display().to_string();
        process::run(["git", "clone", "--depth", "1", source.as_str(), target_text.as_str()])
            .await?
            .ensure_successful()?;
    } else if Path::new(&source).is_dir() {
        copy_dir(Path::new(&source), &target)?;
    } else if source.ends_with(".zip") {
        let target_text = target.display().to_string();
        process::run(["unzip", "-q", source.as_str(), "-d", target_text.as_str()])
            .await?
            .ensure_successful()?;
    } else {
        console.error("未知来源：需要 git 地址、本地目录或 .zip 文件");
        return Ok(());
    }

    let manifest_path = target.join("plugin.toml");
    if !manifest_path.is_file() {
        console.error(format!("插件目录缺少 plugin.toml：{}", manifest_path.display()));
        return Ok(());
    }

    // 原生插件需要 .so；源码安装时从 target/release|debug 或源目录里找。
    let manifest: crate::services::hyper::plugin::PluginManifest =
        toml::from_str(&std::fs::read_to_string(&manifest_path)?)?;

    if manifest.entry.len() == 1 && manifest.entry[0].ends_with(".so") {
        let so_target = target.join(&manifest.entry[0]);
        if !so_target.exists() {
            let source_dir = Path::new(&source);
            let candidates = [
                source_dir.join(&manifest.entry[0]),
                PathBuf::from("target/release").join(&manifest.entry[0]),
                PathBuf::from("target/debug").join(&manifest.entry[0]),
            ];

            if let Some(found) = candidates.iter().find(|path| path.is_file()) {
                std::fs::copy(found, &so_target)?;
                console.info(format!("已复制 {}", found.display()));
            } else {
                console.error(format!(
                    "缺少 {}；请先在源码目录运行 plugin:build，或把 .so 放进插件目录",
                    manifest.entry[0]
                ));
                return Ok(());
            }
        }
    }

    console.success(format!("已安装到 {}", target.display()));

    if !no_start {
        plugins.start(&plugin_id).await?;
        console.success(format!("插件 {plugin_id} 已启动"));
    }

    Ok(())
}

/// Build a native plugin crate and install/update its .so into data/plugins.
#[command("plugin:build")]
pub async fn plugin_build(
    name: String,
    #[arg(long)] id: Option<String>,
    plugins: Inject<PluginHost>,
    console: &mut Console,
) -> laravel::Result<()> {
    let directory = if Path::new(&name).is_dir() {
        PathBuf::from(&name)
    } else {
        let candidates = [
            PathBuf::from(format!("crates/{name}-plugin")),
            PathBuf::from(format!("crates/{name}")),
        ];
        match candidates.into_iter().find(|path| path.is_dir()) {
            Some(path) => path,
            None => {
                console.error(format!("找不到插件源码目录：{name}"));
                return Ok(());
            }
        }
    };

    let manifest_path = directory.join("plugin.toml");
    let cargo_path = directory.join("Cargo.toml");
    if !manifest_path.is_file() || !cargo_path.is_file() {
        console.error(format!("{} 缺少 plugin.toml 或 Cargo.toml", directory.display()));
        return Ok(());
    }

    let manifest: crate::services::hyper::plugin::PluginManifest =
        toml::from_str(&std::fs::read_to_string(&manifest_path)?)?;
    let plugin_id = id.unwrap_or_else(|| manifest.id.clone());

    let cargo_text = std::fs::read_to_string(&cargo_path)?;
    let package = toml::from_str::<toml::Value>(&cargo_text)
        .ok()
        .and_then(|value| {
            value
                .get("package")
                .and_then(|package| package.get("name"))
                .and_then(|name| name.as_str())
                .map(str::to_string)
        })
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "Cargo.toml 缺少 package.name"))?;

    let lib_name = package.replace('-', "_");
    let default_entry = format!("lib{lib_name}.so");
    let entry = manifest
        .entry
        .first()
        .filter(|entry| entry.ends_with(".so"))
        .cloned()
        .unwrap_or(default_entry.clone());

    console.info(format!("编译 {package}（release）…"));

    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());

    if directory.starts_with("crates") {
        process::run([cargo.as_str(), "build", "--release", "-p", package.as_str()])
            .await?
            .ensure_successful()?;
    } else {
        let cargo_text = cargo_path.display().to_string();
        process::run([
            cargo.as_str(),
            "build",
            "--release",
            "--manifest-path",
            cargo_text.as_str(),
        ])
        .await?
        .ensure_successful()?;
    }

    let candidates = [
        PathBuf::from("target/release").join(&entry),
        PathBuf::from("target/release").join(&default_entry),
        directory.join("target/release").join(&default_entry),
    ];
    let Some(built) = candidates.into_iter().find(|path| path.is_file()) else {
        console.error("编译完成但找不到 .so");
        return Ok(());
    };

    let target = plugins.dir().join(&plugin_id);
    std::fs::create_dir_all(&target)?;
    std::fs::copy(&manifest_path, target.join("plugin.toml"))?;
    std::fs::copy(&built, target.join(&entry))?;

    console.success(format!("已安装 {} -> {}", built.display(), target.display()));

    let running = plugins
        .statuses()
        .await
        .iter()
        .any(|status| status.id == plugin_id && status.running);

    if running {
        plugins.reload(Some(&plugin_id)).await?;
    } else {
        plugins.start(&plugin_id).await?;
    }
    console.success(format!("插件 {plugin_id} 已启动/重载"));

    Ok(())
}

/// Stop one plugin or every plugin, then start it again without restarting the core.
#[command("plugin:reload")]
pub async fn plugin_reload(
    id: Option<String>,
    plugins: Inject<PluginHost>,
    console: &mut Console,
) -> laravel::Result<()> {
    plugins.reload(id.as_deref()).await?;
    console.success("插件已重载（主程序未重启）");

    Ok(())
}

/// Set the WebUI/API login secret (interactive).
#[command("auth:set")]
pub async fn auth_set(password: Option<String>, token: Option<String>, console: &mut Console) -> laravel::Result<()> {
    let password = match password {
        Some(password) => password,
        None if token.is_none() => console.password("设置后台登录密钥（回车跳过）").await?,
        None => String::new(),
    };

    if !password.is_empty() {
        crate::http::handlers::settings::set_env_value("HYPER_ADMIN_PASSWORD", &password)?;
        console.success("已设置后台登录密钥（HYPER_ADMIN_PASSWORD）");
    }
    if let Some(token) = token.filter(|token| !token.is_empty()) {
        crate::http::handlers::settings::set_env_value("HYPER_ADMIN_TOKEN", &token)?;
        console.success("已设置 Bearer Token（HYPER_ADMIN_TOKEN）");
    }
    if password.is_empty()
        && !std::env::var("HYPER_ADMIN_TOKEN")
            .map(|v| !v.is_empty())
            .unwrap_or(false)
    {
        console.line("未设置密钥：WebUI/API 不校验（仅适合本机自用）。");
    }
    console.line("修改 .env 后需要重启进程生效。");

    Ok(())
}

/// Create a native plugin scaffold under crates/.
#[command("plugin:new")]
pub async fn plugin_new(id: String, console: &mut Console) -> laravel::Result<()> {
    let id = id.trim().to_ascii_lowercase();
    let valid = !id.is_empty()
        && id
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-');
    if !valid {
        console.error("插件 id 只能包含小写字母、数字和短横线");
        return Ok(());
    }

    let crate_name = format!("{id}-plugin");
    let directory = std::path::PathBuf::from("crates").join(&crate_name);
    if directory.exists() {
        console.error(format!("{} 已存在", directory.display()));
        return Ok(());
    }

    let lib_name = crate_name.replace('-', "_");
    let entry = format!("lib{lib_name}.so");

    std::fs::create_dir_all(directory.join("src"))?;
    std::fs::write(
        directory.join("Cargo.toml"),
        format!(
            "[package]\nname = {crate_name:?}\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[lib]\ncrate-type = [\"cdylib\"]\n\n[dependencies]\nhyper-plugin-sdk = {{ path = \"../hyper-plugin-sdk\" }}\nserde_json = \"1\"\n"
        ),
    )?;
    std::fs::write(
        directory.join("plugin.toml"),
        format!(
            "id = {id:?}\nname = \"新插件\"\nversion = \"0.1.0\"\ndescription = \"\"\nkind = \"extension\"\nentry = [{entry:?}]\nenabled = true\nauto_start = true\nhooks = [\"bot/message\"]\n"
        ),
    )?;
    std::fs::write(
        directory.join("src/lib.rs"),
        r#"use hyper_plugin_sdk::{Hyper, export_plugin};
use serde_json::json;

fn apply(hyper: &mut Hyper) {
    hyper.help("新插件（new-plugin）
发送 ping 回复 pong。");

    hyper.on_message(|session| {
        if session.stripped_content() == "ping" {
            return Some(json!({"type": "reply", "content": "pong"}).to_string());
        }
        None
    });

    hyper.command("hello", "打个招呼", |session| {
        Some(
            json!({"type": "reply", "content": format!("你好，{}", session.user_name())})
                .to_string(),
        )
    });
}

export_plugin!(apply);
"#,
    )?;

    let manifest = std::fs::read_to_string("Cargo.toml")?;
    let member = format!("crates/{crate_name}");
    if !manifest.contains(&member) {
        let updated = manifest.replacen("members = [", &format!("members = [\"{member}\", "), 1);
        std::fs::write("Cargo.toml", updated)?;
    }

    console.success(format!("已生成 {}", directory.display()));
    console.line("下一步：");
    console.line(format!("  1. 编辑 {}/src/lib.rs", directory.display()));
    console.line(format!("  2. cargo build -p {crate_name}"));
    console.line(format!("  3. mkdir -p data/plugins/{id}"));
    console.line(format!(
        "     cp target/debug/{entry} data/plugins/{id}/ && cp {}/plugin.toml data/plugins/{id}/",
        directory.display()
    ));
    console.line(format!("  4. cargo run -- plugin:enable {id}"));

    Ok(())
}

/// Show a plugin's help.txt (registered via hyper.help).
#[command("plugin:help")]
pub async fn plugin_help(id: String, plugins: Inject<PluginHost>, console: &mut Console) -> laravel::Result<()> {
    let path = plugins.dir().join(&id).join("help.txt");
    match std::fs::read_to_string(&path) {
        Ok(text) => {
            for line in text.lines() {
                console.line(line.to_string());
            }
        }
        Err(_) => console.error(format!("插件 {id} 没有 help.txt")),
    }

    Ok(())
}

/// Enable a plugin and start it.
#[command("plugin:enable")]
pub async fn plugin_enable(id: String, plugins: Inject<PluginHost>, console: &mut Console) -> laravel::Result<()> {
    plugins.set_enabled(&id, true).await?;
    console.success(format!("插件 {id} 已启用"));

    Ok(())
}

/// Disable a plugin and stop it.
#[command("plugin:disable")]
pub async fn plugin_disable(id: String, plugins: Inject<PluginHost>, console: &mut Console) -> laravel::Result<()> {
    plugins.set_enabled(&id, false).await?;
    console.success(format!("插件 {id} 已停用"));

    Ok(())
}

/// Start a stopped plugin.
#[command("plugin:start")]
pub async fn plugin_start(id: String, plugins: Inject<PluginHost>, console: &mut Console) -> laravel::Result<()> {
    plugins.start(&id).await?;
    console.success(format!("插件 {id} 已启动"));

    Ok(())
}

/// Stop a running plugin.
#[command("plugin:stop")]
pub async fn plugin_stop(id: String, plugins: Inject<PluginHost>, console: &mut Console) -> laravel::Result<()> {
    plugins.stop(&id).await?;
    console.success(format!("插件 {id} 已停止"));

    Ok(())
}

/// Remove an installed plugin from disk.
#[command("plugin:remove")]
pub async fn plugin_remove(id: String, plugins: Inject<PluginHost>, console: &mut Console) -> laravel::Result<()> {
    let manifest_path = plugins.dir().join(&id).join("plugin.toml");
    if let Some(manifest) = std::fs::read_to_string(&manifest_path)
        .ok()
        .and_then(|text| toml::from_str::<crate::services::hyper::plugin::PluginManifest>(&text).ok())
        && manifest.builtin
    {
        console.error(format!("插件 {id} 是内置插件，只能停用，不能卸载"));
        return Ok(());
    }

    let _ = plugins.stop(&id).await;
    let directory = plugins.dir().join(&id);

    if directory.exists() {
        std::fs::remove_dir_all(&directory)?;
    }

    console.success(format!("已删除插件 {id}"));

    Ok(())
}

/// Check the latest GitHub release.
#[command("update:check")]
pub async fn update_check(console: &mut Console) -> laravel::Result<()> {
    let release = fetch_latest_release().await?;
    let Some(tag) = release["tag_name"].as_str() else {
        let message = release["message"].as_str().unwrap_or("GitHub API returned no tag_name");
        console.error(format!("检查更新失败：{message}"));
        return Ok(());
    };

    console.success(format!("当前版本：{}", env!("CARGO_PKG_VERSION")));
    console.line(format!("最新发布：{tag}"));

    if let Some(notes) = release["body"].as_str() {
        let preview: String = notes.lines().take(8).collect::<Vec<_>>().join("\n");
        console.line(format!("更新说明：\n{preview}"));
    }

    Ok(())
}

/// Download and stage the latest release archive.
#[command("update:apply")]
pub async fn update_apply(
    #[arg(long)] from: Option<String>,
    #[arg(long)] restart: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    let (tag, extract) = if let Some(directory) = from {
        ("local".to_string(), PathBuf::from(directory))
    } else {
        let release = fetch_latest_release().await?;
        let tag = release["tag_name"].as_str().unwrap_or("unknown").to_string();
        let assets = release["assets"].as_array().cloned().unwrap_or_default();

        let Some(asset) = assets.iter().find(|asset| {
            asset["name"]
                .as_str()
                .map(|name| name.ends_with(".zip"))
                .unwrap_or(false)
        }) else {
            console.error("该发布没有 zip 产物");
            return Ok(());
        };

        let name = asset["name"].as_str().unwrap_or("release.zip");
        let url = asset["browser_download_url"].as_str().unwrap_or_default().to_string();
        let config = laravel::config();
        let hyper = config.section::<Hyper>();
        let stage = PathBuf::from(&hyper.data_dir).join("update").join(&tag);

        tokio::fs::create_dir_all(&stage).await?;

        console.info(format!("下载 {name} ..."));
        let response = client::get(url).header("User-Agent", "hyper-bot").await?;
        if response.failed() {
            console.error(format!("下载失败：HTTP {}", response.status()));
            return Ok(());
        }

        let archive = stage.join(name);
        tokio::fs::write(&archive, response.bytes()).await?;
        console.success(format!("已下载到 {}", archive.display()));

        let extract = stage.join("extract");
        let extract_text = extract.display().to_string();
        let archive_text = archive.display().to_string();
        process::run(["unzip", "-q", archive_text.as_str(), "-d", extract_text.as_str()])
            .await?
            .ensure_successful()?;

        console.success(format!("已解压到 {}", extract.display()));
        (tag, extract)
    };

    let candidates = [
        extract.join("hyper-bot"),
        extract.join("dist").join("hyper-bot"),
        extract.join("target/release").join("hyper-bot"),
    ];
    let Some(new_binary) = candidates.into_iter().find(|path| path.is_file()) else {
        console.error(format!("{} 里找不到 hyper-bot", extract.display()));
        return Ok(());
    };

    let current = std::env::current_exe()?;
    let backup = current.with_file_name(format!("hyper-bot.bak-{tag}"));
    std::fs::copy(&current, &backup)?;

    let temporary = current.with_file_name("hyper-bot.new");
    std::fs::copy(&new_binary, &temporary)?;
    std::fs::set_permissions(&temporary, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
    std::fs::rename(&temporary, &current)?;

    // 同步内置 .so（如果发布包带了）。
    let builtin = extract.join("builtin-plugins");
    if builtin.is_dir()
        && let Some(parent) = current.parent()
    {
        let _ = copy_dir(&builtin, &parent.join("builtin-plugins"));
    }

    console.success(format!("已更新 {}（备份：{}）", current.display(), backup.display()));

    if restart {
        let script = format!("sleep 2; exec {}", shell_quote(&current.display().to_string()));
        let _ = std::process::Command::new("sh")
            .args(["-c", script.as_str()])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
        console.info("已触发重启（当前进程即将退出）");
        std::process::exit(0);
    } else {
        console.line("请手动重启进程（或加 --restart）。");
    }

    Ok(())
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// Tail the structured hyper log file.
#[command("logs:tail")]
pub async fn logs_tail(
    #[arg(long, default_value_t = 80)] lines: usize,
    log: Inject<HyperLog>,
    console: &mut Console,
) -> laravel::Result<()> {
    let path = log.path().clone();
    let content = tokio::fs::read_to_string(&path).await.unwrap_or_default();
    let all: Vec<&str> = content.lines().collect();
    let start = all.len().saturating_sub(lines);

    for line in &all[start..] {
        console.line(*line);
    }

    Ok(())
}

/// Print environment and configuration checks.
#[command("doctor")]
pub async fn doctor(console: &mut Console) -> laravel::Result<()> {
    let config = laravel::config();
    let hyper = config.section::<Hyper>();
    let config = &hyper;

    console.line(format!("hyper-bot {}", env!("CARGO_PKG_VERSION")));
    let default_protocol = if config.default_protocol.is_empty() {
        "(none; enable a protocol plugin)"
    } else {
        config.default_protocol.as_str()
    };
    console.line(format!("default protocol: {default_protocol}"));
    console.line(format!("data dir: {}", config.data_dir));
    console.line(format!("plugins dir: {}", config.plugins_dir));
    console.line(format!("log file: {}", config.log_file));
    console.line(format!(
        "satori endpoint: {}",
        config.satori_endpoint.as_deref().unwrap_or("(未配置)")
    ));
    console.line(format!(
        "satori token: {}",
        if config.satori_token.as_deref().unwrap_or("").is_empty() {
            "(未配置)"
        } else {
            "(已配置)"
        }
    ));
    console.line(format!(
        "plugins dir exists: {}",
        Path::new(&config.plugins_dir).is_dir()
    ));

    Ok(())
}

/// Emit a synthetic message event to every extension plugin.
#[command("event:emit")]
pub async fn event_emit(
    content: String,
    #[arg(long, default_value = "debug:c1")] channel: String,
    #[arg(long, default_value = "debug:u1")] user: String,
    runtime: Inject<BotRuntime>,
    console: &mut Console,
) -> laravel::Result<()> {
    runtime.start().await?;
    runtime.emit_synthetic_message(&channel, &user, &content).await;
    tokio::time::sleep(Duration::from_millis(2000)).await;
    console.success(format!("已发送事件：{content}"));

    Ok(())
}

/// Send a message through the running protocol plugin.
#[command("message:send")]
pub async fn message_send(
    channel: String,
    content: String,
    runtime: Inject<BotRuntime>,
    console: &mut Console,
) -> laravel::Result<()> {
    runtime.start().await?;

    match runtime.send_message(&channel, &content).await {
        Ok(result) => console.success(format!("已发送：{result}")),
        Err(error) => console.error(format!("发送失败：{error}")),
    }

    Ok(())
}

/// Run the bot runtime in the foreground (plugins + protocol client).
#[command("bot:run")]
pub async fn bot_run(runtime: Inject<BotRuntime>, console: &mut Console) -> laravel::Result<()> {
    runtime.start().await?;
    console.success("bot runtime started; press Ctrl+C to stop");

    loop {
        tokio::time::sleep(Duration::from_secs(3600)).await;
    }
}

async fn fetch_latest_release() -> laravel::Result<serde_json::Value> {
    let config = laravel::config();
    let hyper = config.section::<Hyper>();

    let mut request = client::get("https://api.github.com/repos/OIAPI/hyper-bot/releases/latest")
        .header("User-Agent", "hyper-bot")
        .accept_json();

    if let Some(token) = &hyper.github_token
        && !token.is_empty()
    {
        request = request.token(token.as_str());
    }

    let response = request.await?;

    if response.failed() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::Other,
            format!("GitHub API HTTP {}", response.status()),
        )
        .into());
    }

    Ok(response.json::<serde_json::Value>()?)
}

fn derive_id(source: &str) -> String {
    let trimmed = source.trim_end_matches('/');
    let name = trimmed
        .rsplit('/')
        .next()
        .unwrap_or("plugin")
        .trim_end_matches(".git")
        .trim_end_matches(".zip");

    let mut id = String::new();
    for character in name.chars() {
        if character.is_ascii_alphanumeric() || character == '-' || character == '_' {
            id.push(character.to_ascii_lowercase());
        } else if !id.ends_with('-') {
            id.push('-');
        }
    }

    let id = id.trim_matches('-').to_string();

    if id.is_empty() { "plugin".to_string() } else { id }
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;

    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let source = entry.path();
        let target = to.join(entry.file_name());

        if source.is_dir() {
            copy_dir(&source, &target)?;
        } else {
            std::fs::copy(&source, &target)?;
        }
    }

    Ok(())
}
