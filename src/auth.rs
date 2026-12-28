use base64::{Engine as _, engine::general_purpose::STANDARD};
use laravel::{auth::UserProvider, hash, http::HeaderValue};
use uuid::Uuid;

use crate::models::user::User;

pub struct BrowserUsers;

impl UserProvider for BrowserUsers {
    type User = User;

    async fn find(&self, id: &Uuid) -> laravel::Result<Option<User>> {
        User::find(*id).await
    }

    async fn find_for_login(&self, _: &str) -> laravel::Result<Option<User>> {
        Err(laravel::Error::msg(
            "Use Papyrd's credential verification to sign in.",
        ))
    }

    async fn update_password(&self, _: &User, _: &hash::PasswordHash) -> laravel::Result<()> {
        Err(laravel::Error::msg("Use Papyrd's password reset command."))
    }

    async fn update_remember_token(&self, _: &User, _: &str) -> laravel::Result<()> {
        Err(laravel::Error::msg("Persistent sign-in is not supported."))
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

pub async fn hash_credentials(password: &str) -> laravel::Result<(hash::PasswordHash, String)> {
    let password_hash = hash::make(password).await?;
    let userkey_hash = hash::make(kosync_userkey(password)).await?.into_string();
    Ok((password_hash, userkey_hash))
}

pub fn kosync_userkey(password: &str) -> String {
    format!("{:x}", md5::compute(password))
}

pub async fn password_auth_user(
    normalized_username: &str,
    password: &str,
) -> laravel::Result<Option<User>> {
    // Bcrypt verification truncates long inputs, so enforce the password rules first.
    if password_validation_error(password).is_some() {
        return Ok(None);
    }
    let Some(user) = User::query()
        .filter(User::normalized_username.eq(normalized_username))
        .first()
        .await?
    else {
        return Ok(None);
    };
    Ok(hash::check(password, &user.password_hash)
        .await
        .then_some(user))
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

    let Some(user) = User::query()
        .filter(User::normalized_username.eq(&normalized_username))
        .first()
        .await?
    else {
        return Ok(None);
    };
    let Some(userkey_hash) = user.kosync_userkey_hash.as_deref() else {
        return Ok(None);
    };
    Ok(hash::check(userkey, userkey_hash).await.then_some(user))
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
