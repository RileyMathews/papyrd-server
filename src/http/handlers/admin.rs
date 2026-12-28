use laravel::{
    db::{self, FromRow, values},
    model::create,
    prelude::*,
    time::Timestamp,
    view::View,
};
use serde::Serialize;
use uuid::Uuid;

use crate::{
    models::{signup_invite::SignupInvite, user::User},
    permissions::{Permission, PermissionSet},
    repositories::user_permissions,
    state::AppState,
};

use super::nav::NavView;

pub mod users {
    use super::*;

    #[derive(FromRow, Serialize)]
    struct ListedUser {
        id: Uuid,
        username: String,
        created_at: Timestamp,
    }

    pub async fn index(Authenticated(current_user): Authenticated<User>) -> laravel::Result<View> {
        let current_permissions =
            user_permissions::permission_set_for_user(current_user.id).await?;
        current_permissions.require(Permission::UserPermissionsEdit)?;
        let nav = NavView::from_permissions(&current_permissions);

        let users = db::table("users")
            .select((User::id, User::username, User::created_at))
            .order_by(db::raw!("lower(username)").asc())
            .order_by(User::created_at.asc())
            .get::<ListedUser>()
            .await?;
        Ok(view(
            "pages.admin_users",
            data! { users, nav, active_nav => "admin" },
        ))
    }
}

pub mod permissions {
    use super::*;

    #[derive(Serialize)]
    struct PermissionOptionView {
        value: &'static str,
        label: &'static str,
        description: &'static str,
        checked: bool,
    }

    #[laravel::query]
    pub struct PermissionQuery {
        saved: Option<String>,
    }

    #[laravel::input]
    #[validate(authenticated)]
    pub struct PermissionForm {
        #[serde(default)]
        permissions: Vec<String>,
    }

    pub async fn edit(
        Authenticated(current_user): Authenticated<User>,
        Params(user_id): Params<Uuid>,
        Query(query): Query<PermissionQuery>,
    ) -> laravel::Result<Response> {
        let current_permissions =
            user_permissions::permission_set_for_user(current_user.id).await?;
        current_permissions.require(Permission::UserPermissionsEdit)?;
        let nav = NavView::from_permissions(&current_permissions);

        let Some(user) = User::find(user_id).await? else {
            return Ok(redirect!(users::index).status(303).into_response());
        };
        let active_permissions = user_permissions::permission_set_for_user(user.id).await?;
        let permission_options = permission_options(&active_permissions);
        Ok(view(
            "pages.admin_user_permissions",
            data! {
                user_id,
                username => user.username,
                permission_options,
                saved => query.saved.is_some(),
                nav,
                active_nav => "admin",
            },
        )
        .into_response())
    }

    pub async fn update(
        Authenticated(current_user): Authenticated<User>,
        Params(user_id): Params<Uuid>,
        request: Request,
    ) -> laravel::Result<Redirect> {
        let current_permissions =
            user_permissions::permission_set_for_user(current_user.id).await?;
        current_permissions.require(Permission::UserPermissionsEdit)?;

        if !User::query().filter(User::id.eq(user_id)).exists().await? {
            return Ok(redirect!(users::index).status(303));
        }
        let permissions = submitted_permissions(&request).await?;
        if !user_permissions::set_permissions_for_user(user_id, &permissions, current_user.id)
            .await?
        {
            return Ok(redirect!(users::index).status(303));
        }

        Ok(redirect!(edit, user = user_id, saved = 1).status(303))
    }

    fn permission_options(active_permissions: &PermissionSet) -> Vec<PermissionOptionView> {
        Permission::ALL
            .iter()
            .copied()
            .map(|permission| PermissionOptionView {
                value: permission.as_str(),
                label: permission.label(),
                description: permission.description(),
                checked: active_permissions.contains(permission),
            })
            .collect()
    }

