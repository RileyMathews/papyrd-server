use std::process::ExitCode;

use papyrd::{config::Config, migrations, shutdown, state, web};
use tracing::info;

fn main() -> Result<ExitCode, Box<dyn std::error::Error>> {
    // Dispatch migrations before starting Axum's Tokio runtime: Laravel's CLI starts its own.
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "migrate")
    {
        return Ok(migrations::command());
    }

    serve()?;
    Ok(ExitCode::SUCCESS)
}

#[tokio::main]
async fn serve() -> Result<(), Box<dyn std::error::Error>> {
    init_tracing();

    let config = Config::from_env()?;
    let state = state::AppState::new(config.clone()).await?;
    let app = web::app(state);
    let listener = tokio::net::TcpListener::bind(config.bind_address).await?;

    info!(address = %config.bind_address, "starting server");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown::signal())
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
