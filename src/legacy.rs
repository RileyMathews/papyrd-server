use laravel::db::{Transaction, query};

pub async fn applied(tx: &mut Transaction<'_>, version: i64) -> laravel::Result<bool> {
    let has_history = tx
        .query("select to_regclass('_sqlx_migrations') is not null")
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    if !has_history {
        return Ok(false);
    }

    Ok(query!(
        tx,
        "select 1 from _sqlx_migrations where version = {version}"
    )
    .select_one()
    .await?
    .is_some())
}
