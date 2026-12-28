use std::{
    collections::HashSet,
    ffi::OsStr,
    io::ErrorKind,
    path::{Path, PathBuf},
    time::Duration,
};

use laravel::{
    Error,
    console::{Console, command},
    db,
};
use laravel_database::db::migrations::{MigrationsInternals, Migrator};
use notify::{Config as NotifyConfig, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use tokio::sync::mpsc;
use tracing::{debug, error, info, warn};

use crate::{
    config::Papyrd,
    ingest::{self, IngestError},
};

#[command("ingest:watch", long_running)]
pub async fn watch(console: &mut Console) -> laravel::Result<()> {
    let shutdown = console.trap_shutdown()?;
    tokio::select! {
        _ = shutdown.wait() => return Ok(()),
        result = wait_for_schema() => result?,
    }

    let config = laravel::config();
    let ingest_root = &config.section::<Papyrd>().ingest_root;
    tokio::fs::create_dir_all(ingest_root).await?;
    tokio::fs::create_dir_all(ingest_root.join("failed")).await?;

    info!(path = %ingest_root.display(), "starting initial ingest directory scan");
    process_existing_files(ingest_root, &shutdown).await?;
    if shutdown.is_requested() {
        return Ok(());
    }
    info!(path = %ingest_root.display(), "initial ingest directory scan completed");

    let (tx, mut rx) = mpsc::unbounded_channel::<PathBuf>();
    let mut watcher = RecommendedWatcher::new(
        move |result: Result<notify::Event, notify::Error>| match result {
            Ok(event) => {
                debug!(kind = ?event.kind, paths = ?event.paths, "watch event received");

                if !matches!(event.kind, EventKind::Create(_) | EventKind::Modify(_)) {
                    debug!(kind = ?event.kind, "ignoring non create/modify watch event");
                    return;
                }

                for path in event.paths {
                    debug!(path = %path.display(), "queueing file from watch event");
                    let _ = tx.send(path);
                }
            }
            Err(error) => {
                error!(error = ?error, "file watch event error");
            }
        },
        NotifyConfig::default(),
    )?;

    watcher.watch(ingest_root, RecursiveMode::NonRecursive)?;

    info!(path = %ingest_root.display(), "starting ingest watcher");

    while let Some(path) = tokio::select! {
        biased;
        _ = shutdown.wait() => None,
        path = rx.recv() => path,
    } {
        if !is_epub(&path) {
            debug!(path = %path.display(), "ignoring non-epub path");
            continue;
        }

        debug!(path = %path.display(), "processing watched epub path");
        if let Err(error) = process_file(ingest_root, &path).await {
            error!(path = %path.display(), error = ?error, "failed to process ingest file");
        }
    }

    Ok(())
}

async fn wait_for_schema() -> laravel::Result<()> {
    let migrations = laravel::resolve::<db::Migrations>().await?;
    let required = migrations.by_name();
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

async fn process_existing_files(
    ingest_root: &Path,
    shutdown: &laravel::console::Shutdown,
) -> Result<(), std::io::Error> {
    let mut entries = tokio::fs::read_dir(ingest_root).await?;

    while let Some(entry) = entries.next_entry().await? {
        if shutdown.is_requested() {
            break;
        }
        let path = entry.path();
        let file_type = entry.file_type().await?;
        if !file_type.is_file() || !is_epub(&path) {
            debug!(path = %path.display(), "ignoring existing non-epub path");
            continue;
        }

        debug!(path = %path.display(), "processing existing epub found during startup scan");

        if let Err(error) = process_file(ingest_root, &path).await {
            error!(path = %path.display(), error = ?error, "failed to process existing ingest file");
        }
    }

    Ok(())
}

async fn process_file(ingest_root: &Path, path: &Path) -> Result<(), std::io::Error> {
    if !tokio::fs::try_exists(path).await? {
        debug!(path = %path.display(), "path no longer exists, skipping");
        return Ok(());
    }

    let metadata = tokio::fs::metadata(path).await?;
    let bytes = tokio::fs::read(path).await?;
    let byte_len = bytes.len();
    let has_zip_signature = bytes.starts_with(b"PK");
    debug!(
        path = %path.display(),
        byte_len,
        metadata_len = metadata.len(),
        has_zip_signature,
        "read ingest candidate file"
    );
    let original_filename = path
        .file_name()
        .and_then(OsStr::to_str)
        .map(ToOwned::to_owned);

    info!(path = %path.display(), "starting ingest");

    match ingest::ingest_epub(original_filename, bytes).await {
        Ok(ingested) => {
            info!(path = %path.display(), title = %ingested.title, "ingest succeeded");
            let _ = tokio::fs::remove_file(path).await;
        }
        Err(IngestError::Duplicate) => {
            warn!(path = %path.display(), "duplicate ingest file, removing");
            let _ = tokio::fs::remove_file(path).await;
        }
        Err(IngestError::Invalid(message)) => {
            warn!(
                path = %path.display(),
                reason = %message,
                byte_len,
                has_zip_signature,
                "invalid ingest file, moving to failed/"
            );
            let failed_path = ingest_root.join("failed").join(
                path.file_name()
                    .unwrap_or_else(|| OsStr::new("unknown.epub")),
            );
            if let Err(error) = tokio::fs::rename(path, &failed_path).await {
                warn!(
                    path = %path.display(),
                    failed_path = %failed_path.display(),
                    error = ?error,
                    "rename to failed path failed, deleting file instead"
                );
                let _ = tokio::fs::remove_file(path).await;
            } else {
                warn!(
                    from = %path.display(),
                    to = %failed_path.display(),
                    "moved invalid ingest file to failed directory"
                );
            }
        }
        Err(IngestError::App(error)) => {
            error!(path = %path.display(), error = ?error, "app ingest error, keeping file for retry");
        }
    }

    Ok(())
}

fn is_epub(path: &Path) -> bool {
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|value| value.eq_ignore_ascii_case("epub"))
}
