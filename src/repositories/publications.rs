use chrono::{DateTime, Utc};
use laravel::{
    db::{self, col, values},
    model::create,
};
use uuid::Uuid;

use crate::{
    domain::publication::{
        AuthorSummary, Contributor, ContributorRole, MAX_PAGE_SIZE, NewPublication,
        OpdsPublicationSummary, PaginatedResult, PublicationDetail, PublicationSummary,
        title_initial,
    },
    models::{asset::Asset, contributor, publication::Publication},
};

pub enum PublicationOrder {
    Title,
    Recent,
}

pub async fn create_publication(publication: &NewPublication) -> laravel::Result<()> {
    db::transaction(async |_| {
        create!(Publication {
            id: publication.id,
            source_identifier: &publication.source_identifier,
            title: &publication.title,
            sort_title: publication.title.to_lowercase(),
        })
        .await?;
        for (position, contributor) in publication.contributors.iter().enumerate() {
            let row = create!(contributor::Contributor {
                name: &contributor.name,
            })
            .await?;
            db::table("publication_contributors")
                .insert(values! {
                    publication_id: publication.id,
                    contributor_id: row.id,
                    role: contributor.role.as_db_value(),
                    position: position as i32,
                })
                .await?;
        }
        let assets = std::iter::once(("primary_epub", &publication.primary_asset)).chain(
            publication
                .cover_asset
                .as_ref()
                .map(|asset| ("cover_image", asset)),
        );
        for (kind, asset) in assets {
            create!(Asset {
                id: asset.id,
                publication_id: publication.id,
                kind,
                storage_path: &asset.storage_path,
                media_type: &asset.media_type,
                byte_size: asset.byte_size,
                partial_md5: asset.partial_md5.as_deref(),
                original_filename: asset.original_filename.as_deref(),
            })
            .await?;
        }
        Ok(())
    })
    .await
}

pub async fn delete_publication(publication_id: Uuid) -> laravel::Result<Vec<String>> {
    db::transaction(async |_| {
        let paths = Asset::query()
            .filter(Asset::publication_id.eq(publication_id))
            .pluck(Asset::storage_path)
            .await?;
        let deleted = Publication::query()
            .filter(Publication::id.eq(publication_id))
            .delete()
            .await?;
        if deleted == 0 {
            return Ok(Vec::new());
        }
        let linked_publications = db::table("publication_contributors").filter(
            col("publication_contributors.contributor_id").eq(contributor::Contributor::id),
        );
        contributor::Contributor::query()
            .filter(!db::exists(linked_publications))
            .delete()
            .await?;
        Ok(paths)
    })
    .await
}

pub async fn list_authors() -> laravel::Result<Vec<AuthorSummary>> {
    db::table("contributors as c")
        .join("publication_contributors as pc", col("pc.contributor_id").eq(col("c.id")))
        .filter(col("pc.role").eq("author"))
        .select((
            db::raw!("lower(c.name)").alias("author_key"),
            col("c.name").min().alias("author_name"),
            col("pc.publication_id").count_distinct().alias("publication_count"),
            db::raw!("to_json(array(select p2.id::text from publication_contributors pc2 join publications p2 on p2.id = pc2.publication_id where pc2.contributor_id = any(array_agg(c.id)) and pc2.role = 'author' order by lower(coalesce(p2.sort_title, p2.title)) limit 10))").alias("cover_publication_ids"),
        ))
        .group_by([db::raw!("lower(c.name)")])
        .order_by(db::raw!("lower(min(c.name))").asc())
        .get::<AuthorSummary>()
        .await
}

pub async fn find_author_name(author_key: &str) -> laravel::Result<Option<String>> {
    db::table("contributors as c")
        .join(
            "publication_contributors as pc",
            col("pc.contributor_id").eq(col("c.id")),
        )
        .filter(col("pc.role").eq("author") & db::raw!("lower(c.name) = {author_key}"))
        .min::<String>("c.name")
        .await
}

