use laravel::{
    Application, Error,
    config::{
        Env,
        database::{ConnectionConfig, Database},
    },
    db,
    foundation::ApplicationBuilder,
};

use crate::config::{ConfigError, postgres};

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> Result<ApplicationBuilder, ConfigError> {
    let url = postgres::database_url()?;

    Ok(Application::configure()
        // Keep using the process environment, as in the released app.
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

pub fn database_unavailable(error: &Error) -> bool {
    use std::io::ErrorKind;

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
