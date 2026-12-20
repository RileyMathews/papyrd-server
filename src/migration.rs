use std::{collections::HashSet, io::ErrorKind, time::Duration};

use laravel::{
    Application, Error,
    config::{
        Env,
        database::{ConnectionConfig, Database},
    },
    db,
    foundation::ApplicationBuilder,
};
use laravel_database::db::migrations::{MigrationsInternals, Migrator};
use tracing::info;

use crate::config::{ConfigError, postgres};

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure(database_url: &str) -> Result<ApplicationBuilder, ConfigError> {
    let url = postgres::normalize_url(database_url)?;
    Ok(Application::configure()
        .replace_env(Env::from_iter(std::env::vars_os().filter_map(
            |(key, value)| Some((key.into_string().ok()?, value.into_string().ok()?)),
        )))
        .with_config(move |config, _| {
            config.database = Database {
                default: "postgres".into(),
                connections: [(
                    "postgres".into(),
                    ConnectionConfig::new(url.as_str()).max_connections(5),
                )]
                .into_iter()
                .collect(),
            };
        })
        .with_migrations(migrations()))
}

pub async fn apply(database_url: &str) -> laravel::Result<usize> {
    let app = configure(database_url)?.try_create()?;
    app.boot().await?;
    app.scope(async || {
        let migrations = laravel::resolve::<db::Migrations>().await?;
        let connection = db::default_connection()?;
        // Hold a PostgreSQL advisory lock on a separate connection. Each Laravel migration
        // can then commit independently, including the migration that adds an enum value.
        let mut lock = connection.begin().await?;
        lock.query("select pg_advisory_xact_lock(1346457689, 1)")
            .select()
            .await?;
        let migrator = Migrator {
            connection,
            migrations: &migrations,
        };
        let count = migrator
            .migrate(|name| info!(migration = name, "applying database migration"))
            .await?;
        lock.commit().await?;
        Ok(count)
    })
    .await
}

pub async fn wait_for_schema(database_url: &str) -> laravel::Result<()> {
    let app = configure(database_url)?.try_create()?;
    app.boot().await?;
    app.scope(async || {
        let migrations = laravel::resolve::<db::Migrations>().await?;
        let required = migrations.by_name();
        if required.is_empty() {
            return Err(Error::msg("No registered database migrations"));
        }
        let migrator = Migrator {
            connection: db::default_connection()?,
            migrations: &migrations,
        };
        let mut next_log = tokio::time::Instant::now();
        loop {
            let reason = match migrator.ran().await {
                Ok(rows) => {
                    let applied: HashSet<_> = rows.into_iter().map(|row| row.name).collect();
                    let pending = required
                        .keys()
                        .filter(|name| !applied.contains(**name))
                        .count();
                    if pending == 0 {
                        return Ok(());
                    }
                    format!("{pending} migration(s) pending")
                }
                Err(error) if database_unavailable(&error) => error.to_string(),
                Err(error) => return Err(error),
            };
            let now = tokio::time::Instant::now();
            if now >= next_log {
                info!(%reason, "waiting for the web service to migrate the database");
                next_log = now + Duration::from_secs(30);
            }
            tokio::time::sleep(Duration::from_secs(3)).await;
        }
    })
    .await
}

fn database_unavailable(error: &Error) -> bool {
    db::is_lost_connection(error)
        || match error.downcast_ref::<db::DatabaseError>() {
            Some(db::DatabaseError::Io(error)) => matches!(
                error.kind(),
                ErrorKind::ConnectionRefused
                    | ErrorKind::TimedOut
                    | ErrorKind::HostUnreachable
                    | ErrorKind::NetworkUnreachable
            ),
            Some(db::DatabaseError::PoolTimedOut) => true,
            Some(db::DatabaseError::Database(error)) => error.code.as_deref() == Some("57P03"),
            _ => false,
        }
}