pub async fn list_publications() -> laravel::Result<Vec<PublicationSummary>> {
    db::table("publications as p")
        .left_join("publication_contributors as pc", col("pc.publication_id").eq(col("p.id")))
        .left_join("contributors as c", col("c.id").eq(col("pc.contributor_id")))
        .left_join("assets as cover", col("cover.publication_id").eq(col("p.id")) & col("cover.kind").eq("cover_image"))
        .select((
            "p.id", "p.source_identifier", "p.title",
            col("cover.storage_path").max().alias("cover_image_path"),
            db::raw!("coalesce(string_agg(c.name, ', ' order by pc.position nulls last, c.name), 'No contributors listed')").alias("contributors"),
            db::raw!("to_json(array_remove(array_agg(c.name order by pc.position nulls last, c.name), null))").alias("contributor_names"),
        ))
        .group_by(["p.id"])
        .order_by(db::raw!("lower(coalesce(p.sort_title, p.title))").asc())
        .order_by(col("p.created_at").desc())
        .get::<PublicationSummary>()
        .await
}

pub async fn list_publications_by_author(
    author_key: &str,
) -> laravel::Result<Vec<PublicationSummary>> {
    db::table("publications as p")
        .join("publication_contributors as pc_author", col("pc_author.publication_id").eq(col("p.id")) & col("pc_author.role").eq("author"))
        .join("contributors as c_author", col("c_author.id").eq(col("pc_author.contributor_id")))
        .left_join("publication_contributors as pc_all", col("pc_all.publication_id").eq(col("p.id")))
        .left_join("contributors as c_all", col("c_all.id").eq(col("pc_all.contributor_id")))
        .left_join("assets as cover", col("cover.publication_id").eq(col("p.id")) & col("cover.kind").eq("cover_image"))
        .filter(db::raw!("lower(c_author.name) = {author_key}"))
        .select((
            "p.id", "p.source_identifier", "p.title",
            col("cover.storage_path").max().alias("cover_image_path"),
            db::raw!("coalesce(string_agg(distinct c_all.name, ', ' order by c_all.name), 'No contributors listed')").alias("contributors"),
            db::raw!("to_json(array_remove(array_agg(distinct c_all.name), null))").alias("contributor_names"),
        ))
        .group_by(["p.id"])
        .order_by(db::raw!("lower(coalesce(p.sort_title, p.title))").asc())
        .order_by(col("p.created_at").desc())
        .get::<PublicationSummary>()
        .await
}

pub async fn find_publication_by_id(
    publication_id: Uuid,
) -> laravel::Result<Option<PublicationDetail>> {
    let Some(publication) = Publication::query()
        .with_max(Publication::cover_images, Asset::storage_path)
        .with_max(Publication::cover_images, Asset::media_type)
        .with_max(Publication::primary_epubs, Asset::storage_path)
        .with_max(Publication::primary_epubs, Asset::partial_md5)
        .with_max(Publication::primary_epubs, Asset::original_filename)
        .find(publication_id)
        .await?
    else {
        return Ok(None);
    };
    let contributors = db::table("publication_contributors as pc")
        .join(
            "contributors as c",
            col("c.id").eq(col("pc.contributor_id")),
        )
        .select(["c.name", "pc.role"])
        .filter(col("pc.publication_id").eq(publication_id))
        .order_by(col("pc.position").asc())
        .order_by(col("c.name").asc())
        .get::<(String, String)>()
        .await?
        .into_iter()
        .map(|(name, role)| Contributor {
            name,
            role: ContributorRole::from_db_value(&role),
        })
        .collect();
    let updated_at =
        DateTime::<Utc>::from_timestamp_micros(publication.updated_at.as_microsecond())
            .ok_or_else(|| laravel::Error::msg("Timestamp in updated_at is out of range"))?;

    Ok(Some(PublicationDetail {
        id: publication.id,
        source_identifier: publication.source_identifier,
        title_initial: title_initial(&publication.title),
        title: publication.title,
        contributors,
        updated_at,
        cover_image_path: publication.cover_images.max(Asset::storage_path),
        cover_image_media_type: publication.cover_images.max(Asset::media_type),
        epub_path: publication.primary_epubs.max(Asset::storage_path),
        epub_partial_md5: publication.primary_epubs.max(Asset::partial_md5),
        original_filename: publication.primary_epubs.max(Asset::original_filename),
    }))
}

