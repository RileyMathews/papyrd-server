use laravel::{
    Error,
    db::{Transaction, query},
};
use sha2::{Digest, Sha384};

// SQLx stores SHA-384 of the exact file contents, including line endings.
const RELEASED: &[(i64, &[u8])] = &[
    (
        20260420120000,
        include_bytes!("../migrations/20260420120000_create_users.sql"),
    ),
    (
        20260420143000,
        include_bytes!("../migrations/20260420143000_create_publications.sql"),
    ),
    (
        20260423110000,
        include_bytes!("../migrations/20260423110000_add_kosync_support.sql"),
    ),
    (
        20260520120000,
        include_bytes!("../migrations/20260520120000_add_user_permissions.sql"),
    ),
    (
        20260521120000,
        include_bytes!("../migrations/20260521120000_add_invite_permission.sql"),
    ),
    (
        20260521120100,
        include_bytes!("../migrations/20260521120100_create_signup_invites.sql"),
    ),
];

async fn has_history(tx: &mut Transaction<'_>) -> laravel::Result<bool> {
    tx.query("select to_regclass('_sqlx_migrations') is not null")
        .scalar()
        .await?
        .ok_or_else(|| Error::msg("Could not determine whether SQLx history exists"))
}

pub async fn validate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    if !has_history(tx).await? {
        let existing: Option<String> = tx
            .query(
                "select name
                 from unnest(array[
                     'users', 'publications', 'contributors', 'publication_contributors',
                     'assets', 'reading_progress', 'user_permissions', 'signup_invites'
                 ]) as tables(name)
                 where to_regclass(name) is not null
                 limit 1",
            )
            .scalar()
            .await?;
        if let Some(table) = existing {
            return Err(Error::msg(format!(
                "Missing _sqlx_migrations history for existing Papyrd table {table}"
            )));
        }
        return Ok(());
    }

    let history = tx
        .query("select version, success, checksum from _sqlx_migrations order by version")
        .select()
        .await?;
    for row in history {
        let version: i64 = row.try_get("version")?;
        verify(
            version,
            row.try_get("success")?,
            &row.try_get::<Vec<u8>>("checksum")?,
        )?;
    }
    Ok(())
}

pub async fn applied(tx: &mut Transaction<'_>, version: i64) -> laravel::Result<bool> {
    // Once the validation migration is recorded, an absent SQLx table means a fresh install.
    if !has_history(tx).await? {
        return Ok(false);
    }
    let row = query!(
        tx,
        "select success, checksum from _sqlx_migrations where version = {version}"
    )
    .select_one()
    .await?;
    let Some(row) = row else {
        return Ok(false);
    };
    verify(
        version,
        row.try_get("success")?,
        &row.try_get::<Vec<u8>>("checksum")?,
    )?;
    Ok(true)
}

fn verify(version: i64, success: bool, checksum: &[u8]) -> laravel::Result<()> {
    let Some((_, sql)) = RELEASED.iter().find(|(released, _)| *released == version) else {
        return Err(Error::msg(format!("Unknown SQLx migration {version}")));
    };
    if !success {
        return Err(Error::msg(format!(
            "SQLx migration {version} was unsuccessful"
        )));
    }
    if checksum != Sha384::digest(sql).as_slice() {
        return Err(Error::msg(format!(
            "SQLx migration {version} checksum mismatch"
        )));
    }
    Ok(())
}
