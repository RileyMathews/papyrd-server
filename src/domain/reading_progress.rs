use laravel::{db::FromRow, time::Timestamp};

#[derive(FromRow)]
pub struct ReadingProgress {
    pub progress: String,
    pub percentage: f64,
    pub device: String,
    pub device_id: Option<String>,
    pub updated_at: Timestamp,
}
