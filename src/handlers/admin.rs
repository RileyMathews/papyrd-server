use std::time::Duration;

use askama::Template;
use axum::{
    extract::{Path, Query},
    response::{Html, Redirect},
};
use axum_extra::extract::{Form, PrivateCookieJar};
use laravel::{
    container::Inject,
    db,
    http::{IntoResponse, Response},
    model::create,
    time::{Dates, Timestamp},
};
use serde::Deserialize;
use uuid::Uuid;

use crate::{
    auth::{self, SessionJar},
    error::AppError,
    handlers::nav::NavView,
    models::{signup_invite::SignupInvite, user::User},
    permissions::{Permission, PermissionSet},
    state::AppState,
};

#[derive(Template)]
#[template(path = "pages/admin_users.html")]
struct AdminUsersTemplate<'a> {
    users: &'a [User],
    nav: NavView,
    active_nav: &'static str,
}

#[derive(Template)]
#[template(path = "pages/admin_user_permissions.html")]
struct AdminUserPermissionsTemplate<'a> {
    user: &'a User,
    permission_options: Vec<PermissionOptionView>,
    saved: bool,
    nav: NavView,
    active_nav: &'static str,
}

#[derive(Template)]
#[template(path = "pages/admin_invites.html")]
struct AdminInvitesTemplate {
    invites: Vec<InviteView>,
    has_invites: bool,
    created: bool,
    expired: bool,
    nav: NavView,
    active_nav: &'static str,
}

struct PermissionOptionView {
    value: &'static str,
    label: &'static str,
    description: &'static str,
    checked: bool,
}

struct InviteView {
    id: Uuid,
    link: String,
    note: Option<String>,
    created_by: String,
    expires_at: String,
}

#[derive(Deserialize)]
pub struct PermissionQuery {
    saved: Option<String>,
}

#[derive(Deserialize)]
pub struct InvitesQuery {
    created: Option<String>,
    expired: Option<String>,
}

#[derive(Deserialize)]
pub struct PermissionForm {
    #[serde(default)]
    permissions: Vec<String>,
}

#[derive(Deserialize)]
pub struct InviteForm {
    note: Option<String>,
}

pub async fn users(SessionJar(jar): SessionJar) -> Result<Response, AppError> {
    let Some(current_user) = auth::current_user(&jar).await? else {
        return Ok(Redirect::to("/signin").into_response());
    };
    let current_permissions = PermissionSet::for_user(current_user.id).await?;
    current_permissions.require(Permission::UserPermissionsEdit)?;
    let nav = NavView::from_permissions(&current_permissions);

    let users = User::query()
        .order_by(db::raw!("lower(username)").asc())
        .order_by(User::created_at.asc())
        .get()
        .await?;
    let html = AdminUsersTemplate {
        users: &users,
        nav,
        active_nav: "admin",
    }
    .render()?;

    Ok(Html(html).into_response())
}

pub async fn edit_permissions_form(
    Path(user_id): Path<Uuid>,
    Query(query): Query<PermissionQuery>,
    SessionJar(jar): SessionJar,
) -> Result<Response, AppError> {
    let Some(current_user) = auth::current_user(&jar).await? else {
        return Ok(Redirect::to("/signin").into_response());
    };
    let current_permissions = PermissionSet::for_user(current_user.id).await?;
    current_permissions.require(Permission::UserPermissionsEdit)?;
    let nav = NavView::from_permissions(&current_permissions);

    let Some(user) = User::find(user_id).await? else {
        return Ok(Redirect::to("/admin/users").into_response());
    };
    let active_permissions = PermissionSet::for_user(user.id).await?;
    let permission_options = permission_options(&active_permissions);
    let html = AdminUserPermissionsTemplate {
        user: &user,
        permission_options,
        saved: query.saved.is_some(),
        nav,
        active_nav: "admin",
    }
    .render()?;

    Ok(Html(html).into_response())
}

