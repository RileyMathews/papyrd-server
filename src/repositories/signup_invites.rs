use laravel::db::{self, Builder, col};

pub fn open() -> Builder {
    db::table("signup_invites").filter(
        col("signup_invites.revoked_at").is_null()
            & col("signup_invites.used_at").is_null()
            & col("signup_invites.expires_at").gt(db::raw!("now()")),
    )
}
