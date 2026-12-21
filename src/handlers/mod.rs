pub mod admin;
pub mod assets;
pub mod auth;
pub mod authors;
pub mod books;
pub mod kosync;
pub mod nav;
pub mod opds;
pub mod opds_v1;
pub mod upload;

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};

fn author_key_segment(key: &str) -> String {
    const ENCODE: &AsciiSet = &NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'.')
        .remove(b'_')
        .remove(b'~');
    utf8_percent_encode(key, ENCODE).to_string()
}
