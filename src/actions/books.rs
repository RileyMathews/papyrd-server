use uuid::Uuid;

use crate::{config::Papyrd, repositories::publications};

pub(crate) async fn delete(publication_id: Uuid) -> laravel::Result<()> {
    let config = laravel::config();
    let media_root = &config.section::<Papyrd>().media_root;
    let asset_paths = publications::delete_publication(publication_id).await?;
    for asset_path in asset_paths {
        let absolute_path = media_root.join(asset_path);
        if let Err(error) = tokio::fs::remove_file(&absolute_path).await
            && error.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(path = %absolute_path.display(), error = ?error, "failed to remove publication asset");
        }
    }
    Ok(())
}
