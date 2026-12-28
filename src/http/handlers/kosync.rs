use laravel::{
    http::{HeaderMap, header},
    prelude::*,
    validation::{Validate, ValidationError},
};
use serde::Serialize;

use crate::{auth, domain::reading_progress::ReadingProgress, models::user::User};

const KOSYNC_MEDIA_TYPE: &str = "application/vnd.koreader.v1+json";
const KOSYNC_AUTH_USER_HEADER: &str = "x-auth-user";
const KOSYNC_AUTH_KEY_HEADER: &str = "x-auth-key";

const ERROR_UNAUTHORIZED_USER: u16 = 2001;
const ERROR_INVALID_FIELDS: u16 = 2003;
const ERROR_DOCUMENT_FIELD_MISSING: u16 = 2004;
const ERROR_USER_REGISTRATION_DISABLED: u16 = 2005;

#[laravel::input]
#[validate(anyone)]
pub struct UpdateProgressRequest {
    document: String,
    progress: String,
    #[validate(min_value(0), max_value(1))]
    percentage: f64,
    device: String,
    device_id: Option<String>,
}

#[derive(Serialize)]
struct AuthorizeResponse<'a> {
    authorized: &'a str,
}

#[derive(Serialize)]
struct HealthcheckResponse<'a> {
    state: &'a str,
}

#[derive(Serialize)]
struct UpdateProgressResponse<'a> {
    document: &'a str,
    timestamp: i64,
}

#[derive(Serialize)]
struct GetProgressResponse {
    document: String,
    percentage: f64,
    progress: String,
    device: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    device_id: Option<String>,
    timestamp: i64,
}

#[derive(Serialize)]
struct ErrorResponse<'a> {
    code: u16,
    message: &'a str,
}

#[derive(Serialize)]
struct EmptyResponse {}

pub mod registrations {
    use super::*;

    pub async fn store() -> Response {
        kosync_json_response(
            StatusCode::PAYMENT_REQUIRED,
            ErrorResponse {
                code: ERROR_USER_REGISTRATION_DISABLED,
                message: "User registration is disabled.",
            },
        )
    }
}

pub mod authorizations {
    use super::*;

    pub async fn show(headers: HeaderMap) -> laravel::Result<Response> {
        if require_kosync_user(&headers).await?.is_none() {
            return Ok(kosync_unauthorized_response());
        }

        Ok(kosync_json_response(
            StatusCode::OK,
            AuthorizeResponse { authorized: "OK" },
        ))
    }
}

pub mod progress {
    use super::*;

    pub async fn update(headers: HeaderMap, request: Request) -> laravel::Result<Response> {
        let Some(user) = require_kosync_user(&headers).await? else {
            return Ok(kosync_unauthorized_response());
        };

        if !request.header(header::CONTENT_TYPE).is_some_and(is_json) {
            return Ok(invalid_fields(StatusCode::UNSUPPORTED_MEDIA_TYPE));
        }

        let input = match request.json::<UpdateProgressRequest>() {
            Ok(input) => input,
            Err(error) => return Ok(invalid_fields(error.status())),
        };
        if input.document.trim().is_empty() {
            return Ok(document_missing());
        }
        if input.progress.is_empty() || input.device.trim().is_empty() {
            return Ok(invalid_fields(StatusCode::FORBIDDEN));
        }
        match input.validate().await {
            Ok(()) => {}
            Err(ValidationError::Invalid(_)) => return Ok(invalid_fields(StatusCode::FORBIDDEN)),
            Err(ValidationError::Failed(error)) => return Err(error),
        }
        let updated_at = ReadingProgress::save(
            user.id,
            &input.document,
            &input.progress,
            input.percentage,
            &input.device,
            input.device_id.as_deref(),
        )
        .await?;

        Ok(kosync_json_response(
            StatusCode::OK,
            UpdateProgressResponse {
                document: &input.document,
                timestamp: updated_at.as_second(),
            },
        ))
    }

    pub async fn show(
        headers: HeaderMap,
        Params(document): Params<String>,
    ) -> laravel::Result<Response> {
        let Some(user) = require_kosync_user(&headers).await? else {
            return Ok(kosync_unauthorized_response());
        };

        if document.trim().is_empty() {
            return Ok(document_missing());
        }

        let Some(progress) = ReadingProgress::find(user.id, &document).await? else {
            return Ok(kosync_json_response(StatusCode::OK, EmptyResponse {}));
        };

        Ok(kosync_json_response(
            StatusCode::OK,
            GetProgressResponse {
                document,
                percentage: progress.percentage,
                progress: progress.progress,
                device: progress.device,
                device_id: progress.device_id,
                timestamp: progress.updated_at.as_second(),
            },
        ))
    }
}

pub mod health {
    use super::*;

    pub async fn show() -> Response {
        kosync_json_response(StatusCode::OK, HealthcheckResponse { state: "OK" })
    }
}

async fn require_kosync_user(headers: &HeaderMap) -> laravel::Result<Option<User>> {
    auth::kosync_auth_user(
        headers.get(KOSYNC_AUTH_USER_HEADER),
        headers.get(KOSYNC_AUTH_KEY_HEADER),
    )
    .await
}

fn is_json(content_type: &str) -> bool {
    let media_type = content_type.split(';').next().unwrap_or_default().trim();
    media_type
        .to_ascii_lowercase()
        .strip_prefix("application/")
        .is_some_and(|subtype| subtype == "json" || subtype.ends_with("+json"))
}

fn document_missing() -> Response {
    kosync_json_response(
        StatusCode::FORBIDDEN,
        ErrorResponse {
            code: ERROR_DOCUMENT_FIELD_MISSING,
            message: "Field 'document' not provided.",
        },
    )
}

fn invalid_fields(status: StatusCode) -> Response {
    kosync_json_response(
        status,
        ErrorResponse {
            code: ERROR_INVALID_FIELDS,
            message: "Invalid request",
        },
    )
}

fn kosync_unauthorized_response() -> Response {
    kosync_json_response(
        StatusCode::UNAUTHORIZED,
        ErrorResponse {
            code: ERROR_UNAUTHORIZED_USER,
            message: "Unauthorized",
        },
    )
}

fn kosync_json_response(status: StatusCode, value: impl Serialize) -> Response {
    (
        status,
        [(header::CONTENT_TYPE, KOSYNC_MEDIA_TYPE)],
        Json(value),
    )
        .into_response()
}
