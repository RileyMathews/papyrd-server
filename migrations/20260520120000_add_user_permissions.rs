use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    super::super::adopt_sqlx_migration(
        tx,
        20260520120000,
        include_str!("20260520120000_add_user_permissions.sql"),
    )
    .await
}
