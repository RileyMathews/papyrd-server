use laravel::db::{self, col, values};
use uuid::Uuid;

use crate::{
    models::user::User,
    permissions::{Permission, PermissionSet},
};

pub async fn permission_set_for_user(user_id: Uuid) -> laravel::Result<PermissionSet> {
    let permissions = db::table("user_permissions")
        .filter(col("user_id").eq(user_id))
        .pluck::<String>("permission")
        .await?;

    Ok(PermissionSet::new(
        permissions
            .iter()
            .filter_map(|value| Permission::parse(value)),
    ))
}

pub async fn grant_permissions(
    user_id: Uuid,
    permissions: &[Permission],
    granted_by_user_id: Uuid,
) -> laravel::Result<()> {
    let rows: Vec<_> = permissions
        .iter()
        .map(|permission| {
            values! {
                user_id: user_id,
                permission: permission.as_str(),
                granted_by_user_id: granted_by_user_id,
            }
        })
        .collect();
    db::table("user_permissions").insert_or_ignore(rows).await?;
    Ok(())
}

pub async fn set_permissions_for_user(
    user_id: Uuid,
    permissions: &[Permission],
    granted_by_user_id: Uuid,
) -> laravel::Result<bool> {
    db::transaction(async |_| {
        let user = User::query()
            .filter(User::id.eq(user_id))
            .lock_for_update()
            .value(User::id)
            .await?;
        if user.is_none() {
            return Ok(false);
        }

        db::table("user_permissions")
            .filter(col("user_id").eq(user_id))
            .delete()
            .await?;
        grant_permissions(user_id, permissions, granted_by_user_id).await?;
        Ok(true)
    })
    .await
}
