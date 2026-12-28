use laravel::{auth::RequestGuard, http::header, prelude::*};

use crate::{auth, models::user::User};

use super::handlers::{kosync, sessions};

pub(crate) struct OpdsBasicAuth;

impl RequestGuard for OpdsBasicAuth {
    type User = User;

    async fn user(&self, request: &mut Request) -> laravel::Result<Option<User>> {
        match auth::basic_auth_user(request.headers().get(header::AUTHORIZATION)).await? {
            Some(user) => Ok(Some(user)),
            None => Err(laravel::abort(StatusCode::UNAUTHORIZED)
                .with_header(header::WWW_AUTHENTICATE, "Basic realm=\"Papyrd\"")),
        }
    }
}

pub(crate) struct KosyncAuth;

impl RequestGuard for KosyncAuth {
    type User = User;

    async fn user(&self, request: &mut Request) -> laravel::Result<Option<User>> {
        match auth::kosync_auth_user(
            request.headers().get("x-auth-user"),
            request.headers().get("x-auth-key"),
        )
        .await?
        {
            Some(user) => Ok(Some(user)),
            None => Err(GuardError::KosyncUnauthorized.into()),
        }
    }
}

pub(crate) struct MediaAuth;

impl RequestGuard for MediaAuth {
    type User = User;

    async fn user(&self, request: &mut Request) -> laravel::Result<Option<User>> {
        // Laravel's `or_session` checks the session after the request guard.
        if let Some(user) = request.user::<User>().await? {
            return Ok(Some(user));
        }

        match auth::basic_auth_user(request.headers().get(header::AUTHORIZATION)).await? {
            Some(user) => Ok(Some(user)),
            None => Err(GuardError::MediaLoginRequired.into()),
        }
    }
}

#[derive(Debug, thiserror::Error, laravel::errors::Status)]
pub(crate) enum GuardError {
    #[error("Unauthorized")]
    #[status(401)]
    KosyncUnauthorized,
    #[error("Sign in to access this file")]
    #[status(303)]
    MediaLoginRequired,
}

impl GuardError {
    pub(crate) fn response(&self) -> Response {
        match self {
            Self::KosyncUnauthorized => kosync::unauthorized_response(),
            Self::MediaLoginRequired => redirect!(sessions::create).status(303).into_response(),
        }
    }
}
