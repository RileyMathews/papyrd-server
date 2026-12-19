use askama::Template;
use axum::{
    extract::Path,
    response::{Html, Redirect},
};
use laravel::{
    container::Inject,
    db::{self, col},
    http::{IntoResponse, Response},
};
use uuid::Uuid;

use crate::{
    auth::{self, SessionJar},
    domain::{
        publication::{PublicationDetail, PublicationSummary, catalog},
        reading_progress::ReadingProgress,
    },
    error::AppError,
    handlers::nav::NavView,
    permissions::{Permission, PermissionSet},
    state::AppState,
};

#[derive(Template)]
#[template(path = "pages/books.html")]
struct BooksTemplate<'a> {
    publications: &'a [PublicationSummary],
    nav: NavView,
    active_nav: &'static str,
}

#[derive(Template)]
#[template(path = "pages/book_detail.html")]
struct BookDetailTemplate<'a> {
    publication: &'a PublicationDetail,
    sync_status: SyncStatusView,
    nav: NavView,
    active_nav: &'static str,
}

struct SyncStatusView {
    synced: bool,
    percentage: String,
    percentage_value: f64,
    device: String,
    updated_at: String,
}

pub async fn index(SessionJar(jar): SessionJar) -> Result<Response, AppError> {
    let Some(user) = auth::current_user(&jar).await? else {
        return Ok(Redirect::to("/signin").into_response());
    };
    let permissions = PermissionSet::for_user(user.id).await?;
    let nav = NavView::from_permissions(&permissions);

    let publications = db::query!(
        "select
            p.id, p.source_identifier, p.title, max(cover.storage_path) as cover_image_path,
            coalesce(string_agg(c.name, ', ' order by pc.position nulls last, c.name), 'No contributors listed') as contributors,
            to_json(array_remove(array_agg(c.name order by pc.position nulls last, c.name), null)) as contributor_names
         from publications p
         left join publication_contributors pc on pc.publication_id = p.id
         left join contributors c on c.id = pc.contributor_id
         left join assets cover on cover.publication_id = p.id and cover.kind = 'cover_image'
         group by p.id
         order by lower(coalesce(p.sort_title, p.title)), p.created_at desc",
    )
    .select_as::<PublicationSummary>()
    .await?;
    let html = BooksTemplate {
        publications: &publications,
        nav,
        active_nav: "books",
    }
    .render()?;

    Ok(Html(html).into_response())
}

pub async fn show(
    Path(publication_id): Path<Uuid>,
    SessionJar(jar): SessionJar,
) -> Result<Response, AppError> {
    let Some(user) = auth::current_user(&jar).await? else {
        return Ok(Redirect::to("/signin").into_response());
    };
    let permissions = PermissionSet::for_user(user.id).await?;
    let nav = NavView::from_permissions(&permissions);

    let Some(publication) = catalog::find_publication_by_id(publication_id).await? else {
        return Ok(Redirect::to("/books").into_response());
    };

    let progress = match kosync_document_for_publication(&publication) {
        Some(document) => {
            db::table("reading_progress")
                .select([
                    "progress",
                    "percentage",
                    "device",
                    "device_id",
                    "updated_at",
                ])
                .filter(col("user_id").eq(user.id) & col("document").eq(document))
                .first::<ReadingProgress>()
                .await?
        }
        None => None,
    };

    let html = BookDetailTemplate {
        publication: &publication,
        sync_status: SyncStatusView::from_progress(progress),
        nav,
        active_nav: "books",
    }
    .render()?;

    Ok(Html(html).into_response())
}

impl SyncStatusView {
    fn from_progress(progress: Option<ReadingProgress>) -> Self {
        let Some(progress) = progress else {
            return Self {
                synced: false,
                percentage: String::new(),
                percentage_value: 0.0,
                device: String::new(),
                updated_at: String::new(),
            };
        };

        let pct_display = progress.percentage.clamp(0.0, 1.0);
        Self {
            synced: true,
            percentage: format!("{:.0}%", pct_display * 100.0),
            percentage_value: pct_display * 100.0,
            device: progress.device,
            updated_at: progress
                .updated_at
                .strftime("%Y-%m-%d %H:%M UTC")
                .to_string(),
        }
    }
}

fn kosync_document_for_publication(publication: &PublicationDetail) -> Option<String> {
    publication
        .epub_partial_md5
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .map(str::to_owned)
}

pub async fn delete(
    state: Inject<AppState>,
    Path(publication_id): Path<Uuid>,
    SessionJar(jar): SessionJar,
) -> Result<Response, AppError> {
    let Some(user) = auth::current_user(&jar).await? else {
        return Ok(Redirect::to("/signin").into_response());
    };
    let permissions = PermissionSet::for_user(user.id).await?;
    permissions.require(Permission::PublicationDelete)?;

    let asset_paths = db::transaction(async |_| {
        let paths = db::table("assets")
            .filter(col("publication_id").eq(publication_id))
            .pluck::<String>("storage_path")
            .await?;
        let deleted = db::table("publications")
            .filter(col("id").eq(publication_id))
            .delete()
            .await?;
        if deleted == 0 {
            return Ok(Vec::new());
        }
        let linked_publications = db::table("publication_contributors")
            .filter(col("publication_contributors.contributor_id").eq(col("contributors.id")));
        db::table("contributors")
            .filter(!db::exists(linked_publications))
            .delete()
            .await?;
        Ok(paths)
    })
    .await?;

    for asset_path in asset_paths {
        let absolute_path = state.media_root().join(asset_path);
        if let Err(error) = tokio::fs::remove_file(&absolute_path).await
            && error.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(path = %absolute_path.display(), error = ?error, "failed to remove publication asset");
        }
    }

    Ok(Redirect::to("/books").into_response())
}
