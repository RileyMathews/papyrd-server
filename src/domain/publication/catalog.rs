use chrono::{DateTime, Utc};
use laravel::{
    Error,
    db::{self, Json, Row},
    time::Timestamp,
};

use crate::domain::publication::{
    AuthorSummary, Contributor, ContributorLink, ContributorRole, OpdsPublicationSummary,
    PublicationDetail, PublicationSummary,
};

pub const DEFAULT_PAGE_SIZE: i64 = 20;
pub const MAX_PAGE_SIZE: i64 = 100;

#[derive(Clone, Copy, Debug)]
pub enum PublicationOrder {
    Title,
    Recent,
}

#[derive(Clone, Debug)]
pub struct PaginatedResult<T> {
    pub items: Vec<T>,
    pub total_items: i64,
}

pub async fn list_authors() -> laravel::Result<Vec<AuthorSummary>> {
    let rows = db::query!(
        r#"
        select
            lower(c.name) as author_key,
            min(c.name) as author_name,
            count(distinct pc.publication_id) as publication_count,
            to_json(array(
                select p2.id::text
                from publication_contributors pc2
                join publications p2 on p2.id = pc2.publication_id
                where pc2.contributor_id = any(array_agg(c.id))
                  and pc2.role = 'author'
                order by lower(coalesce(p2.sort_title, p2.title))
                limit 10
            )) as cover_publication_ids
        from contributors c
        join publication_contributors pc on pc.contributor_id = c.id
        where pc.role = 'author'
        group by lower(c.name)
        order by lower(min(c.name))
        "#,
    )
    .select()
    .await?;

    rows.into_iter()
        .map(|row| {
            Ok(AuthorSummary {
                key: row.try_get("author_key")?,
                name: row.try_get("author_name")?,
                publication_count: row.try_get("publication_count")?,
                cover_publication_ids: row.try_get::<Json<Vec<String>>>("cover_publication_ids")?.0,
            })
        })
        .collect()
}

pub async fn find_author_name(author_key: &str) -> laravel::Result<Option<String>> {
    let name = db::query!(
        r#"
        select min(c.name)
        from contributors c
        join publication_contributors pc on pc.contributor_id = c.id
        where pc.role = 'author' and lower(c.name) = {author_key}
        "#,
    )
    .scalar::<Option<String>>()
    .await?;
    Ok(name.flatten())
}

pub async fn list_opds_publications(
    page: i64,
    per_page: i64,
    order: PublicationOrder,
) -> laravel::Result<PaginatedResult<OpdsPublicationSummary>> {
    let per_page = clamp_page_size(per_page);
    let page = clamp_page(page);
    let offset = (page - 1).saturating_mul(per_page);

    let total_items = db::query!("select count(*) from publications")
        .scalar()
        .await?
        .unwrap_or(0);

    let rows = match order {
        PublicationOrder::Title => {
            db::query!(
                r#"
                select
                    p.id,
                    p.source_identifier,
                    p.title,
                    p.updated_at,
                    max(cover.storage_path) as cover_image_path,
                    to_json(coalesce(
                        array_remove(array_agg(distinct case when pc.role = 'author' then c.name end), null),
                        '{{}}'::text[]
                    )) as authors
                from publications p
                left join publication_contributors pc on pc.publication_id = p.id
                left join contributors c on c.id = pc.contributor_id
                left join assets cover on cover.publication_id = p.id and cover.kind = 'cover_image'
                group by p.id
                order by lower(coalesce(p.sort_title, p.title)), p.created_at desc
                limit {per_page} offset {offset}
                "#,
            )
            .select()
            .await?
        }
        PublicationOrder::Recent => {
            db::query!(
                r#"
                select
                    p.id,
                    p.source_identifier,
                    p.title,
                    p.updated_at,
                    max(cover.storage_path) as cover_image_path,
                    to_json(coalesce(
                        array_remove(array_agg(distinct case when pc.role = 'author' then c.name end), null),
                        '{{}}'::text[]
                    )) as authors
                from publications p
                left join publication_contributors pc on pc.publication_id = p.id
                left join contributors c on c.id = pc.contributor_id
                left join assets cover on cover.publication_id = p.id and cover.kind = 'cover_image'
                group by p.id
                order by p.created_at desc, lower(coalesce(p.sort_title, p.title))
                limit {per_page} offset {offset}
                "#,
            )
            .select()
            .await?
        }
    };

    Ok(PaginatedResult {
        items: rows
            .into_iter()
            .map(opds_publication_summary_from_row)
            .collect::<laravel::Result<_>>()?,
        total_items,
    })
}

