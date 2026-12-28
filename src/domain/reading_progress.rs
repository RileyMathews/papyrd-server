use laravel::{
    db::{self, FromRow, col, excluded, values},
    time::Timestamp,
};
use uuid::Uuid;

#[derive(FromRow)]
pub struct ReadingProgress {
    pub progress: String,
    pub percentage: f64,
    pub device: String,
    pub device_id: Option<String>,
    pub updated_at: Timestamp,
}

impl ReadingProgress {
    pub async fn find(user_id: Uuid, document: &str) -> laravel::Result<Option<Self>> {
        db::table("reading_progress")
            .select([
                "progress",
                "percentage",
                "device",
                "device_id",
                "updated_at",
            ])
            .filter(col("user_id").eq(user_id) & col("document").eq(document))
            .first::<Self>()
            .await
    }

    pub async fn save(
        user_id: Uuid,
        document: &str,
        progress: &str,
        percentage: f64,
        device: &str,
        device_id: Option<&str>,
    ) -> laravel::Result<Timestamp> {
        let device_id = device_id.filter(|value| !value.trim().is_empty());
        db::transaction(async |_| {
            let table = db::table("reading_progress");
            table
                .upsert(
                    values! {
                        user_id: user_id,
                        document: document,
                        progress: progress,
                        percentage: percentage,
                        device: device,
                        device_id: device_id,
                    },
                    ["user_id", "document"],
                    values! {
                        progress: excluded("progress"),
                        percentage: excluded("percentage"),
                        device: excluded("device"),
                        device_id: excluded("device_id"),
                        updated_at: db::raw!("CURRENT_TIMESTAMP"),
                    },
                )
                .await?;

            table
                .filter(col("user_id").eq(user_id) & col("document").eq(document))
                .value::<Timestamp>("updated_at")
                .await?
                .ok_or_else(|| {
                    laravel::Error::msg("Reading progress timestamp missing after upsert")
                })
        })
        .await
    }
}
