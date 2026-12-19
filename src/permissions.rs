use std::collections::HashSet;

use laravel::db::{self, col, values};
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
        let permissions = db::table("user_permissions")
            .filter(col("user_id").eq(user_id))
            .pluck::<String>("permission")
            .await?
            .iter()
            .filter_map(|value| Permission::parse(value))
            .collect();
        Ok(Self { permissions })
    }

    pub async fn grant(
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
