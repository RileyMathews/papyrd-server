use std::{path::Path, time::Duration};

use laravel::{config::Env, foundation::ApplicationBuilder};

use super::Papyrd;

fn app() -> ApplicationBuilder {
    crate::app::configure().replace_env(Env::from_iter([
        ("DATABASE_URL", "postgres://localhost/papyrd_unused"),
        ("APP_BASE_PATH", "/srv/papyrd"),
    ]))
}

#[test]
fn papyrd_keeps_its_deployment_defaults() {
    let app = app().create();
    let config = app.config();
    let settings = config.section::<Papyrd>();

    assert_eq!(config.server.host, "127.0.0.1");
    assert_eq!(config.server.port, 3000);
    assert_eq!(config.database.connections["postgres"].max_connections, 5);
    assert_eq!(settings.media_root, Path::new("/srv/papyrd/storage/media"));
    assert_eq!(
        settings.ingest_root,
        Path::new("/srv/papyrd/storage/ingest")
    );
    assert!(settings.disable_signup_after_first_user);
    assert_eq!(settings.invite_lifetime, Duration::from_secs(86_400));
    assert_eq!(config.session.cookie, "papyrd_session");
    assert!(config.session.expire_on_close);
    assert!(config.session.http_only);
    assert_eq!(config.session.same_site, laravel::cookie::SameSite::Strict);
    assert_eq!(config.session.secure, Some(true));
}

#[test]
fn laravel_overrides_apply_alongside_legacy_deployment_settings() {
    let app = app()
        .with_envs([
            ("PAPYRD_BIND_ADDRESS", "0.0.0.0:3000"),
            ("SERVER_PORT", "8080"),
            ("DB_MAX_CONNECTIONS", "8"),
            ("PAPYRD_STORAGE_ROOT", "/mnt/library"),
            ("PAPYRD_INGEST_ROOT", "drop"),
            ("PAPYRD_DISABLE_SIGNUP_AFTER_FIRST_USER", "false"),
            ("PAPYRD_INVITE_EXPIRATION_SECONDS", "3600"),
            ("PAPYRD_LOCAL_DEV", "enable-unsafe-development-environment"),
        ])
        .create();
    let config = app.config();
    let settings = config.section::<Papyrd>();

    assert_eq!(config.server.host, "0.0.0.0");
    assert_eq!(config.server.port, 8080);
    assert_eq!(config.database.connections["postgres"].max_connections, 8);
    assert_eq!(settings.media_root, Path::new("/mnt/library/media"));
    assert_eq!(settings.ingest_root, Path::new("/srv/papyrd/drop"));
    assert!(!settings.disable_signup_after_first_user);
    assert_eq!(settings.invite_lifetime, Duration::from_secs(3600));
    assert_eq!(config.session.secure, Some(false));
}

#[test]
fn legacy_session_secret_keeps_the_same_key_and_app_key_takes_precedence() {
    let legacy = app().with_env("PAPYRD_SESSION_SECRET", "test").create();
    let legacy_key = "base64:n4bQgYhMfWWaL+qgxVrQFaO/TxsrC4Is0V1sFbDwCgg=";
    assert_eq!(legacy.config().app.key.as_deref(), Some(legacy_key));

    let app_key = "base64:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";
    let app = app()
        .with_envs([("PAPYRD_SESSION_SECRET", "test"), ("APP_KEY", app_key)])
        .create();
    assert_eq!(app.config().app.key.as_deref(), Some(app_key));
}

#[test]
fn invalid_settings_are_reported_at_startup() {
    let error = crate::app::configure()
        .replace_env(Env::from_iter([
            ("PAPYRD_INVITE_EXPIRATION_SECONDS", "0"),
            ("PAPYRD_DISABLE_SIGNUP_AFTER_FIRST_USER", "sometimes"),
            ("PAPYRD_BIND_ADDRESS", "invalid"),
        ]))
        .try_create()
        .unwrap_err()
        .to_string();

    for variable in [
        "DATABASE_URL",
        "PAPYRD_BIND_ADDRESS",
        "PAPYRD_INVITE_EXPIRATION_SECONDS",
        "PAPYRD_DISABLE_SIGNUP_AFTER_FIRST_USER",
    ] {
        assert!(error.contains(variable), "{error}");
    }
}

#[tokio::test]
async fn media_disk_matches_the_ingest_path_with_a_relative_base_path() {
    let app = app().with_env("APP_BASE_PATH", "papyrd-test-base").create();
    app.scope(async || {
        let config = laravel::config();
        let media_root = &config.section::<Papyrd>().media_root;
        let disk = laravel::storage::disk("media").unwrap();
        assert_eq!(
            disk.path("").unwrap().as_deref(),
            Some(media_root.as_path())
        );
    })
    .await;
}
