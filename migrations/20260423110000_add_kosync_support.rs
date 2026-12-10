use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    super::super::adopt_sqlx_migration(
        tx,
        20260423110000,
        include_str!("20260423110000_add_kosync_support.sql"),
    )
    .await
}
