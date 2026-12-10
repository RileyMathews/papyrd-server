use std::process::ExitCode;

use laravel::{Application, config::Env, db::Transaction};
use sha2::{Digest, Sha384};
use sqlx::{Connection, PgConnection};

laravel::db::migrations!(fn registered_migrations = "migrations");

// Laravel's migration command doesn't lock. Web and ingest can start together,
// so both must wait for this lock before Laravel checks which migrations are pending.
const MIGRATION_LOCK: i64 = i64::from_be_bytes(*b"papyrdDB");

struct MigrationLock {
    _connection: PgConnection,
}

pub fn command() -> ExitCode {
    let database_url = std::env::var("DATABASE_URL")
        .ok()
        .map(|url| ("DATABASE_URL", url));
    let app = Application::configure()
        .replace_env(Env::from_iter(database_url))
        .with_migrations(registered_migrations());

    if std::env::args_os().any(|arg| arg == "--help" || arg == "-h") {
        return app.run();
    }

    app.with_services(|services| {
        // Keep the lock on its own connection so Laravel can shut down its
        // migration pool normally. Closing this connection releases the lock.
        services.singleton(async |_| {
            let url = std::env::var("DATABASE_URL")
                .map_err(|_| crate::config::ConfigError::MissingDatabaseUrl)?;
            let mut connection = PgConnection::connect(&url).await?;
            sqlx::query("begin").execute(&mut connection).await?;
            sqlx::query("select pg_advisory_xact_lock($1)")
                .bind(MIGRATION_LOCK)
                .execute(&mut connection)
                .await?;
            Ok(MigrationLock {
                _connection: connection,
            })
        });
    })
    .booted(async |app| {
        app.resolve::<MigrationLock>().await?;
        Ok(())
    })
    .run()
}

async fn adopt_sqlx_migration(
    tx: &mut Transaction<'_>,
    version: i64,
    sql: &'static str,
) -> laravel::Result<()> {
    let has_sqlx_history =
        laravel::db::query!(tx, "select to_regclass('_sqlx_migrations') is not null")
            .scalar::<bool>()
            .await?;

    if has_sqlx_history == Some(true)
        && let Some(row) = laravel::db::query!(
            tx,
            "select success, checksum from _sqlx_migrations where version = {version}"
        )
        .select_one()
        .await?
    {
        let success: bool = row.try_get("success")?;
        let checksum: Vec<u8> = row.try_get("checksum")?;
        if !success || checksum.as_slice() != Sha384::digest(sql).as_slice() {
            return Err(laravel::Error::msg(format!(
                "SQLx migration {version} is incomplete or its checksum does not match"
            )));
        }
        return Ok(());
    }

    tx.query(sql).unprepared().await?;
    Ok(())
}
