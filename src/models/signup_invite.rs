use laravel::{
    db::{self, Builder, col},
    model::model,
    time::Timestamp,
};
use uuid::Uuid;

#[model]
pub struct SignupInvite {
    pub id: Uuid,
    #[serde(skip)]
    pub invite_key: String,
    pub note: Option<String>,
    pub created_by_user_id: Option<Uuid>,
    pub created_at: Timestamp,
    pub expires_at: Timestamp,
    pub revoked_at: Option<Timestamp>,
    pub used_at: Option<Timestamp>,
    pub used_by_user_id: Option<Uuid>,
}

impl SignupInvite {
    pub fn open() -> Builder {
        db::table("signup_invites").filter(
            col("signup_invites.revoked_at").is_null()
                & col("signup_invites.used_at").is_null()
                & col("signup_invites.expires_at").gt(db::raw!("now()")),
        )
    }
}
