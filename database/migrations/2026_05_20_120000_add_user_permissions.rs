use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    if !crate::legacy::applied(tx, 20260520120000).await? {
        tx.query(include_str!(
            "../../migrations/20260520120000_add_user_permissions.sql"
        ))
        .unprepared()
        .await?;
    }
    Ok(())
}
