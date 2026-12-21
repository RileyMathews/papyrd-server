use std::{env, process::ExitCode};

use papyrd::{
    config::{Config, ConfigError},
    migration, state, web,
};
use tracing::info;

fn main() -> laravel::Result<ExitCode> {
    // TODO: Remove this dispatch once Laravel owns the web server entry point.
    match env::args().nth(1).as_deref() {
        Some("migrate" | "migrate:status") => {
            let database_url =
                env::var("DATABASE_URL").map_err(|_| ConfigError::MissingDatabaseUrl)?;
            return Ok(migration::configure(&database_url).run());
        }
        _ => serve()?,
    }
    Ok(ExitCode::SUCCESS)
}

#[tokio::main]
async fn serve() -> laravel::Result<()> {
    init_tracing();

    let config = Config::from_env()?;
    let state = state::AppState::new(config.clone())?;
    let laravel_state = state.clone();
    let laravel = migration::configure(&config.database_url)
        .with_services(move |services| {
            services.instance(laravel_state);
        })
        .with_routing(|routing, _| {
            routing.routes(web::laravel_routes);
        })
        .with_middleware(|middleware, _| web::middleware(middleware))
        .with_views(|views, _| {
            views.engine("xml", laravel::view::MiniJinja::new());
        })
        .try_create()?;
    laravel.boot().await?;
    migration::apply(&laravel).await?;
    let app = web::app(laravel.into_router());
    let listener = tokio::net::TcpListener::bind(config.bind_address).await?;

    info!(address = %config.bind_address, "starting server");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    Ok(())
}

fn init_tracing() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "papyrd=debug,tower_http=debug".into()),
        )
        .with_target(false)
        .compact()
        .init();
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("failed to install signal handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }

    info!("shutdown signal received");
}
