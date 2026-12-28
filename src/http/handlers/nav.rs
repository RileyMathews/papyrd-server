use crate::{
    models::user::User,
    permissions::{Permission, PermissionSet},
    repositories::user_permissions,
};

#[derive(Clone, Copy, Debug, Serialize)]
pub struct NavView {
    pub can_edit_permissions: bool,
    pub can_invite_users: bool,
    pub can_upload_publications: bool,
    pub can_delete_publications: bool,
}

impl NavView {
    pub async fn for_user(user: &User) -> laravel::Result<Self> {
        let permissions = user_permissions::permission_set_for_user(user.id).await?;
        Ok(Self::from_permissions(&permissions))
    }

    pub fn from_permissions(permissions: &PermissionSet) -> Self {
        Self {
            can_edit_permissions: permissions.contains(Permission::UserPermissionsEdit),
            can_invite_users: permissions.contains(Permission::UserInvitesCreate),
            can_upload_publications: permissions.contains(Permission::PublicationUpload),
            can_delete_publications: permissions.contains(Permission::PublicationDelete),
        }
    }
}
use serde::Serialize;
