use std::path::PathBuf;
use std::sync::Arc;

use laravel::foundation::ApplicationBuilder;
use laravel::{Application, inertia, model};

use crate::config::hyper::Hyper;
use crate::http::middleware::{HandleInertiaRequests, admin_auth, example_middleware};
use crate::models::User;
use crate::routes;
use crate::services::hyper::log::HyperLog;
use crate::services::hyper::plugin::PluginHost;
use crate::services::hyper::runtime::BotRuntime;

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(laravel::db::migrations!("database/migrations"))
        .with_schema(laravel::db::schema!("database/schema"))
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_services(|services| {
            services.singleton(async |app| {
                let config = app.config().section::<Hyper>();
                HyperLog::new(PathBuf::from(&config.log_file)).await
            });

            services.singleton(async |app| {
                let config = app.config().section::<Hyper>();
                let log: Arc<HyperLog> = app.resolve::<HyperLog>().await?;
                PluginHost::new(PathBuf::from(&config.plugins_dir), (*log).clone()).await
            });

            services.singleton(async |app| {
                let config = app.config().section::<Hyper>();
                let log: Arc<HyperLog> = app.resolve::<HyperLog>().await?;
                let plugins: Arc<PluginHost> = app.resolve::<PluginHost>().await?;

                Ok(BotRuntime::new((*log).clone(), plugins, config.owner_ids()))
            });
        })
        .with_routing(|routing, _| {
            routing
                .web(routes::web::routes)
                .api(routes::api::routes)
                .channels(routes::channels::routes)
                .health("/up");
        })
        .with_middleware(|middleware, _| {
            middleware
                .web(|web| {
                    web.append(admin_auth)
                        .append(inertia::middleware(HandleInertiaRequests))
                        .append(example_middleware);
                })
                .api(|api| {
                    api.append(admin_auth);
                });
        })
        .booted(async |app| {
            let config = app.config().section::<Hyper>();

            if !config.autostart_enabled() {
                return Ok(());
            }

            let args: Vec<String> = std::env::args().collect();
            let should_start = args.len() <= 1 || args.iter().any(|arg| arg == "serve" || arg == "bot:run");

            if should_start {
                app.resolve::<BotRuntime>().await?.start().await?;
            }

            Ok(())
        })
}

pub fn create() -> Application {
    configure().create()
}
