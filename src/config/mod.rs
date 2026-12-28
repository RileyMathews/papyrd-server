use std::{net::SocketAddr, num::NonZeroU64, path::PathBuf, time::Duration};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use laravel::{
    config::{Config, Env, cors::Allowed, filesystems::LocalDisk},
    cookie::SameSite,
};
use sha2::{Digest, Sha256};

pub(crate) struct Papyrd {
    pub media_root: PathBuf,
    pub ingest_root: PathBuf,
    pub disable_signup_after_first_user: bool,
    pub invite_lifetime: Duration,
}

pub(crate) fn configure(config: &mut Config, env: &Env) {
    env.require::<String>("DATABASE_URL");
    let max_connections = env.get("DB_MAX_CONNECTIONS").unwrap_or(5);
    if let Some(connection) = config
        .database
        .connections
        .get_mut(&config.database.default)
    {
        connection.max_connections = max_connections;
    }

    let use_legacy_host = env.get::<String>("SERVER_HOST").is_none();
    let use_legacy_port = env.get::<String>("SERVER_PORT").is_none();
    let legacy_address = if use_legacy_host || use_legacy_port {
        env.get::<SocketAddr>("PAPYRD_BIND_ADDRESS")
    } else {
        None
    };
    if use_legacy_host && let Some(address) = legacy_address {
        config.server.host = address.ip().to_string();
    }
    if use_legacy_port {
        config.server.port = legacy_address.map_or(3000, |address| address.port());
    }

    if config.app.key.is_none()
        && let Some(secret) = env.get::<String>("PAPYRD_SESSION_SECRET")
    {
        let digest = Sha256::digest(secret.as_bytes());
        let key = STANDARD.encode(&digest[..config.app.cipher.key_size()]);
        config.app.key = Some(format!("base64:{key}"));
    }
    config.session.cookie = "papyrd_session".into();
    config.session.expire_on_close = true;
    config.session.http_only = true;
    config.session.same_site = SameSite::Strict;
    config.session.secure = Some(
        env.get::<String>("PAPYRD_LOCAL_DEV").as_deref()
            != Some("enable-unsafe-development-environment"),
    );

    let storage_root = env
        .get::<PathBuf>("PAPYRD_STORAGE_ROOT")
        .unwrap_or_else(|| PathBuf::from("storage"));
    let media_root = storage_root.join("media");
    let ingest_root = env
        .get::<PathBuf>("PAPYRD_INGEST_ROOT")
        .unwrap_or_else(|| storage_root.join("ingest"));
    let disable_signup_after_first_user = env
        .get("PAPYRD_DISABLE_SIGNUP_AFTER_FIRST_USER")
        .unwrap_or(true);
    let invite_lifetime = Duration::from_secs(
        env.get::<NonZeroU64>("PAPYRD_INVITE_EXPIRATION_SECONDS")
            .map_or(86_400, NonZeroU64::get),
    );
    config
        .filesystems
        .add_disk("media", LocalDisk::new(media_root.clone()));
    config.set(Papyrd {
        media_root: config.app.base_path.join(media_root),
        ingest_root: config.app.base_path.join(ingest_root),
        disable_signup_after_first_user,
        invite_lifetime,
    });

    config.cors.paths = vec!["*".into()];
    config.cors.headers = Allowed::only(["accept", "authorization", "content-type"]);
    config.cors.methods =
        Allowed::only(["GET", "POST", "OPTIONS", "HEAD", "PUT", "PATCH", "DELETE"]);
}

#[cfg(test)]
mod tests;