pub async fn list_opds_publications(
    page: i64,
    per_page: i64,
    order: PublicationOrder,
) -> laravel::Result<PaginatedResult<OpdsPublicationSummary>> {
    let per_page = per_page.clamp(1, MAX_PAGE_SIZE);
    let offset = (page.max(1) - 1).saturating_mul(per_page);
    let total_items = Publication::query().count().await? as i64;
    let query = db::table("publications as p")
        .left_join("publication_contributors as pc", col("pc.publication_id").eq(col("p.id")))
        .left_join("contributors as c", col("c.id").eq(col("pc.contributor_id")))
        .left_join("assets as cover", col("cover.publication_id").eq(col("p.id")) & col("cover.kind").eq("cover_image"))
        .select(("p.id", "p.source_identifier", "p.title", "p.updated_at",
            col("cover.storage_path").max().alias("cover_image_path"),
            db::raw!("to_json(coalesce(array_remove(array_agg(distinct case when pc.role = 'author' then c.name end), null), '{{}}'::text[]))").alias("authors")))
        .group_by(["p.id"]);
    let query = match order {
        PublicationOrder::Title => query
            .order_by(db::raw!("lower(coalesce(p.sort_title, p.title))").asc())
            .order_by(col("p.created_at").desc()),
        PublicationOrder::Recent => query
            .order_by(col("p.created_at").desc())
            .order_by(db::raw!("lower(coalesce(p.sort_title, p.title))").asc()),
    };
    let items = query
        .limit(per_page as u64)
        .offset(offset as u64)
        .get::<OpdsPublicationSummary>()
        .await?;
    Ok(PaginatedResult { items, total_items })
}

pub async fn list_opds_publications_by_author(
    author_key: &str,
    page: i64,
    per_page: i64,
) -> laravel::Result<PaginatedResult<OpdsPublicationSummary>> {
    let per_page = per_page.clamp(1, MAX_PAGE_SIZE);
    let offset = (page.max(1) - 1).saturating_mul(per_page);
    let total_items = db::table("publications as p")
        .join(
            "publication_contributors as pc",
            col("pc.publication_id").eq(col("p.id")) & col("pc.role").eq("author"),
        )
        .join(
            "contributors as c",
            col("c.id").eq(col("pc.contributor_id")),
        )
        .filter(db::raw!("lower(c.name) = {author_key}"))
        .select([col("p.id").count_distinct().alias("total")])
        .value::<i64>("total")
        .await?
        .unwrap_or(0);
    let items = db::table("publications as p")
        .join("publication_contributors as pc_author", col("pc_author.publication_id").eq(col("p.id")) & col("pc_author.role").eq("author"))
        .join("contributors as c_author", col("c_author.id").eq(col("pc_author.contributor_id")))
        .left_join("publication_contributors as pc_all", col("pc_all.publication_id").eq(col("p.id")))
        .left_join("contributors as c_all", col("c_all.id").eq(col("pc_all.contributor_id")))
        .left_join("assets as cover", col("cover.publication_id").eq(col("p.id")) & col("cover.kind").eq("cover_image"))
        .filter(db::raw!("lower(c_author.name) = {author_key}"))
        .select(("p.id", "p.source_identifier", "p.title", "p.updated_at",
            col("cover.storage_path").max().alias("cover_image_path"),
            db::raw!("to_json(coalesce(array_remove(array_agg(distinct case when pc_all.role = 'author' then c_all.name end), null), '{{}}'::text[]))").alias("authors")))
        .group_by(["p.id"])
        .order_by(db::raw!("lower(coalesce(p.sort_title, p.title))").asc())
        .order_by(col("p.created_at").desc())
        .limit(per_page as u64).offset(offset as u64)
        .get::<OpdsPublicationSummary>().await?;
    Ok(PaginatedResult { items, total_items })
}
