use axum::{Form, response::Redirect};
use laravel::{
    auth::Auth,
    http::{IntoResponse, Response},
    view::{data, view},
};
use serde::Deserialize;

use crate::{auth, models::user::User};

#[derive(Deserialize)]
pub struct LoginForm {
    username: String,
    password: String,
}

#[laravel::auth::page(login)]
pub async fn create(auth: Auth<User>) -> laravel::Result<Response> {
    if auth.user().await?.is_some() {
        return Ok(Redirect::to("/").into_response());
    }

    Ok(view("pages.signin", data! { username => "", error => () }).into_response())
}

pub async fn store(auth: Auth<User>, Form(form): Form<LoginForm>) -> laravel::Result<Response> {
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

pub async fn destroy(auth: Auth<User>) -> laravel::Result<Redirect> {
    auth.logout_current_device().await?;
    Ok(Redirect::to("/login"))
}
