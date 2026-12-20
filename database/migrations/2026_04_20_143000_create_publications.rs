use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    if !crate::legacy::applied(tx, 20260420143000).await? {
        tx.query(include_str!(
            "../../migrations/20260420143000_create_publications.sql"
        ))
        .unprepared()
        .await?;
    }
    Ok(())
}
