use std::io::{Cursor, Write};

use argon2::{Argon2, password_hash::PasswordHasher};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use laravel::{
    Application, http::client::Attachment, storage, stream::TryStreamExt,
    testing::MakesHttpRequests,
};
use papyrd::{
    auth::kosync_userkey,
    domain::reading_progress::ReadingProgress,
    kosync_hash::partial_md5,
    models::{asset::Asset, publication::Publication, signup_invite::SignupInvite, user::User},
    permissions::Permission,
    repositories::user_permissions,
    testing,
};
use serde_json::json;

#[tokio::test]
#[ignore = "requires a PostgreSQL test DATABASE_URL with permission to create databases"]
async fn browser_forms_register_users_and_handle_repeated_fields() -> laravel::Result<()> {
    let app = test_app()?;
    let media = app.scope(async || storage::fake("media")).await?;
    app.get("/register")
        .await
        .assert_ok()
        .assert_see("Create the server administrator");
    app.post("/register")
        .form([("username", "   "), ("password", "secret")])
        .await
        .assert_ok()
        .assert_see("Username is required.");
    app.post("/register")
        .form([("username", "Admin"), ("password", "secret")])
        .await
        .assert_redirect_to("/");

    let admin = user(&app, "admin").await?;
    app.get("/admin/users")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_see(&admin.created_at.strftime("%Y-%m-%d").to_string());
    app.get("/admin/invites")
        .acting_as(&admin)
        .await
        .assert_ok();
    app.post("/admin/invites")
        .acting_as(&admin)
        .form([("note", "  Reader invite  ")])
        .await
        .assert_redirect_to("/admin/invites?created=1");
    let invite = app
        .scope(async || SignupInvite::query().first_or_fail().await)
        .await?;
    assert_eq!(invite.note.as_deref(), Some("Reader invite"));
    app.get("/admin/invites")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_see(&format!("/register?invite={}", invite.invite_key))
        .assert_see(&invite.expires_at.strftime("%Y-%m-%d %H:%M UTC").to_string());
    app.get(format!("/register?invite={}", invite.invite_key))
        .await
        .assert_ok()
        .assert_see("Create your invited account");
    app.post("/register")
        .form([
            ("username", "Reader"),
            ("password", "secret"),
            ("invite", invite.invite_key.as_str()),
        ])
        .await
        .assert_redirect_to("/");
    app.get(format!("/register?invite={}", invite.invite_key))
        .await
        .assert_forbidden();
    let reader = user(&app, "reader").await?;

    let permissions_url = format!("/admin/users/{}/permissions", reader.id);
    app.get("/admin/users")
        .acting_as(&reader)
        .await
        .assert_forbidden();
    app.get(format!("{permissions_url}/edit"))
        .acting_as(&reader)
        .await
        .assert_forbidden();
    app.patch(&permissions_url)
        .acting_as(&reader)
        .form([("permissions", "unknown")])
        .await
        .assert_forbidden();
    app.get("/admin/invites")
        .acting_as(&reader)
        .await
        .assert_forbidden();
    app.post("/admin/invites")
        .acting_as(&reader)
        .form([("note", "Unauthorized invite")])
        .await
        .assert_forbidden();
    app.delete(format!("/admin/invites/{}", invite.id))
        .acting_as(&reader)
        .await
        .assert_forbidden();

    app.get(format!("{permissions_url}/edit"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_see("permissions[]");
    for field in ["permissions%5B%5D", "permissions"] {
        app.patch(&permissions_url)
            .acting_as(&admin)
            .header("content-type", "application/x-www-form-urlencoded")
            .body(format!(
                "{field}=publication.upload&{field}=publication.delete"
            ))
            .await
            .assert_redirect_to(format!("{permissions_url}/edit?saved=1"));
        let permissions = app
            .scope(async || user_permissions::permission_set_for_user(reader.id).await)
            .await?;
        assert!(permissions.contains(Permission::PublicationUpload));
        assert!(permissions.contains(Permission::PublicationDelete));
        app.get("/books/create")
            .acting_as(&reader)
            .await
            .assert_ok();
        app.patch(&permissions_url)
            .acting_as(&admin)
            .form([("other", "unused")])
            .await
            .assert_redirect_to(format!("{permissions_url}/edit?saved=1"));
        let permissions = app
            .scope(async || user_permissions::permission_set_for_user(reader.id).await)
            .await?;
        assert!(!permissions.contains(Permission::PublicationUpload));
        assert!(!permissions.contains(Permission::PublicationDelete));
    }

    app.get("/books")
        .acting_as(&reader)
        .await
        .assert_ok()
        .assert_dont_see("href=\"http://localhost/books/create\"")
        .assert_dont_see("href=\"http://localhost/admin/users\"")
        .assert_dont_see("href=\"http://localhost/admin/invites\"");
    app.get("/books/create")
        .acting_as(&reader)
        .await
        .assert_forbidden();
    app.post("/books")
        .acting_as(&reader)
        .form([("files", "invalid")])
        .await
        .assert_forbidden();
    app.get("/books/create")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_see("files[]");
    let epub = example_epub()?;
    let document = partial_md5(&epub);
    app.post("/books")
        .acting_as(&admin)
        .attach("files[]", Attachment::from_data(epub.clone(), "first.epub"))
        .attach("files[]", Attachment::from_data("not a zip", "second.epub"))
        .attach("epub", Attachment::from_data("not a zip", "legacy.epub"))
        .await
        .assert_ok()
        .assert_see("1 uploaded")
        .assert_see("2 failed")
        .assert_see_in_order(&[
            "first.epub",
            "Added to the catalog.",
            "second.epub",
            "legacy.epub",
        ]);
    let book = app
        .scope(async || Publication::query().first_or_fail().await)
        .await?;
    let cover = app
        .scope(async || {
            Asset::query()
                .filter(Asset::publication_id.eq(book.id) & Asset::kind.eq("cover_image"))
                .first_or_fail()
                .await
        })
        .await?;
    let epub_path = format!("epubs/{}.epub", book.id);
    app.scope(async || {
        media.assert_contents(&epub_path, &epub).await;
        media
            .assert_contents(&cover.storage_path, COVER_BYTES)
            .await;
    })
    .await;
    app.get("/books")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_see(&format!("/books/{}", book.id));
    app.get("/authors")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_see("/authors/jane%20doe");
    app.get("/authors/jane%20doe")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_see("Request Test Book");
    let book_url = format!("/books/{}", book.id);
    app.get(&book_url)
        .acting_as(&reader)
        .await
        .assert_ok()
        .assert_dont_see("Delete book");
    app.delete(&book_url)
        .acting_as(&reader)
        .await
        .assert_forbidden();
    let synced_at = app
        .scope(async || {
            ReadingProgress::save(admin.id, &document, "1", 0.5, "E-reader", None).await
        })
        .await?;
    app.get(&book_url)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_see("Request Test Book")
        .assert_see("Jane Doe</a> (author)")
        .assert_see("50% complete")
        .assert_see(&format!(
            "Last synced {} from E-reader",
            synced_at.strftime("%Y-%m-%d %H:%M UTC")
        ));
    let session = app
        .post("/login")
        .form([("username", "Admin"), ("password", "secret")])
        .await;
    session.assert_redirect_to("/");

    let legacy_hash = Argon2::default()
        .hash_password_with_salt(b"secret", b"test-legacy-salt")
        .unwrap()
        .to_string();
    app.scope(async || {
        User::query()
            .filter(User::id.eq(reader.id))
            .update()
            .password_hash(laravel::hash::PasswordHash::from(legacy_hash.as_str()))
            .await
    })
    .await?;
    let authorization = format!("Basic {}", STANDARD.encode("reader:secret"));
    let download_url = format!("{book_url}/download");
    let cover_url = format!("{book_url}/cover");
    for url in [&download_url, &cover_url] {
        app.get(url)
            .header("accept", "application/json")
            .await
            .assert_status(303)
            .assert_redirect_to("/login")
            .assert_header_missing("www-authenticate");
    }

    app.get(&download_url)
        .with_cookies_from(&session)
        .header("authorization", &authorization)
        .await
        .assert_ok()
        .assert_download("first.epub");
    app.get(&cover_url)
        .with_cookies_from(&session)
        .header("authorization", &authorization)
        .await
        .assert_ok()
        .assert_header("content-type", "image/png");
    assert_eq!(
        user(&app, "reader").await?.password_hash.as_str(),
        legacy_hash
    );

    app.get(&download_url)
        .header("authorization", &authorization)
        .await
        .assert_ok()
        .assert_download("first.epub");
    app.get(&cover_url)
        .header("authorization", &authorization)
        .await
        .assert_ok()
        .assert_header("content-type", "image/png");
    assert_ne!(
        user(&app, "reader").await?.password_hash.as_str(),
        legacy_hash
    );

    app.get("/opds")
        .with_cookies_from(&session)
        .await
        .assert_unauthorized()
        .assert_header("www-authenticate", "Basic realm=\"Papyrd\"");
    app.delete(&book_url)
        .acting_as(&admin)
        .await
        .assert_redirect_to("/books");
    app.scope(async || {
        media.assert_missing(&epub_path).await;
        media.assert_missing(&cover.storage_path).await;
    })
    .await;
    Ok(())
}

#[tokio::test]
#[ignore = "requires a PostgreSQL test DATABASE_URL with permission to create databases"]
async fn upload_removes_epub_if_cover_cannot_be_written() -> laravel::Result<()> {
    let app = test_app()?;
    let media = app.scope(async || storage::fake("media")).await?;
    app.scope(async || {
        media
            .put("covers", "a file blocking the covers directory")
            .await
    })
    .await?;
    app.post("/register")
        .form([("username", "Admin"), ("password", "secret")])
        .await
        .assert_redirect_to("/");
    let admin = user(&app, "admin").await?;

    app.post("/books")
        .acting_as(&admin)
        .attach(
            "files[]",
            Attachment::from_data(example_epub()?, "book.epub"),
        )
        .await
        .assert_status(500);

    app.scope(async || {
        assert!(media.directory_exists("epubs").await?);
        assert!(media.files("epubs").try_next().await?.is_none());
        assert!(!Publication::query().exists().await?);
        Ok(())
    })
    .await
}

#[tokio::test]
#[ignore = "requires a PostgreSQL test DATABASE_URL with permission to create databases"]
async fn catalog_and_sync_routes_keep_their_protocol_responses() -> laravel::Result<()> {
    let app = test_app()?;
    app.post("/register")
        .form([("username", "Reader"), ("password", "secret")])
        .await
        .assert_redirect_to("/");

    let authorization = format!("Basic {}", STANDARD.encode("reader:secret"));
    app.get("/opds/publications?per_page=1")
        .header("authorization", &authorization)
        .await
        .assert_ok()
        .assert_header("content-type", "application/opds+json")
        .assert_json(json!({"links": [{"href": "/opds/publications?page=1&per_page=1"}]}));
    app.get("/opdsv1/publications?per_page=1")
        .header("authorization", &authorization)
        .await
        .assert_ok()
        .assert_see("/opdsv1/publications?page=1&amp;per_page=1");

    let key = kosync_userkey("secret");
    app.get("/users/auth")
        .header("x-auth-user", "reader")
        .header("x-auth-key", kosync_userkey("wrong"))
        .await
        .assert_unauthorized()
        .assert_header("content-type", "application/vnd.koreader.v1+json")
        .assert_exact_json(json!({ "code": 2001, "message": "Unauthorized" }));
    app.get("/users/auth")
        .header("x-auth-user", "reader")
        .header("x-auth-key", &key)
        .await
        .assert_ok()
        .assert_header("content-type", "application/vnd.koreader.v1+json")
        .assert_exact_json(json!({ "authorized": "OK" }));

    for (document, progress, percentage, code) in [
        ("", "1", 0.5, 2004),
        ("  ", "1", 0.5, 2004),
        ("test", "", 0.5, 2003),
        ("test", "1", 1.5, 2003),
    ] {
        app.put("/syncs/progress")
            .header("x-auth-user", "reader")
            .header("x-auth-key", &key)
            .json(json!({ "document": document, "progress": progress, "percentage": percentage, "device": "reader" }))
            .await
            .assert_forbidden()
            .assert_header("content-type", "application/vnd.koreader.v1+json")
            .assert_json(json!({ "code": code }));
    }
    app.put("/syncs/progress")
        .header("x-auth-user", "reader")
        .header("x-auth-key", &key)
        .json(json!(["test", "1", 0.5, "reader", null]))
        .await
        .assert_status(422)
        .assert_header("content-type", "application/vnd.koreader.v1+json")
        .assert_exact_json(json!({ "code": 2003, "message": "Invalid request" }));

    app.put("/syncs/progress")
        .header("x-auth-user", "reader")
        .header("x-auth-key", &key)
        .json(json!({ "document": " test ", "progress": " 1 ", "percentage": 0.5, "device": " reader ", "device_id": " id " }))
        .header("content-type", "application/vnd.koreader.v1+json")
        .await
        .assert_ok()
        .assert_json(json!({ "document": " test " }));
    app.get("/syncs/progress/%20test%20")
        .header("x-auth-user", "reader")
        .header("x-auth-key", &key)
        .await
        .assert_ok()
        .assert_json(json!({
            "document": " test ",
            "progress": " 1 ",
            "percentage": 0.5,
            "device": " reader ",
            "device_id": " id ",
        }));
    Ok(())
}

const COVER_BYTES: &[u8] = b"\x89PNG\r\n\x1a\nminimal-png-probe";

fn example_epub() -> laravel::Result<Vec<u8>> {
    let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    archive.start_file("META-INF/container.xml", options)?;
    archive.write_all(
        br#"<container><rootfiles><rootfile full-path="book.opf"/></rootfiles></container>"#,
    )?;
    archive.start_file("book.opf", options)?;
    archive.write_all(
        br#"<package xmlns:dc="http://purl.org/dc/elements/1.1/"><metadata>
        <dc:identifier>urn:test:request-handling</dc:identifier>
        <dc:title>Request Test Book</dc:title>
        <dc:creator>Jane Doe</dc:creator>
        </metadata><manifest>
        <item id="cover" href="cover.png" media-type="image/png" properties="cover-image"/>
        </manifest></package>"#,
    )?;
    archive.start_file("cover.png", options)?;
    archive.write_all(COVER_BYTES)?;
    Ok(archive.finish()?.into_inner())
}

fn test_app() -> laravel::Result<Application> {
    Ok(testing::configure().refresh_database().try_create()?)
}

async fn user(app: &Application, username: &str) -> laravel::Result<User> {
    app.scope(async || {
        User::query()
            .filter(User::normalized_username.eq(username))
            .first_or_fail()
            .await
    })
    .await
}
