use laravel::{
    auth::Auth,
    prelude::*,
    validation::{Validate, ValidationError},
};

use crate::{
    actions::registrations::{self, Registration, SignupAvailability},
    auth,
    config::Papyrd,
    models::user::User,
};

use super::books;

#[laravel::input]
#[validate(anyone)]
pub struct RegistrationForm {
    #[validate(required.message("Username is required."))]
    username: Option<String>,
    #[validate(required.message("Password is required."))]
    password: Option<String>,
    invite: Option<String>,
}

#[laravel::query]
pub struct SignupQuery {
    invite: Option<String>,
}

pub async fn create(
    Query(query): Query<SignupQuery>,
    auth: Auth<User>,
) -> laravel::Result<Response> {
    if auth.user().await?.is_some() {
        return Ok(redirect!(books::home).status(303).into_response());
    }

    let invite_key = invite_key(query.invite.as_deref());
    let limit_signup = laravel::config()
        .section::<Papyrd>()
        .disable_signup_after_first_user;
    let availability = registrations::availability(limit_signup, invite_key).await?;
    Ok(signup_page(&availability, invite_key, "", None))
}

pub async fn store(auth: Auth<User>, request: Request) -> laravel::Result<Response> {
    if auth.user().await?.is_some() {
        return Ok(redirect!(books::home).status(303).into_response());
    }

    let form: RegistrationForm = request.parse()?;
    let invite_key = invite_key(form.invite.as_deref());
    let limit_signup = laravel::config()
        .section::<Papyrd>()
        .disable_signup_after_first_user;
    let availability = registrations::availability(limit_signup, invite_key).await?;
    if availability.signup_closed {
        return Ok(signup_page(&availability, invite_key, "", None));
    }

    let username = form.username.as_deref().unwrap_or_default().trim();
    let password = form.password.as_deref().unwrap_or_default().trim();
    match form.validate().await {
        Ok(()) => {}
        Err(ValidationError::Invalid(errors)) => {
            let message = errors
                .errors()
                .values()
                .flatten()
                .next()
                .map(String::as_str);
            return Ok(signup_page(&availability, invite_key, username, message));
        }
        Err(ValidationError::Failed(error)) => return Err(error),
    }
    let Some(normalized_username) = auth::normalize_username(username) else {
        return Ok(signup_page(
            &availability,
            invite_key,
            username,
            Some("Username is required."),
        ));
    };
    if let Some(error) = auth::password_validation_error(password) {
        return Ok(signup_page(
            &availability,
            invite_key,
            username,
            Some(error),
        ));
    }

    match registrations::register(
        username,
        &normalized_username,
        password,
        limit_signup,
        availability.initial_setup,
        invite_key.filter(|_| availability.invite_unlocked),
    )
    .await?
    {
        Registration::Created(user) => {
            auth.login(&user).await?;
            Ok(redirect!(books::home).status(303).into_response())
        }
        Registration::UsernameTaken => Ok(signup_page(
            &availability,
            invite_key,
            username,
            Some("That username is already taken."),
        )),
        Registration::Closed => Ok(signup_page(
            &SignupAvailability {
                signup_closed: true,
                initial_setup: false,
                invite_unlocked: false,
            },
            invite_key.filter(|_| availability.invite_unlocked),
            username,
            availability
                .invite_unlocked
                .then_some("This invite link is no longer available."),
        )),
    }
}

fn signup_page(
    availability: &SignupAvailability,
    invite_key: Option<&str>,
    username: &str,
    error: Option<&str>,
) -> Response {
    view(
        "pages.signup",
        data! {
            username, error, availability, invite_key,
            invalid_invite => availability.signup_closed && invite_key.is_some(),
        },
    )
    .with_status(if availability.signup_closed { 403 } else { 200 })
    .into_response()
}

fn invite_key(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}
