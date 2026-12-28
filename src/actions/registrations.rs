use laravel::{
    db::{self, values},
    model::create,
};
use serde::Serialize;

use crate::{
    auth,
    models::{signup_invite::SignupInvite, user::User},
    permissions::Permission,
    repositories::user_permissions,
};

#[derive(Serialize)]
pub(crate) struct SignupAvailability {
    pub signup_closed: bool,
    pub initial_setup: bool,
    pub invite_unlocked: bool,
}

pub(crate) enum Registration {
    Created(User),
    Closed,
    UsernameTaken,
}

pub(crate) async fn availability(
    limit_signup: bool,
    invite_key: Option<&str>,
) -> laravel::Result<SignupAvailability> {
    let has_users = User::query().exists().await?;
    let signup_limited = limit_signup && has_users;
    let invite_unlocked = if let Some(key) = invite_key.filter(|_| signup_limited) {
        SignupInvite::query()
            .filter(SignupInvite::open() & SignupInvite::invite_key.eq(key))
            .exists()
            .await?
    } else {
        false
    };

    Ok(SignupAvailability {
        signup_closed: signup_limited && !invite_unlocked,
        initial_setup: !has_users,
        invite_unlocked,
    })
}

pub(crate) async fn register(
    username: &str,
    normalized_username: &str,
    password: &str,
    limit_signup: bool,
    initial_setup: bool,
    invite_key: Option<&str>,
) -> laravel::Result<Registration> {
    if User::query()
        .filter(User::normalized_username.eq(normalized_username))
        .exists()
        .await?
    {
        return Ok(Registration::UsernameTaken);
    }

    let (password_hash, kosync_userkey_hash) = auth::hash_credentials(password).await?;
    let mut transaction = db::begin().await?;
    let created = transaction
        .scope(async |transaction| {
            let first_user = if initial_setup {
                // Serialize first-user registration so only one account gets the initial permissions.
                transaction
                    .query("lock table users in share row exclusive mode")
                    .statement()
                    .await?;
                !User::query().exists().await?
            } else {
                false
            };
            if initial_setup && !first_user && limit_signup {
                return Ok(None);
            }

            let user = create!(User {
                username,
                normalized_username,
                password_hash,
                kosync_userkey_hash,
            })
            .await?;
            if first_user {
                user_permissions::grant_permissions(user.id, &Permission::ALL, user.id).await?;
            } else if let Some(key) = invite_key {
                let claimed = SignupInvite::query()
                    .filter(SignupInvite::open() & SignupInvite::invite_key.eq(key))
                    .update_values(values! { used_at: db::raw!("now()"), used_by_user_id: user.id })
                    .await?;
                if claimed == 0 {
                    return Ok(None);
                }
            }
            Ok(Some(user))
        })
        .await;

    match created {
        Ok(Some(user)) => {
            transaction.commit().await?;
            Ok(Registration::Created(user))
        }
        Ok(None) => {
            transaction.rollback().await?;
            Ok(Registration::Closed)
        }
        Err(error) if db::is_unique_violation(&error) => {
            transaction.rollback().await?;
            Ok(Registration::UsernameTaken)
        }
        Err(error) => Err(error),
    }
}
