use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // PostgreSQL allows adding an enum value in a transaction, but it cannot be
    // used until commit. The following wrapper runs in a separate transaction.
    if !crate::legacy::applied(tx, 20260521120000).await? {
        tx.query(include_str!(
            "../../migrations/20260521120000_add_invite_permission.sql"
        ))
        .unprepared()
        .await?;
    }
    Ok(())
}
