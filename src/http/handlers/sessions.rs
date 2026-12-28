use laravel::{
    auth::Auth,
    prelude::*,
    validation::{InvalidInput, ValidationError},
};

use crate::{auth, models::user::User};

use super::books;

#[laravel::input]
#[validate(anyone, form = "login")]
pub struct LoginForm {
    #[validate(required.message("Enter your username."))]
    username: Option<String>,
    // Existing Argon2 accounts may still have passwords longer than bcrypt accepts.
    #[validate(required.message("Enter your password."))]
    password: Option<String>,
}

#[laravel::auth::page(login)]
pub async fn create(auth: Auth<User>) -> laravel::Result<Response> {
    if auth.user().await?.is_some() {
        return Ok(redirect!(books::home).status(303).into_response());
    }

    Ok(view("pages.signin", ()).into_response())
}

pub async fn store(auth: Auth<User>, request: Request) -> laravel::Result<Response> {
    let form = match request.validate::<LoginForm>().await {
        Ok(form) => form,
        Err(ValidationError::Invalid(errors)) => return Ok(signin_error(&request, errors)),
        Err(ValidationError::Failed(error)) => return Err(error),
    };

    let Some(normalized_username) = form.username.as_deref().and_then(auth::normalize_username)
    else {
        let errors = InvalidInput::new().with("username", "Enter your username.");
        return Ok(signin_error(&request, errors));
    };
    let password = form.password.as_deref().unwrap_or_default().trim();
    if password.is_empty() {
        let errors = InvalidInput::new().with("password", "Enter your password.");
        return Ok(signin_error(&request, errors));
    }
    let Some(user) = auth::password_auth_user(&normalized_username, password).await? else {
        let errors = InvalidInput::new().with("username", "Invalid username or password.");
        return Ok(signin_error(&request, errors));
    };

    auth.login(&user).await?;
    Ok(redirect!(books::home).status(303).into_response())
}

pub async fn destroy(auth: Auth<User>) -> laravel::Result<Redirect> {
    auth.logout_current_device().await?;
    Ok(redirect!(create).status(303))
}

fn signin_error(request: &Request, errors: InvalidInput) -> Response {
    view("pages.signin", ())
        .with_errors(errors.for_form("login"))
        .with_input(request)
        .into_response()
}
