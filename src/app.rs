use laravel::{
    Application,
    config::{
        Env,
        database::{ConnectionConfig, Database},
    },
    foundation::ApplicationBuilder,
};

use crate::config::ConfigError;

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> Result<ApplicationBuilder, ConfigError> {
    let url = std::env::var("DATABASE_URL").map_err(|_| ConfigError::MissingDatabaseUrl)?;

    Ok(Application::configure()
        // Keep using the process environment, as in the released app.
        .replace_env(Env::from_iter(std::env::vars()))
        .with_config(move |config, _| {
            config.database = Database {
                default: "postgres".into(),
                connections: [(
                    "postgres".into(),
                    ConnectionConfig::new(url).max_connections(5),
                )]
                .into_iter()
                .collect(),
            };
        })
        .with_migrations(migrations()))
}
