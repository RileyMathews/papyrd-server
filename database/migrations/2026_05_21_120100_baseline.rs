use laravel::{
    Error,
    db::{self, Transaction, col},
};

const LAST_SQLX_VERSION: i64 = 20260521120100;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    if tx.schema().has_table("_sqlx_migrations").await? {
        let latest = tx
            .scope(async |_| {
                db::table("_sqlx_migrations")
                    .select(["version", "success"])
                    .order_by(col("version").desc())
                    .first::<(i64, bool)>()
                    .await
            })
            .await?;
        let found = if let Some((version, success)) = latest {
            if version == LAST_SQLX_VERSION && success {
                // Laravel records the baseline in this same transaction.
                tx.schema().drop("_sqlx_migrations").await?;
                return Ok(());
            }
            format!("SQLx migration {version} (success: {success})")
        } else {
            "no SQLx migrations".into()
        };
        return Err(Error::msg(format!(
            "Found {found}; expected successful SQLx migration {LAST_SQLX_VERSION} from Papyrd 1.0.0. \
             If upgrading from an older release, start Papyrd 1.0.0 against this database and let \
             its migrations finish before upgrading."
        )));
    }

    tx.query("create extension if not exists pgcrypto")
        .unprepared()
        .await?;

    tx.schema()
        .create("users", |table| {
            table
                .uuid("id")
                .primary()
                .default(db::raw!("gen_random_uuid()"));
            table.text("username");
            table.text("normalized_username");
            table.text("password_hash");
            table.timestamp_tz("created_at").use_current();
            table.timestamp_tz("updated_at").use_current();
            table.text("kosync_userkey_hash").nullable();
            table
                .unique("normalized_username")
                .name("users_normalized_username_key");
        })
        .await?;

    tx.schema()
        .create("publications", |table| {
            table.uuid("id").primary();
            table.text("source_identifier");
            table.text("title");
            table.text("sort_title").nullable();
            table.text("description").nullable();
            table.text("language_code").nullable();
            table.text("publisher").nullable();
            table.date("published_on").nullable();
            table.timestamp_tz("created_at").use_current();
            table.timestamp_tz("updated_at").use_current();
            table
                .unique("source_identifier")
                .name("publications_source_identifier_key");
            table
                .index("sort_title")
                .name("publications_sort_title_idx");
            table
                .index("created_at")
                .name("publications_created_at_idx");
            table
                .index("updated_at")
                .name("publications_updated_at_idx");
        })
        .await?;

    tx.schema()
        .create("contributors", |table| {
            table.uuid("id").primary();
            table.text("name");
            table.text("sort_name").nullable();
            table.timestamp_tz("created_at").use_current();
        })
        .await?;

    tx.schema()
        .create("publication_contributors", |table| {
            table
                .foreign_uuid("publication_id")
                .references("publications")
                .cascade_on_delete()
                .name("publication_contributors_publication_id_fkey");
            table
                .foreign_uuid("contributor_id")
                .references("contributors")
                .cascade_on_delete()
                .name("publication_contributors_contributor_id_fkey");
            table.text("role");
            table.integer("position").nullable();
            table.primary(["publication_id", "contributor_id", "role"]);
            table
                .index("publication_id")
                .name("publication_contributors_publication_id_idx");
            table
                .index("contributor_id")
                .name("publication_contributors_contributor_id_idx");
        })
        .await?;

    tx.schema()
        .create("assets", |table| {
            table.uuid("id").primary();
            table
                .foreign_uuid("publication_id")
                .references("publications")
                .cascade_on_delete()
                .name("assets_publication_id_fkey");
            table.text("kind");
            table.text("storage_path");
            table.text("media_type");
            table.big_integer("byte_size").nullable();
            table.text("partial_md5").nullable();
            table.integer("width").nullable();
            table.integer("height").nullable();
            table.text("original_filename").nullable();
            table.timestamp_tz("created_at").use_current();
            table
                .index("publication_id")
                .name("assets_publication_id_idx");
            table.index("kind").name("assets_kind_idx");
            table.index("partial_md5").name("assets_partial_md5_idx");
        })
        .await?;

    tx.schema()
        .create("reading_progress", |table| {
            table
                .foreign_uuid("user_id")
                .references("users")
                .cascade_on_delete()
                .name("reading_progress_user_id_fkey");
            table.text("document");
            table.text("progress");
            table.double("percentage");
            table.text("device");
            table.text("device_id").nullable();
            table.timestamp_tz("updated_at").use_current();
            table.primary(["user_id", "document"]);
            table
                .index("updated_at")
                .name("reading_progress_updated_at_idx");
        })
        .await?;

    // The schema builder's enumeration column is varchar on PostgreSQL.
    // Papyrd's queries use the native permission type.
    tx.query(
        r#"
        create type permission as enum (
            'user.permissions.edit',
            'publication.upload',
            'publication.delete',
            'user.invites.create'
        );

        create table user_permissions (
            user_id uuid not null references users (id) on delete cascade,
            permission permission not null,
            granted_at timestamptz not null default now(),
            granted_by_user_id uuid references users (id) on delete set null,
            primary key (user_id, permission)
        );

        create index user_permissions_permission_idx on user_permissions (permission);
        create index user_permissions_granted_by_user_id_idx on user_permissions (granted_by_user_id);
        "#,
    )
    .unprepared()
    .await?;

    tx.schema()
        .create("signup_invites", |table| {
            table
                .uuid("id")
                .primary()
                .default(db::raw!("gen_random_uuid()"));
            table.text("invite_key");
            table.text("note").nullable();
            table
                .foreign_uuid("created_by_user_id")
                .nullable()
                .references("users")
                .null_on_delete()
                .name("signup_invites_created_by_user_id_fkey");
            table.timestamp_tz("created_at").use_current();
            table.timestamp_tz("expires_at");
            table.timestamp_tz("revoked_at").nullable();
            table.timestamp_tz("used_at").nullable();
            table
                .foreign_uuid("used_by_user_id")
                .nullable()
                .references("users")
                .null_on_delete()
                .name("signup_invites_used_by_user_id_fkey");
            table
                .unique("invite_key")
                .name("signup_invites_invite_key_key");
            table.check(
                "signup_invites_note_not_blank",
                db::raw!("note is null or length(btrim(note)) > 0"),
            );
            table
                .index("created_by_user_id")
                .name("signup_invites_created_by_user_id_idx");
            table
                .index("used_by_user_id")
                .name("signup_invites_used_by_user_id_idx");
        })
        .await?;

    tx.query(
        "create index signup_invites_open_idx on signup_invites (expires_at, created_at)
         where revoked_at is null and used_at is null",
    )
    .unprepared()
    .await?;

    Ok(())
}