pub async fn update_permissions(
    Path(user_id): Path<Uuid>,
    SessionJar(jar): SessionJar,
    Form(form): Form<PermissionForm>,
) -> Result<Response, AppError> {
    let Some(current_user) = auth::current_user(&jar).await? else {
        return Ok(Redirect::to("/signin").into_response());
    };
    let current_permissions = PermissionSet::for_user(current_user.id).await?;
    current_permissions.require(Permission::UserPermissionsEdit)?;

    let Some(user) = User::find(user_id).await? else {
        return Ok(Redirect::to("/admin/users").into_response());
    };
    let permissions = parse_permissions(&form.permissions)?;
    db::transaction(async |tx| {
        db::query!(tx, "select id from users where id = {user_id} for update")
            .select_one()
            .await?;
        db::query!(tx, "delete from user_permissions where user_id = {user_id}")
            .delete()
            .await?;
        PermissionSet::grant(tx, user_id, &permissions, current_user.id).await
    })
    .await?;

    let location = format!("/admin/users/{}/permissions?saved=1", user.id);
    Ok(Redirect::to(&location).into_response())
}

pub async fn invites(
    Query(query): Query<InvitesQuery>,
    SessionJar(jar): SessionJar,
) -> Result<Response, AppError> {
    let Some((_current_user, nav)) = invite_admin_context(&jar).await? else {
        return Ok(Redirect::to("/signin").into_response());
    };

    let rows = db::query!(
        "select invites.id, invites.invite_key, invites.note, invites.expires_at, users.username
         from signup_invites invites left join users on users.id = invites.created_by_user_id
         where invites.revoked_at is null and invites.used_at is null and invites.expires_at > now()
         order by invites.created_at desc",
    )
    .select()
    .await?;
    let mut invites = Vec::with_capacity(rows.len());
    for row in rows {
        let key: String = row.try_get("invite_key")?;
        let expires_at: Timestamp = row.try_get("expires_at")?;
        invites.push(InviteView {
            id: row.try_get("id")?,
            link: format!("/signup?invite={key}"),
            note: row.try_get("note")?,
            created_by: row
                .try_get::<Option<String>>("username")?
                .unwrap_or_else(|| "Deleted user".to_owned()),
            expires_at: expires_at.strftime("%Y-%m-%d %H:%M UTC").to_string(),
        });
    }
    let has_invites = !invites.is_empty();
    let html = AdminInvitesTemplate {
        invites,
        has_invites,
        created: query.created.is_some(),
        expired: query.expired.is_some(),
        nav,
        active_nav: "invites",
    }
    .render()?;

    Ok(Html(html).into_response())
}

pub async fn create_invite(
    state: Inject<AppState>,
    SessionJar(jar): SessionJar,
    Form(form): Form<InviteForm>,
) -> Result<Response, AppError> {
    let Some((current_user, _nav)) = invite_admin_context(&jar).await? else {
        return Ok(Redirect::to("/signin").into_response());
    };

    let note = normalize_note(form.note.as_deref());
    let expires_at = Timestamp::now()
        .checked_add(Duration::from_secs(state.invite_expiration_seconds() as u64))
        .map_err(laravel::Error::from)?;
    create!(SignupInvite {
        invite_key: Uuid::new_v4().simple().to_string(),
        note,
        created_by_user_id: current_user.id,
        created_at: Timestamp::now(),
        expires_at,
    })
    .await?;

    Ok(Redirect::to("/admin/invites?created=1").into_response())
}

pub async fn expire_invite(
    Path(invite_id): Path<Uuid>,
    SessionJar(jar): SessionJar,
) -> Result<Response, AppError> {
    let Some((_current_user, _nav)) = invite_admin_context(&jar).await? else {
        return Ok(Redirect::to("/signin").into_response());
    };

    db::query!(
        "update signup_invites set revoked_at = now() where id = {invite_id}
         and revoked_at is null and used_at is null and expires_at > now()",
    )
    .update()
    .await?;

    Ok(Redirect::to("/admin/invites?expired=1").into_response())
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

fn parse_permissions(values: &[String]) -> Result<Vec<Permission>, AppError> {
    let mut permissions = Vec::new();

    for value in values {
        let Some(permission) = Permission::parse(value) else {
            return Err(AppError::BadRequest("Unknown permission selected."));
        };

        if !permissions.contains(&permission) {
            permissions.push(permission);
        }
    }

    Ok(permissions)
}

async fn invite_admin_context(jar: &PrivateCookieJar) -> Result<Option<(User, NavView)>, AppError> {
    let Some(current_user) = auth::current_user(jar).await? else {
        return Ok(None);
    };
    let current_permissions = PermissionSet::for_user(current_user.id).await?;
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
