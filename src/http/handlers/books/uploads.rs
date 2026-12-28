use laravel::{http::UploadedFile, prelude::*, view::View};
use serde::Serialize;

use crate::{
    ingest::{self, IngestError},
    models::user::User,
    permissions::Permission,
    repositories::user_permissions,
    state::AppState,
};

use super::NavView;

#[laravel::input]
#[validate(authenticated)]
pub struct UploadForm {
    #[serde(default)]
    files: Vec<UploadedFile>,
    epubs: Option<UploadedFile>,
    epub: Option<UploadedFile>,
}

#[derive(Default, Serialize)]
struct UploadSummary {
    uploaded_count: usize,
    duplicate_count: usize,
    failed_count: usize,
}

#[derive(Serialize)]
struct UploadResult {
    filename: String,
    title: Option<String>,
    status: UploadStatus,
    message: String,
}

#[derive(Serialize)]
enum UploadStatus {
    Uploaded,
    Duplicate,
    Failed,
}

pub async fn create(Authenticated(user): Authenticated<User>) -> laravel::Result<View> {
    let nav = upload_nav(&user).await?;
    Ok(upload_page(nav, Vec::new(), false))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    state: Inject<AppState>,
    request: Request,
) -> laravel::Result<View> {
    let nav = upload_nav(&user).await?;
    let form: UploadForm = request.validate().await?;
    let mut results = Vec::new();
    for file in form.files.into_iter().chain(form.epubs).chain(form.epub) {
        if file.client_name().trim().is_empty() && file.size() == 0 {
            continue;
        }
        results.push(upload_result_for_file(&state, file).await?);
    }

    Ok(upload_page(nav, results, true))
}

async fn upload_nav(user: &User) -> laravel::Result<NavView> {
    let permissions = user_permissions::permission_set_for_user(user.id).await?;
    permissions.require(Permission::PublicationUpload)?;
    Ok(NavView::from_permissions(&permissions))
}

fn upload_page(nav: NavView, results: Vec<UploadResult>, submitted: bool) -> View {
    let mut summary = UploadSummary::default();
    for result in &results {
        match result.status {
            UploadStatus::Uploaded => summary.uploaded_count += 1,
            UploadStatus::Duplicate => summary.duplicate_count += 1,
            UploadStatus::Failed => summary.failed_count += 1,
        }
    }

    view(
        "pages.upload",
        data! { submitted, summary, results, nav, active_nav => "upload" },
    )
}

async fn upload_result_for_file(
    state: &AppState,
    file: UploadedFile,
) -> laravel::Result<UploadResult> {
    let original_filename = file.client_name().to_owned();
    let filename = if original_filename.trim().is_empty() {
        "Unnamed EPUB".to_owned()
    } else {
        original_filename.clone()
    };
    let (title, status, message) = if file.size() == 0 {
        (
            None,
            UploadStatus::Failed,
            "The uploaded file was empty.".to_owned(),
        )
    } else {
        let bytes = file.bytes().await?;
        match ingest::ingest_epub(state, Some(original_filename), &bytes).await {
            Ok(ingested) => (
                Some(ingested.title),
                UploadStatus::Uploaded,
                "Added to the catalog.".to_owned(),
            ),
            Err(IngestError::Duplicate) => (
                None,
                UploadStatus::Duplicate,
                "Matches an existing book and was not uploaded again.".to_owned(),
            ),
            Err(IngestError::Invalid(message)) => (None, UploadStatus::Failed, message),
            Err(IngestError::App(error)) => return Err(error),
        }
    };

    Ok(UploadResult {
        filename,
        title,
        status,
        message,
    })
}
