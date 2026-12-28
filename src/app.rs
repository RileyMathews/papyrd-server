use std::{env, net::SocketAddr};

use laravel::{
    config::{cors::Allowed, filesystems::LocalDisk},
    foundation::ApplicationBuilder,
};

use crate::{
    auth::BrowserUsers,
    config::{Config, ConfigError, configure_browser_sessions, storage_root_from_env},
    console, http, migration, routes, state,
};

pub fn configure() -> laravel::Result<ApplicationBuilder> {
    let database_url = env::var("DATABASE_URL").map_err(|_| ConfigError::MissingDatabaseUrl)?;
    let address = env::var("PAPYRD_BIND_ADDRESS")
        .as_deref()
        .unwrap_or("127.0.0.1:3000")
        .parse::<SocketAddr>()
        .map_err(ConfigError::from)?;
    let media_root = std::path::absolute(storage_root_from_env().join("media"))?;

    Ok(migration::configure(&database_url)
        .with_config(move |config, _| {
            config.server.host = address.ip().to_string();
            config.server.port = address.port();
            config
                .filesystems
                .add_disk("media", LocalDisk::new(media_root));
            config.cors.paths = vec!["*".into()];
            config.cors.headers = Allowed::only(["accept", "authorization", "content-type"]);
            config.cors.methods =
                Allowed::only(["GET", "POST", "OPTIONS", "HEAD", "PUT", "PATCH", "DELETE"]);
        })
        .with_config(configure_browser_sessions)
        .with_services(|services| {
            services.singleton(async |_| Ok(BrowserUsers));
            services.singleton(async |_| Ok(state::AppState::new(Config::from_env()?)?));
        })
        .with_commands(|commands, _| {
            commands.add::<console::reset_password>();
        })
        .with_auth(|auth, _| {
            auth.discover(env!("CARGO_CRATE_NAME"))
                .session::<BrowserUsers>();
        })
        .with_routing(|routing, _| {
            routing.web(routes::web::routes);
            routing.routes(routes::protocols::routes);
        })
        .with_middleware(|middleware, _| http::middleware::configure(middleware))
        .with_views(|views, _| {
            views.engine("xml", laravel::view::MiniJinja::new());
        }))
}
