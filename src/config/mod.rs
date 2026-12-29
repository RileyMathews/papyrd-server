use std::{num::NonZeroU64, path::PathBuf, time::Duration};

use laravel::{
    config::{Config, Env, cors::Allowed, filesystems::LocalDisk},
    cookie::SameSite,
};

pub(crate) struct Papyrd {
    pub ingest_root: PathBuf,
    pub disable_signup_after_first_user: bool,
    pub invite_lifetime: Duration,
    pub trusted_proxies: Vec<String>,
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

    if env.get::<String>("SERVER_PORT").is_none() {
        config.server.port = 3000;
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
    let trusted_proxies = env
        .get::<String>("PAPYRD_TRUSTED_PROXIES")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|proxy| !proxy.is_empty())
        .map(str::to_owned)
        .collect();
    config
        .filesystems
        .add_disk("media", LocalDisk::new(media_root));
    config.set(Papyrd {
        ingest_root: config.app.base_path.join(ingest_root),
        disable_signup_after_first_user,
        invite_lifetime,
        trusted_proxies,
    });

    config.cors.paths = vec!["*".into()];
    config.cors.headers = Allowed::only(["accept", "authorization", "content-type"]);
    config.cors.methods =
        Allowed::only(["GET", "POST", "OPTIONS", "HEAD", "PUT", "PATCH", "DELETE"]);
}

#[cfg(test)]
mod tests;
