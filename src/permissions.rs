use std::collections::HashSet;

use laravel::db::{self, Json, Transaction};
use uuid::Uuid;

use crate::error::AppError;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Permission {
    UserPermissionsEdit,
    UserInvitesCreate,
    PublicationUpload,
    PublicationDelete,
}

impl Permission {
    pub const ALL: [Self; 4] = [
        Self::UserPermissionsEdit,
        Self::UserInvitesCreate,
        Self::PublicationUpload,
        Self::PublicationDelete,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::UserPermissionsEdit => "user.permissions.edit",
            Self::UserInvitesCreate => "user.invites.create",
            Self::PublicationUpload => "publication.upload",
            Self::PublicationDelete => "publication.delete",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::UserPermissionsEdit => "Edit user permissions",
            Self::UserInvitesCreate => "Invite users",
            Self::PublicationUpload => "Upload books",
            Self::PublicationDelete => "Delete books",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::UserPermissionsEdit => "View users and change their assigned permissions.",
            Self::UserInvitesCreate => "Create and revoke one-time signup invitation links.",
            Self::PublicationUpload => "Upload EPUB files through the web form.",
            Self::PublicationDelete => "Remove books and their stored files from the catalog.",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "user.permissions.edit" => Some(Self::UserPermissionsEdit),
            "user.invites.create" => Some(Self::UserInvitesCreate),
            "publication.upload" => Some(Self::PublicationUpload),
            "publication.delete" => Some(Self::PublicationDelete),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct PermissionSet {
    permissions: HashSet<Permission>,
}

impl PermissionSet {
    pub async fn for_user(user_id: Uuid) -> laravel::Result<Self> {
        let rows = db::query!(
            "select permission::text as permission from user_permissions where user_id = {user_id}",
        )
        .select()
        .await?;

        let mut permissions = HashSet::new();
        for row in rows {
            let value: String = row.try_get("permission")?;
            permissions.extend(Permission::parse(&value));
        }
        Ok(Self { permissions })
    }

    pub async fn grant(
        tx: &mut Transaction<'_>,
        user_id: Uuid,
        permissions: &[Permission],
        granted_by_user_id: Uuid,
    ) -> laravel::Result<()> {
        let values = Json(
            permissions
                .iter()
                .map(|permission| permission.as_str())
                .collect::<Vec<_>>(),
        );
        db::query!(
            tx,
            "insert into user_permissions (user_id, permission, granted_by_user_id)
             select {user_id}, permissions.permission::permission, {granted_by_user_id}
             from jsonb_array_elements_text({values}::jsonb) as permissions(permission)
             on conflict do nothing",
        )
        .insert()
        .await?;
        Ok(())
    }

    pub fn contains(&self, permission: Permission) -> bool {
        self.permissions.contains(&permission)
    }

    pub fn require(&self, permission: Permission) -> Result<(), AppError> {
        if self.contains(permission) {
            Ok(())
        } else {
            Err(AppError::Forbidden)
        }
    }
}
