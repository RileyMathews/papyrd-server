use crate::{auth, models::user::User};
use laravel::{
    Error,
    console::{Console, command},
};

pub(crate) mod ingest;

#[command("user:reset-password")]
pub async fn reset_password(console: &mut Console, username: String) -> laravel::Result<()> {
    let username =
        auth::normalize_username(&username).ok_or_else(|| Error::msg("Username is required."))?;
    let user = User::query()
        .filter(User::normalized_username.eq(username))
        .first()
        .await?
        .ok_or_else(|| Error::msg("User not found."))?;

    let password = console
        .password("New password")
        .required(true)
        .validate(|password| auth::password_validation_error(password.trim()).map_or(Ok(()), Err))
        .await?;
    let confirmation = console
        .password("Confirm new password")
        .required(true)
        .await?;
    if password != confirmation {
        return Err(Error::msg("Passwords do not match."));
    }

    let (password_hash, kosync_userkey_hash) = auth::hash_credentials(password.trim()).await?;
    let updated = User::query()
        .filter(User::id.eq(user.id))
        .update()
        .password_hash(password_hash)
        .kosync_userkey_hash(Some(kosync_userkey_hash))
        .await?;
    if updated == 0 {
        return Err(Error::msg("User not found."));
    }

    console.info("Password reset and browser sessions invalidated.");
    Ok(())
}
