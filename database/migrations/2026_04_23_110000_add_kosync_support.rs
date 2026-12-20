use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    if !crate::legacy::applied(tx, 20260423110000).await? {
        tx.query(include_str!(
            "../../migrations/20260423110000_add_kosync_support.sql"
        ))
        .unprepared()
        .await?;
    }
    Ok(())
}
