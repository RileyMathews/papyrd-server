use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    if !crate::legacy::applied(tx, 20260521120100).await? {
        tx.query(include_str!(
            "../../migrations/20260521120100_create_signup_invites.sql"
        ))
        .unprepared()
        .await?;
    }
    Ok(())
}
