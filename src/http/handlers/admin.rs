use axum::{
    extract::{Path, Query},
    response::Redirect,
};
use axum_extra::extract::Form;
use laravel::{
    auth::Auth,
    container::Inject,
    db::{self, values},
    http::{IntoResponse, Response},
    model::create,
    time::Timestamp,
    view::{data, view},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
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

    pub async fn index(auth: Auth<User>) -> laravel::Result<Response> {
        let Some(current_user) = auth.user().await? else {
            return Ok(Redirect::to("/login").into_response());
        };
        let current_permissions =
            user_permissions::permission_set_for_user(current_user.id).await?;
        current_permissions.require(Permission::UserPermissionsEdit)?;
        let nav = NavView::from_permissions(&current_permissions);

        let users = User::query()
            .order_by(db::raw!("lower(username)").asc())
            .order_by(User::created_at.asc())
            .get()
            .await?;
        let users: Vec<_> = users
            .into_iter()
            .map(|user| {
                json!({
                    "id": user.id,
                    "username": user.username,
                    "created_at": user.created_at.strftime("%Y-%m-%d").to_string(),
                })
            })
            .collect();
        Ok(view(
            "pages.admin_users",
            data! { users, nav, active_nav => "admin" },
        )
        .into_response())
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

    #[derive(Deserialize)]
    pub struct PermissionQuery {
        saved: Option<String>,
    }

    #[derive(Deserialize)]
    pub struct PermissionForm {
        #[serde(default)]
        permissions: Vec<String>,
    }

    pub async fn edit(
        Path(user_id): Path<Uuid>,
        Query(query): Query<PermissionQuery>,
        auth: Auth<User>,
    ) -> laravel::Result<Response> {
        let Some(current_user) = auth.user().await? else {
            return Ok(Redirect::to("/login").into_response());
        };
        let current_permissions =
            user_permissions::permission_set_for_user(current_user.id).await?;
        current_permissions.require(Permission::UserPermissionsEdit)?;
        let nav = NavView::from_permissions(&current_permissions);

        let Some(user) = User::find(user_id).await? else {
            return Ok(Redirect::to("/admin/users").into_response());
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
        Path(user_id): Path<Uuid>,
        auth: Auth<User>,
        Form(form): Form<PermissionForm>,
    ) -> laravel::Result<Response> {
        let Some(current_user) = auth.user().await? else {
            return Ok(Redirect::to("/login").into_response());
        };
        let current_permissions =
            user_permissions::permission_set_for_user(current_user.id).await?;
        current_permissions.require(Permission::UserPermissionsEdit)?;

        if !User::query().filter(User::id.eq(user_id)).exists().await? {
            return Ok(Redirect::to("/admin/users").into_response());
        }
        let permissions = parse_permissions(&form.permissions)?;
        if !user_permissions::set_permissions_for_user(user_id, &permissions, current_user.id)
            .await?
        {
            return Ok(Redirect::to("/admin/users").into_response());
        }

        let location = format!("/admin/users/{user_id}/permissions/edit?saved=1");
        Ok(Redirect::to(&location).into_response())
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

    #[cfg(test)]
    mod tests {
        use axum::{
            body::Body,
            extract::FromRequest,
            http::{Request, header::CONTENT_TYPE},
        };

        use super::*;

        #[tokio::test]
        async fn permission_form_deserializes_single_checkbox_value() {
            let request = Request::builder()
                .method("POST")
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("permissions=user.permissions.edit"))
                .unwrap();

            let Form(form) = Form::<PermissionForm>::from_request(request, &())
                .await
                .unwrap();

            assert_eq!(form.permissions, vec!["user.permissions.edit"]);
        }
    }
}

pub mod invites {
    use super::*;

    #[derive(Serialize)]
    struct InviteView {
        id: Uuid,
        link: String,
        note: Option<String>,
        created_by: String,
        expires_at: String,
    }

    #[derive(Deserialize)]
    pub struct InvitesQuery {
        created: Option<String>,
        expired: Option<String>,
    }

    #[derive(Deserialize)]
    pub struct InviteForm {
        note: Option<String>,
    }

    pub async fn index(
        Query(query): Query<InvitesQuery>,
        auth: Auth<User>,
    ) -> laravel::Result<Response> {
        let Some((_current_user, nav)) = invite_admin_context(&auth).await? else {
            return Ok(Redirect::to("/login").into_response());
        };

        let rows = db::table("signup_invites")
            .filter(SignupInvite::open())
            .left_join("users", SignupInvite::created_by_user_id.eq(User::id))
            .select((
                SignupInvite::id,
                SignupInvite::invite_key,
                SignupInvite::note,
                SignupInvite::expires_at,
                User::username,
            ))
            .order_by(SignupInvite::created_at.desc())
            .get::<(Uuid, String, Option<String>, Timestamp, Option<String>)>()
            .await?;
        let invites: Vec<_> = rows
            .into_iter()
            .map(|(id, key, note, expires_at, username)| InviteView {
                id,
                link: format!("/register?invite={key}"),
                note,
                created_by: username.unwrap_or_else(|| "Deleted user".to_owned()),
                expires_at: expires_at.strftime("%Y-%m-%d %H:%M UTC").to_string(),
            })
            .collect();
        Ok(view(
            "pages.admin_invites",
            data! {
                invites,
                created => query.created.is_some(),
                expired => query.expired.is_some(),
                nav,
                active_nav => "invites",
            },
        )
        .into_response())
    }

    pub async fn store(
        state: Inject<AppState>,
        auth: Auth<User>,
        Form(form): Form<InviteForm>,
    ) -> laravel::Result<Response> {
        let Some((current_user, _nav)) = invite_admin_context(&auth).await? else {
            return Ok(Redirect::to("/login").into_response());
        };

        let note = normalize_note(form.note.as_deref());
        let expires_at = Timestamp::now().checked_add(std::time::Duration::from_secs(
            state.invite_expiration_seconds() as u64,
        ))?;
        create!(SignupInvite {
            invite_key: Uuid::new_v4().simple().to_string(),
            note,
            created_by_user_id: current_user.id,
            expires_at,
        })
        .await?;

        Ok(Redirect::to("/admin/invites?created=1").into_response())
    }

    pub async fn destroy(
        Path(invite_id): Path<Uuid>,
        auth: Auth<User>,
    ) -> laravel::Result<Response> {
        let Some((_current_user, _nav)) = invite_admin_context(&auth).await? else {
            return Ok(Redirect::to("/login").into_response());
        };

        SignupInvite::query()
            .filter(SignupInvite::open() & SignupInvite::id.eq(invite_id))
            .update_values(values! { revoked_at: db::raw!("now()") })
            .await?;

        Ok(Redirect::to("/admin/invites?expired=1").into_response())
    }

    async fn invite_admin_context(auth: &Auth<User>) -> laravel::Result<Option<(User, NavView)>> {
        let Some(current_user) = auth.user().await? else {
            return Ok(None);
        };
        let current_permissions =
            user_permissions::permission_set_for_user(current_user.id).await?;
        current_permissions.require(Permission::UserInvitesCreate)?;
        let nav = NavView::from_permissions(&current_permissions);

        Ok(Some((current_user, nav)))
    }

    fn normalize_note(value: Option<&str>) -> Option<String> {
        value
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    }
}