pub async fn list_opds_publications_by_author(
    author_key: &str,
    page: i64,
    per_page: i64,
) -> laravel::Result<PaginatedResult<OpdsPublicationSummary>> {
    let per_page = clamp_page_size(per_page);
    let page = clamp_page(page);
    let offset = (page - 1).saturating_mul(per_page);

    let total_items = db::query!(
        r#"
        select count(distinct p.id)
        from publications p
        join publication_contributors pc_author on pc_author.publication_id = p.id and pc_author.role = 'author'
        join contributors c_author on c_author.id = pc_author.contributor_id
        where lower(c_author.name) = {author_key}
        "#,
    )
    .scalar()
    .await?
    .unwrap_or(0);

    let rows = db::query!(
        r#"
        select
            p.id,
            p.source_identifier,
            p.title,
            p.updated_at,
            max(cover.storage_path) as cover_image_path,
            to_json(coalesce(
                array_remove(array_agg(distinct case when pc_all.role = 'author' then c_all.name end), null),
                '{{}}'::text[]
            )) as authors
        from publications p
        join publication_contributors pc_author on pc_author.publication_id = p.id and pc_author.role = 'author'
        join contributors c_author on c_author.id = pc_author.contributor_id
        left join publication_contributors pc_all on pc_all.publication_id = p.id
        left join contributors c_all on c_all.id = pc_all.contributor_id
        left join assets cover on cover.publication_id = p.id and cover.kind = 'cover_image'
        where lower(c_author.name) = {author_key}
        group by p.id
        order by lower(coalesce(p.sort_title, p.title)), p.created_at desc
        limit {per_page} offset {offset}
        "#,
    )
    .select()
    .await?;

    Ok(PaginatedResult {
        items: rows
            .into_iter()
            .map(opds_publication_summary_from_row)
            .collect::<laravel::Result<_>>()?,
        total_items,
    })
}

pub async fn find_publication_by_id(
    publication_id: uuid::Uuid,
) -> laravel::Result<Option<PublicationDetail>> {
    let Some(row) = db::query!(
        r#"
        select
            p.id,
            p.source_identifier,
            p.title,
            p.updated_at,
            max(cover.storage_path) as cover_image_path,
            max(cover.media_type) as cover_image_media_type,
            max(epub.storage_path) as epub_path,
            max(epub.partial_md5) as epub_partial_md5,
            max(epub.original_filename) as original_filename
        from publications p
        left join assets cover on cover.publication_id = p.id and cover.kind = 'cover_image'
        left join assets epub on epub.publication_id = p.id and epub.kind = 'primary_epub'
        where p.id = {publication_id}
        group by p.id
        "#,
    )
    .select_one()
    .await?
    else {
        return Ok(None);
    };

    let contributor_rows = db::query!(
        r#"
        select c.name, pc.role
        from publication_contributors pc
        join contributors c on c.id = pc.contributor_id
        where pc.publication_id = {publication_id}
        order by pc.position nulls last, c.name
        "#,
    )
    .select()
    .await?;

    let title: String = row.try_get("title")?;
    let contributors = contributor_rows
        .into_iter()
        .map(|row| {
            let role: String = row.try_get("role")?;
            Ok(Contributor {
                name: row.try_get("name")?,
                role: ContributorRole::from_db_value(&role),
            })
        })
        .collect::<laravel::Result<_>>()?;

    Ok(Some(PublicationDetail {
        id: row.try_get("id")?,
        source_identifier: row.try_get("source_identifier")?,
        title_initial: title_initial(&title),
        title,
        updated_at: timestamp(&row, "updated_at")?,
        contributors,
        cover_image_path: row.try_get("cover_image_path")?,
        cover_image_media_type: row.try_get("cover_image_media_type")?,
        epub_path: row.try_get("epub_path")?,
        epub_partial_md5: row.try_get("epub_partial_md5")?,
        original_filename: row.try_get("original_filename")?,
    }))
}

impl db::FromRow for PublicationSummary {
    fn from_row(row: &Row) -> laravel::Result<Self> {
        let title: String = row.try_get("title")?;
        let Json(contributor_names): Json<Vec<String>> = row.try_get("contributor_names")?;

        Ok(PublicationSummary {
            id: row.try_get("id")?,
            source_identifier: row.try_get("source_identifier")?,
            title_initial: title_initial(&title),
            cover_image_path: row.try_get("cover_image_path")?,
            title,
            contributors: row.try_get("contributors")?,
            contributor_links: contributor_names
                .into_iter()
                .filter(|name| !name.is_empty())
                .map(|name| ContributorLink {
                    key: name.to_lowercase(),
                    name,
                })
                .collect(),
        })
    }
}

fn opds_publication_summary_from_row(row: Row) -> laravel::Result<OpdsPublicationSummary> {
    Ok(OpdsPublicationSummary {
        id: row.try_get("id")?,
        source_identifier: row.try_get("source_identifier")?,
        title: row.try_get("title")?,
        authors: row.try_get::<Json<Vec<String>>>("authors")?.0,
        updated_at: timestamp(&row, "updated_at")?,
        cover_image_path: row.try_get("cover_image_path")?,
    })
}

fn timestamp(row: &Row, column: &str) -> laravel::Result<DateTime<Utc>> {
    let value: Timestamp = row.try_get(column)?;
    DateTime::from_timestamp_micros(value.as_microsecond())
        .ok_or_else(|| Error::msg(format!("Timestamp in {column} is out of range")))
}

fn clamp_page(page: i64) -> i64 {
    if page < 1 { 1 } else { page }
}

fn clamp_page_size(per_page: i64) -> i64 {
    per_page.clamp(1, MAX_PAGE_SIZE)
}

fn title_initial(title: &str) -> String {
    title
        .chars()
        .find(|character| character.is_alphanumeric())
        .map(|character| character.to_uppercase().collect())
        .unwrap_or_else(|| "?".to_owned())
}
