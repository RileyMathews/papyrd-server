use laravel::{
    db::{self, Condition},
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
    pub fn open() -> Condition {
        Self::revoked_at.is_null()
            & Self::used_at.is_null()
            & Self::expires_at.expr().gt(db::raw!("now()"))
    }
}
