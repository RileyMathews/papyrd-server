use std::{
    collections::HashSet,
    ffi::OsStr,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use laravel::{Error, db};
use laravel_database::db::migrations::{MigrationsInternals, Migrator};
use notify::{Config as NotifyConfig, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use papyrd::{
    app,
    config::Config,
    ingest::{self, IngestError},
    state,
};
use tokio::sync::mpsc;
use tracing::{debug, error, info, warn};

#[tokio::main]
async fn main() -> laravel::Result<()> {
    init_tracing();

    let config = Config::from_env()?;
    let app = app::configure()?.try_create()?;
    app.boot().await?;
    let shutdown = shutdown_signal();
    tokio::pin!(shutdown);
    tokio::select! {
        biased;
        _ = &mut shutdown => return Ok(()),
        result = app.scope(wait_for_schema) => result?,
    }

    tokio::fs::create_dir_all(config.ingest_root.join("failed")).await?;
    let ingest_root = tokio::fs::canonicalize(&config.ingest_root).await?;
    let state = state::AppState::new(config)?;
    let (tx, mut rx) = mpsc::unbounded_channel::<PathBuf>();
    let queued = Arc::new(Mutex::new(HashSet::new()));
    let enqueue = {
        let queued = Arc::clone(&queued);
        move |path: PathBuf| {
            if is_epub(&path)
                && queued
                    .lock()
                    .expect("ingest queue lock poisoned")
                    .insert(path.clone())
            {
                let _ = tx.send(path);
            }
        }
    };
    let enqueue_event = enqueue.clone();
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
                    enqueue_event(path);
                }
            }
            Err(error) => {
                error!(error = ?error, "file watch event error");
            }
        },
        NotifyConfig::default(),
    )?;

    watcher.watch(&ingest_root, RecursiveMode::NonRecursive)?;

    info!(path = %ingest_root.display(), "watching the inbox and queueing the startup backlog");
    let scan = async {
        let mut entries = tokio::fs::read_dir(&ingest_root).await?;
        while let Some(entry) = entries.next_entry().await? {
            if entry.file_type().await?.is_file() {
                enqueue(entry.path());
            }
        }
        Ok::<(), std::io::Error>(())
    };
    tokio::select! {
        biased;
        _ = &mut shutdown => return Ok(()),
        result = scan => result?,
    }

    while let Some(path) = tokio::select! {
        biased;
        _ = &mut shutdown => None,
        path = rx.recv() => path,
    } {
        queued
            .lock()
            .expect("ingest queue lock poisoned")
            .remove(&path);
        if let Err(error) = app
            .scope(async || process_file(&state, &ingest_root, &path).await)
            .await
        {
            error!(path = %path.display(), error = ?error, "failed to process ingest file");
        }
    }

    Ok(())
}

async fn wait_for_schema() -> laravel::Result<()> {
    // Laravel 0.4 has no public read-only pending-migrations API.
    let registered = laravel::resolve::<db::Migrations>().await?;
    let required = registered.by_name();
    if required.is_empty() {
        return Err(Error::msg("Ingest has no registered migrations"));
    }
    let migrator = Migrator {
        connection: db::default_connection()?,
        migrations: &registered,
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
            Err(error) if app::database_unavailable(&error) => error.to_string(),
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

async fn shutdown_signal() {
    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("failed to install SIGTERM handler")
            .recv()
            .await;
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {},
        _ = terminate => {},
    }
    info!("shutdown signal received");
}

async fn process_file(
    state: &state::AppState,
    ingest_root: &Path,
    path: &Path,
) -> Result<(), std::io::Error> {
    if !tokio::fs::try_exists(path).await? {
        debug!(path = %path.display(), "path no longer exists, skipping");
        return Ok(());
    }

    let metadata = tokio::fs::metadata(path).await?;
    let bytes = tokio::fs::read(path).await?;
    let has_zip_signature = bytes.starts_with(b"PK");
    debug!(
        path = %path.display(),
        byte_len = bytes.len(),
        metadata_len = metadata.len(),
        has_zip_signature,
        "read ingest candidate file"
    );
    let original_filename = path
        .file_name()
        .and_then(OsStr::to_str)
        .map(ToOwned::to_owned);

    info!(path = %path.display(), "starting ingest");

    match ingest::ingest_epub(state, original_filename, &bytes).await {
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
                byte_len = bytes.len(),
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

fn init_tracing() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,papyrd=debug,tower_http=debug".into()),
        )
        .with_target(false)
        .compact()
        .init();
}
