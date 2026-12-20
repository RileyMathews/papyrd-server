use askama::Template;
use axum::{
    Form,
    extract::Query,
    response::{Html, Redirect},
};
use laravel::{
    container::Inject,
    db::{self, col, values},
    http::{IntoResponse, Response, StatusCode},
    model::create,
};
use serde::Deserialize;

use crate::{
    auth::{self, SessionJar},
    error::AppError,
    models::{signup_invite::SignupInvite, user::User},
    permissions::{Permission, PermissionSet},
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

#[derive(Template)]
#[template(path = "pages/signup.html")]
struct SignupTemplate<'a> {
    username: &'a str,
    error: Option<&'a str>,
    signup_closed: bool,
    initial_setup: bool,
    invite_key: Option<&'a str>,
    invite_unlocked: bool,
    invalid_invite: bool,
}

struct SignupAvailability {
    signup_closed: bool,
    initial_setup: bool,
    invite_unlocked: bool,
}

#[derive(Template)]
#[template(path = "pages/signin.html")]
struct SigninTemplate<'a> {
    username: &'a str,
    error: Option<&'a str>,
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

    let html = SignupTemplate {
        username: "",
        error: None,
        signup_closed: signup_availability.signup_closed,
        initial_setup: signup_availability.initial_setup,
        invite_key: invite_key.as_deref(),
        invite_unlocked: signup_availability.invite_unlocked,
        invalid_invite: signup_availability.signup_closed && invite_key.is_some(),
    }
    .render()?;

    Ok((status, Html(html)).into_response())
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
        let html = SignupTemplate {
            username: "",
            error: None,
            signup_closed: true,
            initial_setup: signup_availability.initial_setup,
            invite_key: invite_key.as_deref(),
            invite_unlocked: false,
            invalid_invite: invite_key.is_some(),
        }
        .render()?;

        return Ok((StatusCode::FORBIDDEN, Html(html)).into_response());
    }

    let username = form.username.trim();
    let password = form.password.trim();
    let Some(normalized_username) = auth::normalize_username(username) else {
        let html = SignupTemplate {
            username,
            error: Some("Username is required."),
            signup_closed: false,
            initial_setup: signup_availability.initial_setup,
            invite_key: invite_key.as_deref(),
            invite_unlocked: signup_availability.invite_unlocked,
            invalid_invite: false,
        }
        .render()?;

        return Ok(Html(html).into_response());
    };

    if password.is_empty() {
        let html = SignupTemplate {
            username,
            error: Some("Password is required."),
            signup_closed: false,
            initial_setup: signup_availability.initial_setup,
            invite_key: invite_key.as_deref(),
            invite_unlocked: signup_availability.invite_unlocked,
            invalid_invite: false,
        }
        .render()?;

        return Ok(Html(html).into_response());
    }

    if User::query()
        .filter(User::normalized_username.eq(&normalized_username))
        .exists()
        .await?
    {
        let html = SignupTemplate {
            username,
            error: Some("That username is already taken."),
            signup_closed: false,
            initial_setup: signup_availability.initial_setup,
            invite_key: invite_key.as_deref(),
            invite_unlocked: signup_availability.invite_unlocked,
            invalid_invite: false,
        }
        .render()?;

        return Ok(Html(html).into_response());
    }

    let password_hash = auth::hash_password(password)?;
    let kosync_userkey_hash = auth::hash_kosync_userkey(&auth::kosync_userkey(password))?;
    let mut tx = db::begin().await?;
    let created_result = tx
        .scope(async |tx| {
            let initial_setup = if signup_availability.initial_setup {
                // Serialize first-user setup so two simultaneous signups can't both gain admin access.
                tx.query("lock table users in share row exclusive mode")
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
                kosync_userkey_hash
            })
            .await?;
            let user_id = user.id;
            if initial_setup {
                PermissionSet::grant(user_id, &Permission::ALL, user_id).await?;
            } else if let Some(key) = invite_key
                .as_deref()
                .filter(|_| signup_availability.invite_unlocked)
            {
                let affected = SignupInvite::open()
                    .filter(col("invite_key").eq(key))
                    .update(values! { used_at: db::raw!("now()"), used_by_user_id: user_id })
                    .await?;
                if affected == 0 {
                    return Ok(None);
                }
            }
            Ok(Some(user))
        })
        .await;

    let created = match created_result {
        Ok(Some(created)) => {
            tx.commit().await?;
            created
        }
        Ok(None) => {
            tx.rollback().await?;
            let html = SignupTemplate {
                username,
                error: signup_availability
                    .invite_unlocked
                    .then_some("This invite link is no longer available."),
                signup_closed: true,
                initial_setup: false,
                invite_key: invite_key.as_deref(),
                invite_unlocked: false,
                invalid_invite: signup_availability.invite_unlocked,
            }
            .render()?;

            return Ok((StatusCode::FORBIDDEN, Html(html)).into_response());
        }
        Err(error) if db::is_unique_violation(&error) => {
            tx.rollback().await?;
            let html = SignupTemplate {
                username,
                error: Some("That username is already taken."),
                signup_closed: false,
                initial_setup: signup_availability.initial_setup,
                invite_key: invite_key.as_deref(),
                invite_unlocked: signup_availability.invite_unlocked,
                invalid_invite: false,
            }
            .render()?;

            return Ok(Html(html).into_response());
        }
        Err(error) => return Err(error.into()),
    };
    let jar = auth::sign_in_jar(jar, created.id, state.session_cookie_secure());

    Ok((jar, Redirect::to("/")).into_response())
}

pub async fn signin_form(SessionJar(jar): SessionJar) -> Result<Response, AppError> {
    if auth::current_user(&jar).await?.is_some() {
        return Ok(Redirect::to("/").into_response());
    }

    let html = SigninTemplate {
        username: "",
        error: None,
    }
    .render()?;

    Ok(Html(html).into_response())
}

pub async fn signin(
    state: Inject<AppState>,
    SessionJar(jar): SessionJar,
    Form(form): Form<AuthForm>,
) -> Result<Response, AppError> {
    let username = form.username.trim();
    let password = form.password.trim();
    let Some(normalized_username) = auth::normalize_username(username) else {
        let html = SigninTemplate {
            username,
            error: Some("Enter your username."),
        }
        .render()?;

        return Ok(Html(html).into_response());
    };

    if password.is_empty() {
        let html = SigninTemplate {
            username,
            error: Some("Enter your password."),
        }
        .render()?;

        return Ok(Html(html).into_response());
    }

    let Some(user) = User::query()
        .filter(User::normalized_username.eq(normalized_username))
        .first()
        .await?
    else {
        let html = SigninTemplate {
            username,
            error: Some("Invalid username or password."),
        }
        .render()?;

        return Ok(Html(html).into_response());
    };

    if !auth::verify_password(password, &user.password_hash).await? {
        let html = SigninTemplate {
            username,
            error: Some("Invalid username or password."),
        }
        .render()?;

        return Ok(Html(html).into_response());
    }

    let jar = auth::sign_in_jar(jar, user.id, state.session_cookie_secure());
    Ok((jar, Redirect::to("/")).into_response())
}

pub async fn signout(state: Inject<AppState>, SessionJar(jar): SessionJar) -> impl IntoResponse {
    let jar = auth::sign_out_jar(jar, state.session_cookie_secure());
    (jar, Redirect::to("/signin"))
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
                SignupInvite::open()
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
