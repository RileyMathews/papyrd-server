use askama::Template;
use axum::{
    response::{Html, IntoResponse, Redirect, Response},
};
use crate::{auth::{self, SessionJar}, error::AppError};

#[derive(Template)]
#[template(path = "pages/home.html")]
struct HomeTemplate<'a> {
    username: &'a str,
}

pub async fn index(SessionJar(jar): SessionJar) -> Result<Response, AppError> {
    let Some(user) = auth::current_user(&jar).await? else {
        return Ok(Redirect::to("/signin").into_response());
    };

    let html = HomeTemplate {
        username: &user.username,
    }
    .render()?;
    Ok(Html(html).into_response())
}
