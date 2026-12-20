use argon2::{
    Argon2,
    password_hash::{PasswordHasher, PasswordVerifier, phc::PasswordHash},
};
use axum::{extract::FromRequestParts, http::request::Parts};
use axum_extra::extract::cookie::{Cookie, PrivateCookieJar, SameSite};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use laravel::{container::Inject, hash, http::HeaderValue};
use uuid::Uuid;

use crate::{error::AppError, models::user::User, state::AppState};

const SESSION_COOKIE_NAME: &str = "papyrd_session";

/// Read the existing Papyrd cookie using the key registered for this application.
pub struct SessionJar(pub PrivateCookieJar);

impl<S: Send + Sync> FromRequestParts<S> for SessionJar {
    type Rejection = laravel::Error;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> laravel::Result<Self> {
        let app = Inject::<AppState>::from_request_parts(parts, state).await?;
        Ok(Self(PrivateCookieJar::from_headers(
            &parts.headers,
            app.session_key(),
        )))
    }
}

pub fn normalize_username(input: &str) -> Option<String> {
    let trimmed = input.trim();

    if trimmed.is_empty() {
        return None;
    }

    Some(trimmed.to_lowercase())
}

pub fn hash_password(password: &str) -> Result<String, AppError> {
    // Keep writing Argon2 until deployments can read both formats.
    Argon2::default()
        .hash_password(password.as_bytes())
        .map(|hash| hash.to_string())
        .map_err(|_| AppError::PasswordHash)
}

pub async fn verify_password(password: &str, password_hash: &str) -> Result<bool, AppError> {
    if matches!(password_hash.get(..4), Some("$2a$" | "$2b$" | "$2y$")) {
        // Laravel follows bcrypt's truncation rule; never authenticate a longer input by its prefix.
        return Ok(password.len() <= hash::MAX_PASSWORD_BYTES
            && hash::check(password, password_hash).await);
    }

    let parsed_hash = PasswordHash::new(password_hash).map_err(|_| AppError::PasswordHash)?;

    Ok(Argon2::default()
        .verify_password(password.as_bytes(), &parsed_hash)
        .is_ok())
}

pub fn kosync_userkey(password: &str) -> String {
    format!("{:x}", md5::compute(password))
}

pub fn hash_kosync_userkey(userkey: &str) -> Result<String, AppError> {
    hash_password(userkey)
}

pub fn sign_in_jar(jar: PrivateCookieJar, user_id: Uuid, secure: bool) -> PrivateCookieJar {
    jar.add(
        Cookie::build((SESSION_COOKIE_NAME, user_id.to_string()))
            .path("/")
            .http_only(true)
            .same_site(SameSite::Strict)
            .secure(secure),
    )
}

pub fn sign_out_jar(jar: PrivateCookieJar, secure: bool) -> PrivateCookieJar {
    jar.remove(
        Cookie::build((SESSION_COOKIE_NAME, ""))
            .path("/")
            .http_only(true)
            .same_site(SameSite::Strict)
            .secure(secure),
    )
}

pub async fn current_user(jar: &PrivateCookieJar) -> Result<Option<User>, AppError> {
    let Some(cookie) = jar.get(SESSION_COOKIE_NAME) else {
        return Ok(None);
    };

    let Ok(user_id) = Uuid::parse_str(cookie.value()) else {
        return Ok(None);
    };

    Ok(User::find(user_id).await?)
}

pub async fn basic_auth_user(
    authorization: Option<&HeaderValue>,
) -> Result<Option<User>, AppError> {
    let Some(authorization) = authorization else {
        return Ok(None);
    };

    let Ok(authorization) = authorization.to_str() else {
        return Ok(None);
    };

    let Some(encoded) = authorization.strip_prefix("Basic ") else {
        return Ok(None);
    };

    let Ok(decoded) = STANDARD.decode(encoded) else {
        return Ok(None);
    };

    let Ok(credentials) = String::from_utf8(decoded) else {
        return Ok(None);
    };

    let Some((username, password)) = credentials.split_once(':') else {
        return Ok(None);
    };

    let Some(normalized_username) = normalize_username(username) else {
        return Ok(None);
    };

    let Some(user) = User::query()
        .filter(User::normalized_username.eq(normalized_username))
        .first()
        .await?
    else {
        return Ok(None);
    };

    if !verify_password(password, &user.password_hash).await? {
        return Ok(None);
    }

    Ok(Some(user))
}

pub async fn kosync_auth_user(
    username_header: Option<&HeaderValue>,
    userkey_header: Option<&HeaderValue>,
) -> Result<Option<User>, AppError> {
    let Some(username) = header_value_str(username_header) else {
        return Ok(None);
    };
    let Some(userkey) = header_value_str(userkey_header) else {
        return Ok(None);
    };
    let Some(normalized_username) = normalize_username(username) else {
        return Ok(None);
    };

    if !looks_like_kosync_userkey(userkey) {
        return Ok(None);
    }

    let Some(user) = User::query()
        .filter(User::normalized_username.eq(normalized_username))
        .first()
        .await?
    else {
        return Ok(None);
    };
    let Some(userkey_hash) = user.kosync_userkey_hash.as_deref() else {
        return Ok(None);
    };

    if !verify_password(userkey, userkey_hash).await? {
        return Ok(None);
    }

    Ok(Some(user))
}

fn header_value_str(value: Option<&HeaderValue>) -> Option<&str> {
    value.and_then(|value| value.to_str().ok())
}

fn looks_like_kosync_userkey(value: &str) -> bool {
    value.len() == 32 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::{hash_password, kosync_userkey, verify_password};

    #[test]
    fn kosync_userkey_matches_md5_hex() {
        assert_eq!(
            kosync_userkey("password"),
            "5f4dcc3b5aa765d61d8327deb882cf99"
        );
    }

    #[tokio::test]
    async fn argon2_still_verifies_passwords_longer_than_bcrypt_supports() {
        let password = "x".repeat(73);
        let hash = hash_password(&password).unwrap();
        assert!(verify_password(&password, &hash).await.unwrap());
        assert!(!verify_password(&password[..72], &hash).await.unwrap());
    }
}
