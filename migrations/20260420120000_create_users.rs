use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    super::super::adopt_sqlx_migration(
        tx,
        20260420120000,
        include_str!("20260420120000_create_users.sql"),
    )
    .await
}