    async fn submitted_permissions(request: &Request) -> laravel::Result<Vec<Permission>> {
        // A form opened before the upgrade can still submit repeated, unbracketed fields.
        let legacy_values: Vec<_> = request
            .content()
            .filter(|_| {
                request
                    .header("content-type")
                    .is_some_and(|value| value.starts_with("application/x-www-form-urlencoded"))
            })
            .into_iter()
            .flat_map(|body| url::form_urlencoded::parse(body))
            .filter(|(key, _)| key == "permissions")
            .map(|(_, value)| value.into_owned())
            .collect();
        let values = if legacy_values.is_empty() {
            request.validate::<PermissionForm>().await?.permissions
        } else {
            legacy_values
        };
        parse_permissions(&values)
    }

    fn parse_permissions(values: &[String]) -> laravel::Result<Vec<Permission>> {
        let mut permissions = Vec::new();

        for value in values {
            let Some(permission) = Permission::parse(value) else {
                laravel::abort!(400, "Unknown permission selected.");
            };

            if !permissions.contains(&permission) {
                permissions.push(permission);
            }
        }

        Ok(permissions)
    }
}

pub mod invites {
    use super::*;

    #[derive(FromRow, Serialize)]
    struct ListedInvite {
        id: Uuid,
        invite_key: String,
        note: Option<String>,
        created_by: Option<String>,
        expires_at: Timestamp,
    }

    #[laravel::query]
    pub struct InvitesQuery {
        created: Option<String>,
        expired: Option<String>,
    }

    #[laravel::input]
    #[validate(authenticated)]
    pub struct InviteForm {
        note: Option<String>,
    }

    pub async fn index(
        Authenticated(user): Authenticated<User>,
        Query(query): Query<InvitesQuery>,
    ) -> laravel::Result<View> {
        let permissions = invite_permissions(&user).await?;
        let nav = NavView::from_permissions(&permissions);

        let invites = db::table("signup_invites")
            .filter(SignupInvite::open())
            .left_join("users", SignupInvite::created_by_user_id.eq(User::id))
            .select((
                SignupInvite::id,
                SignupInvite::invite_key,
                SignupInvite::note,
                SignupInvite::expires_at,
                User::username.expr().alias("created_by"),
            ))
            .order_by(SignupInvite::created_at.desc())
            .get::<ListedInvite>()
            .await?;
        Ok(view(
            "pages.admin_invites",
            data! {
                invites,
                created => query.created.is_some(),
                expired => query.expired.is_some(),
                nav,
                active_nav => "invites",
            },
        ))
    }

    pub async fn store(
        Authenticated(user): Authenticated<User>,
        state: Inject<AppState>,
        request: Request,
    ) -> laravel::Result<Redirect> {
        invite_permissions(&user).await?;
        let form: InviteForm = request.validate().await?;
        let note = form
            .note
            .as_deref()
            .map(str::trim)
            .filter(|note| !note.is_empty());
        let expires_at = laravel::now().checked_add(std::time::Duration::from_secs(
            state.invite_expiration_seconds() as u64,
        ))?;
        create!(SignupInvite {
            invite_key: Uuid::new_v4().simple().to_string(),
            note,
            created_by_user_id: user.id,
            expires_at,
        })
        .await?;

        Ok(redirect!(index, created = 1).status(303))
    }

    pub async fn destroy(
        Authenticated(user): Authenticated<User>,
        Params(invite_id): Params<Uuid>,
    ) -> laravel::Result<Redirect> {
        invite_permissions(&user).await?;

        SignupInvite::query()
            .filter(SignupInvite::open() & SignupInvite::id.eq(invite_id))
            .update_values(values! { revoked_at: db::raw!("now()") })
            .await?;

        Ok(redirect!(index, expired = 1).status(303))
    }

    async fn invite_permissions(user: &User) -> laravel::Result<PermissionSet> {
        let permissions = user_permissions::permission_set_for_user(user.id).await?;
        permissions.require(Permission::UserInvitesCreate)?;
        Ok(permissions)
    }
}
