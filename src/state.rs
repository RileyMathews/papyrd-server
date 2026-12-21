use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use axum::extract::FromRef;
use axum_extra::extract::cookie::Key;

use crate::config::Config;

#[derive(Clone)]
pub struct AppState {
    inner: Arc<AppStateInner>,
}

struct AppStateInner {
    config: Config,
    media_root: PathBuf,
}

impl AppState {
    pub fn new(config: Config) -> std::io::Result<Self> {
        let media_root = config.storage_root.join("media");

        std::fs::create_dir_all(&media_root)?;

        Ok(Self {
            inner: Arc::new(AppStateInner { config, media_root }),
        })
    }

    pub fn session_key(&self) -> Key {
        self.inner.config.session_key.clone()
    }

    pub fn session_cookie_secure(&self) -> bool {
        self.inner.config.session_cookie_secure
    }

    pub fn disable_signup_after_first_user(&self) -> bool {
        self.inner.config.disable_signup_after_first_user
    }

    pub fn invite_expiration_seconds(&self) -> i64 {
        self.inner.config.invite_expiration_seconds
    }

    pub fn media_root(&self) -> &Path {
        self.inner.media_root.as_path()
    }

    pub fn media_root_path_buf(&self) -> PathBuf {
        self.inner.media_root.clone()
    }
}

impl FromRef<AppState> for Key {
    fn from_ref(input: &AppState) -> Self {
        input.session_key()
    }
}
