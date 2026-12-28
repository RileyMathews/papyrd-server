use laravel::{prelude::*, view::View};
use uuid::Uuid;

use crate::{
    domain::publication::MAX_PAGE_SIZE,
    repositories::publications::{self as catalog, PublicationOrder},
};

use super::opds::{CatalogPagination, author_key_segment};

mod feed;

pub async fn show() -> View {
    feed::catalog()
}

pub mod publications {
    use super::*;

    pub async fn index(Query(params): Query<CatalogPagination>) -> laravel::Result<View> {
        let (page, per_page) = pagination(params);
        let result =
            catalog::list_opds_publications(page, per_page, PublicationOrder::Title).await?;
        Ok(feed::acquisition_feed(
            "All books",
            "/opdsv1/publications",
            page,
            per_page,
            result,
        ))
    }

    pub async fn show(Params(id): Params<Uuid>) -> laravel::Result<View> {
        let publication = catalog::find_publication_by_id(id).await?.or_abort(404)?;
        Ok(feed::publication(&publication))
    }
}

pub mod recent_publications {
    use super::*;

    pub async fn index(Query(params): Query<CatalogPagination>) -> laravel::Result<View> {
        let (page, per_page) = pagination(params);
        let result =
            catalog::list_opds_publications(page, per_page, PublicationOrder::Recent).await?;
        Ok(feed::acquisition_feed(
            "Recent books",
            "/opdsv1/publications/recent",
            page,
            per_page,
            result,
        ))
    }
}

pub mod authors {
    use super::*;

    pub async fn index() -> laravel::Result<View> {
        Ok(feed::authors(catalog::list_authors().await?))
    }

    pub async fn show(
        Params(author_key): Params<String>,
        Query(params): Query<CatalogPagination>,
    ) -> laravel::Result<View> {
        let author_key = author_key.trim().to_lowercase();
        let author_name = catalog::find_author_name(&author_key)
            .await?
            .or_abort(404)?;
        let (page, per_page) = pagination(params);
        let result = catalog::list_opds_publications_by_author(&author_key, page, per_page).await?;
        Ok(feed::acquisition_feed(
            &format!("Books by {author_name}"),
            &format!("/opdsv1/authors/{}", author_key_segment(&author_key)),
            page,
            per_page,
            result,
        ))
    }
}

fn pagination(params: CatalogPagination) -> (i64, i64) {
    (params.page.max(1), params.per_page.clamp(1, MAX_PAGE_SIZE))
}
