use laravel::{
    auth::{Authenticatable, policy},
    hash::PasswordHash,
    model::model,
    time::Timestamp,
};
use uuid::Uuid;

use crate::{permissions::Permission, repositories::user_permissions};

#[model]
pub struct User {
    pub id: Uuid,
    pub username: String,
    pub normalized_username: String,
    #[serde(skip)]
    pub password_hash: PasswordHash,
    #[serde(skip)]
    pub kosync_userkey_hash: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Authenticatable for User {
    type Id = Uuid;

    fn auth_id(&self) -> Uuid {
        self.id
    }

    fn auth_password(&self) -> Option<&PasswordHash> {
        Some(&self.password_hash)
    }

    fn remember_token(&self) -> Option<&str> {
        None
    }
}

impl User {
    pub(crate) async fn has_permission(&self, permission: Permission) -> laravel::Result<bool> {
        let permissions =
            laravel::once_for(self.id, user_permissions::permission_set_for_user).await?;
        Ok(permissions.contains(permission))
    }
}

pub struct UserPolicy;

#[policy]
impl UserPolicy {
    pub async fn manage_permissions(user: &User) -> laravel::Result<bool> {
        user.has_permission(Permission::UserPermissionsEdit).await
    }
}
