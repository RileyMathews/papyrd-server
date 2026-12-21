use axum::{body::Bytes, extract::Multipart, response::Redirect};
use laravel::{
    container::Inject,
    http::{IntoResponse, Response},
    view::{data, view},
};
use serde::Serialize;

use crate::{
    auth::{self, SessionJar},
    error::AppError,
    handlers::nav::NavView,
    ingest::{self, IngestError},
    permissions::Permission,
    repositories::user_permissions,
    state::AppState,
};

#[derive(Serialize)]
struct UploadSummary {
    uploaded_count: usize,
    duplicate_count: usize,
    failed_count: usize,
}

#[derive(Serialize)]
struct UploadResult {
    filename: String,
    title: Option<String>,
    status_label: &'static str,
    status_class: &'static str,
    message: String,
}

pub async fn upload_form(SessionJar(jar): SessionJar) -> Result<Response, AppError> {
    let Some(user) = auth::current_user(&jar).await? else {
        return Ok(Redirect::to("/signin").into_response());
    };
    let permissions = user_permissions::permission_set_for_user(user.id).await?;
    permissions.require(Permission::PublicationUpload)?;
    let nav = NavView::from_permissions(&permissions);

    Ok(view(
        "pages.upload",
        data! {
            error => (),
            summary => (),
            results => Vec::<UploadResult>::new(),
            nav,
            active_nav => "upload",
        },
    )
    .into_response())
}

pub async fn upload(
    state: Inject<AppState>,
    SessionJar(jar): SessionJar,
    mut multipart: Multipart,
) -> Result<Response, AppError> {
    let Some(user) = auth::current_user(&jar).await? else {
        return Ok(Redirect::to("/signin").into_response());
    };
    let permissions = user_permissions::permission_set_for_user(user.id).await?;
    permissions.require(Permission::PublicationUpload)?;
    let nav = NavView::from_permissions(&permissions);

    let mut results = Vec::new();

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|_| std::io::Error::other("failed to read multipart field"))?
    {
        if !matches!(field.name(), Some("epubs") | Some("epub")) {
            continue;
        }

        let original_filename = field.file_name().map(str::to_owned);
        let has_filename = original_filename
            .as_deref()
            .is_some_and(|filename| !filename.trim().is_empty());
        let display_filename = original_filename
            .as_deref()
            .filter(|_| has_filename)
            .unwrap_or("Unnamed EPUB")
            .to_owned();
        let bytes = field
            .bytes()
            .await
            .map_err(|_| std::io::Error::other("failed to read multipart body"))?;

        if !has_filename && bytes.is_empty() {
            continue;
        }

        results.push(
            upload_result_for_file(&state, display_filename, original_filename, bytes).await?,
        );
    }

    let error = results
        .is_empty()
        .then_some("Choose one or more EPUB files to upload.");
    let summary = (!results.is_empty()).then(|| UploadSummary {
        uploaded_count: results
            .iter()
            .filter(|result| result.status_class == "success")
            .count(),
        duplicate_count: results
            .iter()
            .filter(|result| result.status_class == "duplicate")
            .count(),
        failed_count: results
            .iter()
            .filter(|result| result.status_class == "error")
            .count(),
    });

    Ok(view(
        "pages.upload",
        data! { error, summary, results, nav, active_nav => "upload" },
    )
    .into_response())
}

async fn upload_result_for_file(
    state: &AppState,
    filename: String,
    original_filename: Option<String>,
    bytes: Bytes,
) -> Result<UploadResult, AppError> {
    if bytes.is_empty() {
        return Ok(UploadResult {
            filename,
            title: None,
            status_label: "Failed",
            status_class: "error",
            message: "The uploaded file was empty.".to_owned(),
        });
    }

    match ingest::ingest_epub(state, original_filename, &bytes).await {
        Ok(ingested) => Ok(UploadResult {
            filename,
            title: Some(ingested.title),
            status_label: "Uploaded",
            status_class: "success",
            message: "Added to the catalog.".to_owned(),
        }),
        Err(IngestError::Duplicate) => Ok(UploadResult {
            filename,
            title: None,
            status_label: "Duplicate",
            status_class: "duplicate",
            message: "Matches an existing book and was not uploaded again.".to_owned(),
        }),
        Err(IngestError::Invalid(message)) => Ok(UploadResult {
            filename,
            title: None,
            status_label: "Failed",
            status_class: "error",
            message,
        }),
        Err(IngestError::App(error)) => Err(error),
    }
}
