use uuid::Uuid;

use crate::{repositories::publications, state::AppState};

pub(crate) async fn delete(state: &AppState, publication_id: Uuid) -> laravel::Result<()> {
    let asset_paths = publications::delete_publication(publication_id).await?;
    for asset_path in asset_paths {
        let absolute_path = state.media_root().join(asset_path);
        if let Err(error) = tokio::fs::remove_file(&absolute_path).await
            && error.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(path = %absolute_path.display(), error = ?error, "failed to remove publication asset");
        }
    }
    Ok(())
}
