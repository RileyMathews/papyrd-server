use laravel::{Error, db::Transaction};

const LAST_SQLX_VERSION: i64 = 20260521120100;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    let has_sqlx_history = tx
        .query("select to_regclass('_sqlx_migrations') is not null")
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    if has_sqlx_history {
        let latest = tx
            .query("select version, success from _sqlx_migrations order by version desc limit 1")
            .select_one()
            .await?;
        let found = if let Some(row) = latest {
            let version: i64 = row.try_get("version")?;
            let success: bool = row.try_get("success")?;
            if version == LAST_SQLX_VERSION && success {
                // Laravel records the baseline in this same transaction.
                tx.query("drop table _sqlx_migrations").unprepared().await?;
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

    tx.query(
        r#"
        create extension if not exists pgcrypto;

        create table users (
            id uuid primary key default gen_random_uuid(),
            username text not null,
            normalized_username text not null,
            password_hash text not null,
            created_at timestamptz not null default now(),
            updated_at timestamptz not null default now(),
            kosync_userkey_hash text,
            constraint users_normalized_username_key unique (normalized_username)
        );

        create table publications (
            id uuid primary key,
            source_identifier text not null,
            title text not null,
            sort_title text,
            description text,
            language_code text,
            publisher text,
            published_on date,
            created_at timestamptz not null default now(),
            updated_at timestamptz not null default now(),
            constraint publications_source_identifier_key unique (source_identifier)
        );

        create index publications_sort_title_idx on publications (sort_title);
        create index publications_created_at_idx on publications (created_at);
        create index publications_updated_at_idx on publications (updated_at);

        create table contributors (
            id uuid primary key,
            name text not null,
            sort_name text,
            created_at timestamptz not null default now()
        );

        create table publication_contributors (
            publication_id uuid not null references publications (id) on delete cascade,
            contributor_id uuid not null references contributors (id) on delete cascade,
            role text not null,
            position integer,
            primary key (publication_id, contributor_id, role)
        );

        create index publication_contributors_publication_id_idx on publication_contributors (publication_id);
        create index publication_contributors_contributor_id_idx on publication_contributors (contributor_id);

        create table assets (
            id uuid primary key,
            publication_id uuid not null references publications (id) on delete cascade,
            kind text not null,
            storage_path text not null,
            media_type text not null,
            byte_size bigint,
            partial_md5 text,
            width integer,
            height integer,
            original_filename text,
            created_at timestamptz not null default now()
        );

        create index assets_publication_id_idx on assets (publication_id);
        create index assets_kind_idx on assets (kind);
        create index assets_partial_md5_idx on assets (partial_md5);

        create table reading_progress (
            user_id uuid not null references users (id) on delete cascade,
            document text not null,
            progress text not null,
            percentage double precision not null,
            device text not null,
            device_id text,
            updated_at timestamptz not null default now(),
            primary key (user_id, document)
        );

        create index reading_progress_updated_at_idx on reading_progress (updated_at);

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

        create table signup_invites (
            id uuid primary key default gen_random_uuid(),
            invite_key text not null unique,
            note text,
            created_by_user_id uuid references users (id) on delete set null,
            created_at timestamptz not null default now(),
            expires_at timestamptz not null,
            revoked_at timestamptz,
            used_at timestamptz,
            used_by_user_id uuid references users (id) on delete set null,
            constraint signup_invites_note_not_blank check (note is null or length(btrim(note)) > 0)
        );

        create index signup_invites_open_idx on signup_invites (expires_at, created_at)
        where revoked_at is null and used_at is null;

        create index signup_invites_created_by_user_id_idx on signup_invites (created_by_user_id);
        create index signup_invites_used_by_user_id_idx on signup_invites (used_by_user_id);
        "#,
    )
    .unprepared()
    .await?;

    Ok(())
}
