use laravel::storage;
use uuid::Uuid;

use crate::repositories::publications;

pub(crate) async fn delete(publication_id: Uuid) -> laravel::Result<()> {
    let media = storage::disk("media")?;
    let asset_paths = publications::delete_publication(publication_id).await?;
    for asset_path in asset_paths {
        if let Err(error) = media.delete(&asset_path).await {
            tracing::warn!(path = %asset_path, error = ?error, "failed to remove publication asset");
        }
    }
    Ok(())
}
