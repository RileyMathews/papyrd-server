use laravel::{Application, foundation::ApplicationBuilder};

use crate::{auth::BrowserUsers, config, console, http, routes};

use http::guards::{GuardError, KosyncAuth, MediaAuth, OpdsBasicAuth};

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_config(config::configure)
        .with_migrations(migrations())
        .with_schema(laravel::db::schema!("database/schema"))
        .with_services(|services| {
            services.singleton(async |_| Ok(BrowserUsers));
            services.singleton(async |_| Ok(OpdsBasicAuth));
            services.singleton(async |_| Ok(KosyncAuth));
            services.singleton(async |_| Ok(MediaAuth));
        })
        .with_commands(|commands, _| {
            commands.add::<console::reset_password>();
            commands.add::<console::ingest::watch>();
        })
        .with_auth(|auth, _| {
            auth.discover(env!("CARGO_CRATE_NAME"))
                .session::<BrowserUsers>();
        })
        .with_middleware(|middleware, config| {
            let proxies = &config.section::<config::Papyrd>().trusted_proxies;
            if !proxies.is_empty() {
                middleware
                    .try_trust_proxies(proxies)
                    .expect("Invalid PAPYRD_TRUSTED_PROXIES");
            }
        })
        .with_routing(|routing, _| {
            routing.web(routes::web::routes);
            routing.routes(routes::protocols::routes);
        })
        .with_errors(|errors, _| {
            errors.render(|error: &GuardError, _, _| Some(error.response()));
        })
        .with_views(|views, _| {
            views.engine("xml", laravel::view::MiniJinja::new());
        })
}
