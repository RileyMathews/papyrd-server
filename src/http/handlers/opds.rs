use laravel::prelude::*;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use uuid::Uuid;

use crate::{
    domain::publication::DEFAULT_PAGE_SIZE,
    repositories::publications::{self as catalog, PublicationOrder},
};

#[laravel::query]
pub struct CatalogPagination {
    #[default = 1]
    pub(super) page: i64,
    #[default = DEFAULT_PAGE_SIZE]
    pub(super) per_page: i64,
}

mod feed;

pub async fn show() -> Response {
    feed::catalog()
}

pub mod publications {
    use super::*;

    pub async fn index(Query(params): Query<CatalogPagination>) -> laravel::Result<Response> {
        let result =
            catalog::list_opds_publications(params.page, params.per_page, PublicationOrder::Title)
                .await?;
        Ok(feed::publications(
            "All books",
            "/opds/publications",
            params.page,
            params.per_page,
            result,
        ))
    }

    pub async fn show(Params(id): Params<Uuid>) -> laravel::Result<Response> {
        let publication = catalog::find_publication_by_id(id).await?.or_abort(404)?;
        Ok(feed::publication(&publication))
    }
}

pub mod recent_publications {
    use super::*;

    pub async fn index(Query(params): Query<CatalogPagination>) -> laravel::Result<Response> {
        let result =
            catalog::list_opds_publications(params.page, params.per_page, PublicationOrder::Recent)
                .await?;
        Ok(feed::publications(
            "Recent books",
            "/opds/publications/recent",
            params.page,
            params.per_page,
            result,
        ))
    }
}

pub mod authors {
    use super::*;

    pub async fn index() -> laravel::Result<Response> {
        Ok(feed::authors(catalog::list_authors().await?))
    }

    pub async fn show(
        Params(author_key): Params<String>,
        Query(params): Query<CatalogPagination>,
    ) -> laravel::Result<Response> {
        let author_key = author_key.trim().to_lowercase();
        let author_name = catalog::find_author_name(&author_key)
            .await?
            .or_abort(404)?;
        let result =
            catalog::list_opds_publications_by_author(&author_key, params.page, params.per_page)
                .await?;
        Ok(feed::publications(
            &format!("Books by {author_name}"),
            &format!("/opds/authors/{}", author_key_segment(&author_key)),
            params.page,
            params.per_page,
            result,
        ))
    }
}

pub(super) fn author_key_segment(key: &str) -> String {
    const ENCODE: &AsciiSet = &NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'.')
        .remove(b'_')
        .remove(b'~');
    utf8_percent_encode(key, ENCODE).to_string()
}
