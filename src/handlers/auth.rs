use axum::{Form, extract::Query, http::StatusCode, response::Redirect};
use laravel::{
    container::Inject,
    db::{self, col, values},
    http::{IntoResponse, Response},
    model::create,
    view::{data, view},
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::{self, SessionJar},
    domain::user::User,
    error::AppError,
    permissions::Permission,
    repositories::{signup_invites, user_permissions},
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
    SessionJar(jar): SessionJar,
) -> Result<Response, AppError> {
    if auth::current_user(&jar).await?.is_some() {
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
    SessionJar(jar): SessionJar,
    Form(form): Form<AuthForm>,
) -> Result<Response, AppError> {
    if auth::current_user(&jar).await?.is_some() {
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
    let normalized_username = match auth::normalize_username(username) {
        Some(normalized_username) if !password.is_empty() => normalized_username,
        invalid => {
            let error = if invalid.is_none() {
                "Username is required."
            } else {
                "Password is required."
            };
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

    let password_hash = auth::hash_password(password)?;
    let kosync_userkey_hash = auth::hash_kosync_userkey(&auth::kosync_userkey(password))?;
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
                let claimed = signup_invites::open()
                    .filter(col("invite_key").eq(key))
                    .update(values! { used_at: db::raw!("now()"), used_by_user_id: user.id })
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
        Err(error) => return Err(error.into()),
    };
    let jar = auth::sign_in_jar(jar, created.id, state.session_cookie_secure());

    Ok(Response::from_http(
        axum::response::IntoResponse::into_response((jar, Redirect::to("/"))),
    ))
}

pub async fn signin_form(SessionJar(jar): SessionJar) -> Result<Response, AppError> {
    if auth::current_user(&jar).await?.is_some() {
        return Ok(Redirect::to("/").into_response());
    }

    Ok(view("pages.signin", data! { username => "", error => () }).into_response())
}

pub async fn signin(
    state: Inject<AppState>,
    SessionJar(jar): SessionJar,
    Form(form): Form<AuthForm>,
) -> Result<Response, AppError> {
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

    let Some(user) = User::query()
        .filter(User::normalized_username.eq(normalized_username))
        .first()
        .await?
    else {
        return Ok(view(
            "pages.signin",
            data! { username, error => "Invalid username or password." },
        )
        .into_response());
    };

    if !auth::verify_password(password, &user.password_hash)? {
        return Ok(view(
            "pages.signin",
            data! { username, error => "Invalid username or password." },
        )
        .into_response());
    }

    let jar = auth::sign_in_jar(jar, user.id, state.session_cookie_secure());
    Ok(Response::from_http(
        axum::response::IntoResponse::into_response((jar, Redirect::to("/"))),
    ))
}

pub async fn signout(state: Inject<AppState>, SessionJar(jar): SessionJar) -> Response {
    let jar = auth::sign_out_jar(jar, state.session_cookie_secure());
    Response::from_http(axum::response::IntoResponse::into_response((
        jar,
        Redirect::to("/signin"),
    )))
}

async fn signup_availability(
    state: &AppState,
    invite_key: Option<&str>,
) -> Result<SignupAvailability, AppError> {
    let has_users = User::query().exists().await?;
    let signup_limited = state.disable_signup_after_first_user() && has_users;
    let invite_unlocked = if signup_limited {
        match invite_key {
            Some(invite_key) => {
                signup_invites::open()
                    .filter(col("invite_key").eq(invite_key))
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
