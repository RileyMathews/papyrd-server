use laravel::auth::Authorizable;
use serde::Serialize;

use crate::models::{PublicationPolicy, SignupInvitePolicy, UserPolicy, user::User};

#[derive(Clone, Copy, Debug, Serialize)]
pub struct NavView {
    pub can_edit_permissions: bool,
    pub can_invite_users: bool,
    pub can_upload_publications: bool,
    pub can_delete_publications: bool,
}

impl NavView {
    pub async fn for_user(user: &User) -> laravel::Result<Self> {
        Ok(Self {
            can_edit_permissions: user.can(UserPolicy::manage_permissions, ()).await?,
            can_invite_users: user.can(SignupInvitePolicy::manage, ()).await?,
            can_upload_publications: user.can(PublicationPolicy::upload, ()).await?,
            can_delete_publications: user.can(PublicationPolicy::delete, ()).await?,
        })
    }
}
