use axum::{Form, extract::Query, http::StatusCode, response::Redirect};
use laravel::{
    auth::Auth,
    container::Inject,
    db::{self, values},
    http::{IntoResponse, Response},
    model::create,
    view::{data, view},
};
use serde::{Deserialize, Serialize};

use crate::{
    auth,
    models::{signup_invite::SignupInvite, user::User},
    permissions::Permission,
    repositories::user_permissions,
    state::AppState,
};

#[derive(Deserialize)]
pub struct AuthForm {
    username: String,
    password: String,
    #[serde(default)]
    invite: Option<String>,
}

#[derive(Deserialize)]
pub struct SignupQuery {
    invite: Option<String>,
}

#[derive(Serialize)]
struct SignupAvailability {
    signup_closed: bool,
    initial_setup: bool,
    invite_unlocked: bool,
}

pub async fn signup_form(
    state: Inject<AppState>,
    Query(query): Query<SignupQuery>,
    auth: Auth<User>,
) -> laravel::Result<Response> {
    if auth.user().await?.is_some() {
        return Ok(Redirect::to("/").into_response());
    }

    let invite_key = normalize_invite_key(query.invite.as_deref());
    let signup_availability = signup_availability(&state, invite_key.as_deref()).await?;
    let status = if signup_availability.signup_closed {
        StatusCode::FORBIDDEN
    } else {
        StatusCode::OK
    };

    Ok(view(
        "pages.signup",
        data! {
            username => "",
            error => (),
            invalid_invite => signup_availability.signup_closed && invite_key.is_some(),
            availability => signup_availability,
            invite_key,
        },
    )
    .with_status(status)
    .into_response())
}

pub async fn signup(
    state: Inject<AppState>,
    auth: Auth<User>,
    Form(form): Form<AuthForm>,
) -> laravel::Result<Response> {
    if auth.user().await?.is_some() {
        return Ok(Redirect::to("/").into_response());
    }

    let invite_key = normalize_invite_key(form.invite.as_deref());
    let signup_availability = signup_availability(&state, invite_key.as_deref()).await?;
    if signup_availability.signup_closed {
        return Ok(view(
            "pages.signup",
            data! {
                username => "",
                error => (),
                invalid_invite => invite_key.is_some(),
                availability => signup_availability,
                invite_key,
            },
        )
        .with_status(StatusCode::FORBIDDEN)
        .into_response());
    }

    let username = form.username.trim();
    let password = form.password.trim();
    let username_result = auth::normalize_username(username)
        .ok_or("Username is required.")
        .and_then(|normalized| {
            auth::password_validation_error(password).map_or(Ok(normalized), Err)
        });
    let normalized_username = match username_result {
        Ok(normalized) => normalized,
        Err(error) => {
            return Ok(view(
                "pages.signup",
                data! {
                    username, error, availability => signup_availability, invite_key, invalid_invite => false,
                },
            )
            .into_response());
        }
    };

    if User::query()
        .filter(User::normalized_username.eq(&normalized_username))
        .exists()
        .await?
    {
        return Ok(view(
            "pages.signup",
            data! {
                username,
                error => "That username is already taken.",
                availability => signup_availability,
                invite_key,
                invalid_invite => false,
            },
        )
        .into_response());
    }

    let (password_hash, kosync_userkey_hash) = auth::hash_credentials(password).await?;
    let mut transaction = db::begin().await?;
    let created_result = transaction
        .scope(async |transaction| {
            let initial_setup = if signup_availability.initial_setup {
                transaction
                    .query("lock table users in share row exclusive mode")
                    .statement()
                    .await?;
                !User::query().exists().await?
            } else {
                false
            };
            if signup_availability.initial_setup
                && !initial_setup
                && state.disable_signup_after_first_user()
            {
                return Ok(None);
            }

            let user = create!(User {
                username,
                normalized_username,
                password_hash,
                kosync_userkey_hash,
            })
            .await?;
            if initial_setup {
                user_permissions::grant_permissions(user.id, &Permission::ALL, user.id).await?;
            } else if let Some(key) = invite_key
                .as_deref()
                .filter(|_| signup_availability.invite_unlocked)
            {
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

    let created = match created_result {
        Ok(Some(created)) => {
            transaction.commit().await?;
            created
        }
        Ok(None) => {
            transaction.rollback().await?;
            return Ok(view(
                "pages.signup",
                data! {
                    username,
                    error => signup_availability
                        .invite_unlocked
                        .then_some("This invite link is no longer available."),
                    availability => SignupAvailability {
                        signup_closed: true, initial_setup: false, invite_unlocked: false,
                    },
                    invite_key,
                    invalid_invite => signup_availability.invite_unlocked,
                },
            )
            .with_status(StatusCode::FORBIDDEN)
            .into_response());
        }
        Err(error) if db::is_unique_violation(&error) => {
            transaction.rollback().await?;
            return Ok(view(
                "pages.signup",
                data! {
                    username,
                    error => "That username is already taken.",
                    availability => signup_availability,
                    invite_key,
                    invalid_invite => false,
                },
            )
            .into_response());
        }
        Err(error) => return Err(error),
    };
    auth.login(&created).await?;
    Ok(Redirect::to("/").into_response())
}

pub async fn signin_form(auth: Auth<User>) -> laravel::Result<Response> {
    if auth.user().await?.is_some() {
        return Ok(Redirect::to("/").into_response());
    }

    Ok(view("pages.signin", data! { username => "", error => () }).into_response())
}

pub async fn signin(auth: Auth<User>, Form(form): Form<AuthForm>) -> laravel::Result<Response> {
    let username = form.username.trim();
    let password = form.password.trim();
    let Some(normalized_username) = auth::normalize_username(username) else {
        return Ok(view(
            "pages.signin",
            data! { username, error => "Enter your username." },
        )
        .into_response());
    };

    if password.is_empty() {
        return Ok(view(
            "pages.signin",
            data! { username, error => "Enter your password." },
        )
        .into_response());
    }

    let Some(user) = auth::password_auth_user(&normalized_username, password).await? else {
        return Ok(view(
            "pages.signin",
            data! { username, error => "Invalid username or password." },
        )
        .into_response());
    };

    auth.login(&user).await?;
    Ok(Redirect::to("/").into_response())
}

pub async fn signout(auth: Auth<User>) -> laravel::Result<Response> {
    auth.logout_current_device().await?;
    Ok(Redirect::to("/signin").into_response())
}

async fn signup_availability(
    state: &AppState,
    invite_key: Option<&str>,
) -> laravel::Result<SignupAvailability> {
    let has_users = User::query().exists().await?;
    let signup_limited = state.disable_signup_after_first_user() && has_users;
    let invite_unlocked = if signup_limited {
        match invite_key {
            Some(invite_key) => {
                SignupInvite::query()
                    .filter(SignupInvite::open() & SignupInvite::invite_key.eq(invite_key))
                    .exists()
                    .await?
            }
            None => false,
        }
    } else {
        false
    };

    Ok(SignupAvailability {
        signup_closed: signup_limited && !invite_unlocked,
        initial_setup: !has_users,
        invite_unlocked,
    })
}

fn normalize_invite_key(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}
