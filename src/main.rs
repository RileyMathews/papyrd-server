use std::{env, process::ExitCode};

use papyrd::{
    config::{Config, ConfigError},
    migration, state, web,
};
use tracing::info;

fn main() -> laravel::Result<ExitCode> {
    match env::args().nth(1).as_deref() {
        Some("migrate") => {
            if env::args().skip(2).any(|arg| arg != "--force") {
                return Err(laravel::Error::msg("usage: papyrd migrate [--force]"));
            }
            migrate()?;
        }
        Some("migrate:status") => {
            let database_url =
                env::var("DATABASE_URL").map_err(|_| ConfigError::MissingDatabaseUrl)?;
            return Ok(migration::configure(&database_url)?.run());
        }
        _ => serve()?,
    }
    Ok(ExitCode::SUCCESS)
}

#[tokio::main]
async fn migrate() -> laravel::Result<()> {
    init_tracing();
    let database_url = env::var("DATABASE_URL").map_err(|_| ConfigError::MissingDatabaseUrl)?;
    let count = migration::apply(&database_url).await?;
    if count == 0 {
        println!("No pending migrations");
    } else {
        println!("Applied {count} migration(s)");
    }
    Ok(())
}

#[tokio::main]
async fn serve() -> laravel::Result<()> {
    init_tracing();

    let config = Config::from_env()?;
    migration::apply(&config.database_url).await?;
    let state = state::AppState::new(config.clone()).await?;
    let app = web::app(state);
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
