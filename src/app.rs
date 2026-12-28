use laravel::{Application, foundation::ApplicationBuilder};

use crate::{auth::BrowserUsers, config, console, http, routes};

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_config(config::configure)
        .with_migrations(migrations())
        .with_services(|services| {
            services.singleton(async |_| Ok(BrowserUsers));
        })
        .with_commands(|commands, _| {
            commands.add::<console::reset_password>();
            commands.add::<console::ingest::watch>();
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
        })
}
