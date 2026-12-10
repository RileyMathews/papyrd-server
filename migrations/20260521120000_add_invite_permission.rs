use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    super::super::adopt_sqlx_migration(
        tx,
        20260521120000,
        include_str!("20260521120000_add_invite_permission.sql"),
    )
    .await
}
