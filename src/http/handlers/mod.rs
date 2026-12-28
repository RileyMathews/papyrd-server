pub mod admin;
pub mod assets;
pub mod authors;
pub mod books;
pub mod kosync;
mod nav;
pub mod opds;
pub mod opds_v1;
pub mod registrations;
pub mod sessions;

use laravel::http::{HeaderMap, StatusCode, header};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};

async fn require_opds_basic_auth(headers: &HeaderMap) -> laravel::Result<()> {
    if crate::auth::basic_auth_user(headers.get(header::AUTHORIZATION))
        .await?
        .is_none()
    {
        return Err(laravel::abort(StatusCode::UNAUTHORIZED)
            .with_header(header::WWW_AUTHENTICATE, "Basic realm=\"Papyrd\""));
    }

    Ok(())
}

fn author_key_segment(key: &str) -> String {
    const ENCODE: &AsciiSet = &NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'.')
        .remove(b'_')
        .remove(b'~');
    utf8_percent_encode(key, ENCODE).to_string()
}
