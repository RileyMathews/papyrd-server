use std::{process::ExitCode, time::Duration};

use laravel::{Error, db};
use papyrd::{app, config::Config, state, web};

fn main() -> laravel::Result<ExitCode> {
    match std::env::args().nth(1).as_deref() {
        Some("migrate" | "migrate:status") => return Ok(app::configure()?.run()),
        Some("db:wait") => wait_for_database()?,
        _ => serve()?,
    }
    Ok(ExitCode::SUCCESS)
}

#[tokio::main]
async fn wait_for_database() -> laravel::Result<()> {
    let app = app::configure()?.try_create()?;
    app.boot().await?;
    app.scope(async || {
        tokio::time::timeout(Duration::from_secs(30), async {
            loop {
                match db::query!("select 1").scalar::<i32>().await {
                    Ok(_) => return Ok(()),
                    Err(error) if app::database_unavailable(&error) => {
                        eprintln!("Waiting for PostgreSQL: {error}");
                    }
                    Err(error) => return Err(error),
                }
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
        })
        .await
        .map_err(|_| Error::msg("PostgreSQL was not ready within 30 seconds"))?
    })
    .await?;
    Ok(())
}

#[tokio::main]
async fn serve() -> laravel::Result<()> {
    init_tracing();

    let config = Config::from_env()?;
    let address = config.bind_address;
    let state = state::AppState::new(config)?;
    let app = app::configure()?
        .with_services(|services| {
            services.instance(state);
        })
        .with_routing(|routing, _| {
            // These routes already implement Papyrd's cookie and protocol authentication.
            routing.routes(web::routes);
        })
        .with_middleware(|middleware, _| web::middleware(middleware))
        .try_create()?;

    app.serve(address).await?;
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
