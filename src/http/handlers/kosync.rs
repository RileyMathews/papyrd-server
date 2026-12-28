use laravel::{
    http::header,
    prelude::*,
    validation::{Validate, ValidationError},
};
use serde::Serialize;

use crate::{domain::reading_progress::ReadingProgress, models::user::User};

const KOSYNC_MEDIA_TYPE: &str = "application/vnd.koreader.v1+json";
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

    pub async fn show() -> Response {
        kosync_json_response(StatusCode::OK, AuthorizeResponse { authorized: "OK" })
    }
}

pub mod progress {
    use super::*;

    pub async fn update(
        Authenticated(user): Authenticated<User>,
        request: Request,
    ) -> laravel::Result<Response> {
        if !request.header(header::CONTENT_TYPE).is_some_and(is_json) {
            return Ok(invalid_fields(StatusCode::UNSUPPORTED_MEDIA_TYPE));
        }

        let Some(body) = request.content() else {
            return Ok(invalid_fields(StatusCode::BAD_REQUEST));
        };
        if !body.trim_ascii_start().starts_with(b"{") {
            return Ok(invalid_fields(StatusCode::UNPROCESSABLE_ENTITY));
        }
        // These protocol strings must round-trip without browser input normalization.
        let input = match serde_json::from_slice::<UpdateProgressRequest>(body) {
            Ok(input) => input,
            Err(error) if error.is_data() => {
                return Ok(invalid_fields(StatusCode::UNPROCESSABLE_ENTITY));
            }
            Err(_) => return Ok(invalid_fields(StatusCode::BAD_REQUEST)),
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
        Authenticated(user): Authenticated<User>,
        Params(document): Params<String>,
    ) -> laravel::Result<Response> {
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

pub(in crate::http) fn unauthorized_response() -> Response {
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
