use laravel::{
    Error,
    console::{Console, command},
};
use uuid::Uuid;

use papyrd::{auth, domain::user::User};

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
    // Revoke browser sessions in the same update that replaces the password and Kosync key.
    let updated = User::query()
        .filter(User::id.eq(user.id))
        .update()
        .password_hash(password_hash)
        .kosync_userkey_hash(Some(kosync_userkey_hash))
        .session_version(Some(Uuid::new_v4()))
        .await?;
    if updated == 0 {
        return Err(Error::msg("User not found."));
    }

    console.info("Password reset and browser sessions invalidated.");
    Ok(())
}
