use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    super::super::adopt_sqlx_migration(
        tx,
        20260521120100,
        include_str!("20260521120100_create_signup_invites.sql"),
    )
    .await
}
