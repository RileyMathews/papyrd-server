use std::path::{Path, PathBuf};

use axum_extra::extract::cookie::Key;

use crate::config::Config;

pub struct AppState {
    config: Config,
    media_root: PathBuf,
}

impl AppState {
    pub fn new(config: Config) -> std::io::Result<Self> {
        let media_root = config.storage_root.join("media");

        std::fs::create_dir_all(&media_root)?;

        Ok(Self { config, media_root })
    }

    pub fn session_key(&self) -> Key {
        self.config.session_key.clone()
    }

    pub fn session_cookie_secure(&self) -> bool {
        self.config.session_cookie_secure
    }

    pub fn disable_signup_after_first_user(&self) -> bool {
        self.config.disable_signup_after_first_user
    }

    pub fn invite_expiration_seconds(&self) -> i64 {
        self.config.invite_expiration_seconds
    }

    pub fn media_root(&self) -> &Path {
        self.media_root.as_path()
    }
}
