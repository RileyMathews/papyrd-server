use argon2::{
    Argon2,
    password_hash::{PasswordVerifier, phc::PasswordHash},
};
use axum::{
    extract::FromRequestParts,
    http::{HeaderValue, request::Parts},
};
use axum_extra::extract::cookie::{Cookie, PrivateCookieJar, SameSite};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use laravel::{ErrorContext, hash};
use uuid::Uuid;

use crate::{domain::user::User, state::AppState};

const SESSION_COOKIE_NAME: &str = "papyrd_session";

pub struct SessionJar(pub PrivateCookieJar);

impl<S: Send + Sync> FromRequestParts<S> for SessionJar {
    type Rejection = laravel::Error;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> laravel::Result<Self> {
        let app = laravel::container::Inject::<AppState>::from_request_parts(parts, state).await?;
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

pub fn password_validation_error(password: &str) -> Option<&'static str> {
    if password.is_empty() {
        Some("Password is required.")
    } else if password.len() > hash::MAX_PASSWORD_BYTES {
        Some("Password must be at most 72 bytes.")
    } else if password.contains('\0') {
        Some("Password must not contain a null character.")
    } else {
        None
    }
}

pub async fn hash_credentials(password: &str) -> laravel::Result<(String, String)> {
    let password_hash = hash::make(password).await?.into_string();
    let userkey_hash = hash::make(kosync_userkey(password)).await?.into_string();
    Ok((password_hash, userkey_hash))
}

async fn verify_credential(credential: &str, stored_hash: &str) -> laravel::Result<bool> {
    if !stored_hash.starts_with("$argon2") {
        // Laravel's bcrypt check truncates long inputs. Reject them before verification.
        return Ok(password_validation_error(credential).is_none()
            && hash::check(credential, stored_hash).await);
    }

    let credential = credential.to_owned();
    let stored_hash = stored_hash.to_owned();
    tokio::task::spawn_blocking(move || {
        let parsed_hash =
            PasswordHash::new(&stored_hash).context("failed to parse password hash")?;
        Ok(Argon2::default()
            .verify_password(credential.as_bytes(), &parsed_hash)
            .is_ok())
    })
    .await?
}

pub fn kosync_userkey(password: &str) -> String {
    format!("{:x}", md5::compute(password))
}

pub fn sign_in_jar(jar: PrivateCookieJar, user: &User, secure: bool) -> PrivateCookieJar {
    // Pre-migration cookies contain only the user ID. A reset adds a version and retires them.
    let session = match user.session_version {
        Some(version) => format!("{}:{version}", user.id),
        None => user.id.to_string(),
    };
    jar.add(
        Cookie::build((SESSION_COOKIE_NAME, session))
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

pub async fn current_user(jar: &PrivateCookieJar) -> laravel::Result<Option<User>> {
    let Some(cookie) = jar.get(SESSION_COOKIE_NAME) else {
        return Ok(None);
    };

    let (user_id, version) = match cookie.value().split_once(':') {
        Some((user_id, version)) => {
            let Ok(version) = Uuid::parse_str(version) else {
                return Ok(None);
            };
            (user_id, Some(version))
        }
        None => (cookie.value(), None),
    };
    let Ok(user_id) = Uuid::parse_str(user_id) else {
        return Ok(None);
    };

    Ok(User::find(user_id)
        .await?
        .filter(|user| user.session_version == version))
}

pub async fn password_auth_user(
    normalized_username: &str,
    password: &str,
) -> laravel::Result<Option<User>> {
    loop {
        let Some(mut user) = User::query()
            .filter(User::normalized_username.eq(normalized_username))
            .first()
            .await?
        else {
            return Ok(None);
        };
        if !verify_credential(password, &user.password_hash).await? {
            return Ok(None);
        }
        // Old accounts with passwords bcrypt can't represent keep working until an operator resets them.
        if !user.password_hash.starts_with("$argon2")
            || password_validation_error(password).is_some()
        {
            return Ok(Some(user));
        }

        let (password_hash, kosync_userkey_hash) = hash_credentials(password).await?;
        // Update only the hash we verified. Retry authentication if another request reset or migrated it.
        let updated = User::query()
            .filter(User::id.eq(user.id) & User::password_hash.eq(&user.password_hash))
            .update()
            .password_hash(&password_hash)
            .kosync_userkey_hash(Some(kosync_userkey_hash.as_str()))
            .await?;
        if updated != 0 {
            user.password_hash = password_hash;
            user.kosync_userkey_hash = Some(kosync_userkey_hash);
            return Ok(Some(user));
        }
    }
}

pub async fn basic_auth_user(authorization: Option<&HeaderValue>) -> laravel::Result<Option<User>> {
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

    password_auth_user(&normalized_username, password).await
}

pub async fn kosync_auth_user(
    username_header: Option<&HeaderValue>,
    userkey_header: Option<&HeaderValue>,
) -> laravel::Result<Option<User>> {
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

    loop {
        let Some(mut user) = User::query()
            .filter(User::normalized_username.eq(&normalized_username))
            .first()
            .await?
        else {
            return Ok(None);
        };
        let Some(userkey_hash) = user.kosync_userkey_hash.as_deref() else {
            return Ok(None);
        };
        if !verify_credential(userkey, userkey_hash).await? {
            return Ok(None);
        }
        if !userkey_hash.starts_with("$argon2") {
            return Ok(Some(user));
        }

        // Kosync provides only its own key, so it can migrate that hash but not the account password.
        let kosync_userkey_hash = hash::make(userkey).await?.into_string();
        // If a reset or another migration changed the key, verify against the new hash before accepting it.
        let updated = User::query()
            .filter(User::id.eq(user.id) & User::kosync_userkey_hash.eq(userkey_hash))
            .update()
            .kosync_userkey_hash(Some(kosync_userkey_hash.as_str()))
            .await?;
        if updated != 0 {
            user.kosync_userkey_hash = Some(kosync_userkey_hash);
            return Ok(Some(user));
        }
    }
}

fn header_value_str(value: Option<&HeaderValue>) -> Option<&str> {
    value.and_then(|value| value.to_str().ok())
}

fn looks_like_kosync_userkey(value: &str) -> bool {
    value.len() == 32 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::kosync_userkey;

    #[test]
    fn kosync_userkey_matches_md5_hex() {
        assert_eq!(
            kosync_userkey("password"),
            "5f4dcc3b5aa765d61d8327deb882cf99"
        );
    }
}
