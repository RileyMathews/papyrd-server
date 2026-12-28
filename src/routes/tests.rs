use laravel::{foundation::ApplicationBuilder, testing::MakesHttpRequests};
use serde_json::json;

#[tokio::test]
async fn protocol_routes_keep_their_unauthorized_responses() {
    let app = browser_app().create();

    for (path, accept) in [
        ("/opds", "application/opds+json"),
        ("/opds/publications/recent", "application/opds+json"),
        ("/opdsv1", "application/atom+xml"),
        ("/opdsv1/publications/recent", "application/atom+xml"),
    ] {
        app.get(path)
            .header("accept", accept)
            .await
            .assert_unauthorized()
            .assert_header("www-authenticate", "Basic realm=\"Papyrd\"");
    }

    for path in ["/users/auth", "/syncs/progress/test"] {
        app.get(path)
            .await
            .assert_unauthorized()
            .assert_header("content-type", "application/vnd.koreader.v1+json")
            .assert_exact_json(json!({ "code": 2001, "message": "Unauthorized" }));
    }

    app.put("/syncs/progress")
        .header("sec-fetch-site", "cross-site")
        .header("content-type", "application/vnd.koreader.v1+json")
        .body("not JSON")
        .await
        .assert_unauthorized()
        .assert_header("content-type", "application/vnd.koreader.v1+json")
        .assert_exact_json(json!({ "code": 2001, "message": "Unauthorized" }));

    app.post("/users/create")
        .json(json!({ "username": "reader", "password": "client-key" }))
        .header("accept", "application/vnd.koreader.v1+json")
        .await
        .assert_status(402)
        .assert_header("content-type", "application/vnd.koreader.v1+json")
        .assert_exact_json(json!({ "code": 2005, "message": "User registration is disabled." }));
}

#[tokio::test]
async fn production_requests_use_the_configured_host_and_security_headers() {
    let app = browser_app()
        .with_envs([
            ("APP_ENV", "production"),
            ("APP_URL", "https://books.example.test"),
        ])
        .create();

    app.get("/healthcheck")
        .header("host", "books.example.test")
        .await
        .assert_ok()
        .assert_header("x-frame-options", "SAMEORIGIN")
        .assert_header("x-content-type-options", "nosniff");
    app.get("/healthcheck")
        .header("host", "other.example.test")
        .await
        .assert_status(400);
    app.get("/static/app.css")
        .header("host", "books.example.test")
        .await
        .assert_ok()
        .assert_header("x-content-type-options", "nosniff");
}

#[tokio::test]
async fn login_form_posts_with_the_browser_session_token() {
    let app = browser_app().try_create().unwrap();
    app.get("/").await.assert_redirect_to("/login");
    let page = app.get("/login").await;
    page.assert_ok()
        .assert_see("action=\"http://localhost/login\"");
    let html = page.text();
    let token = csrf_token(&html);

    app.post("/login")
        .with_cookies_from(&page)
        .header("sec-fetch-site", "cross-site")
        .form(json!({ "username": "", "password": "test" }))
        .await
        .assert_header("x-csrf-error", "token-mismatch");

    app.post("/login")
        .with_cookies_from(&page)
        .header("sec-fetch-site", "cross-site")
        .form(json!({ "_token": token, "username": "", "password": "test" }))
        .await
        .assert_ok()
        .assert_see("Enter your username.");
}

#[tokio::test]
async fn browser_resource_forms_dispatch_with_the_spoofed_method_and_check_csrf() {
    let app = browser_app().create();

    let page = app.get("/login").await;
    let html = page.text();
    let token = csrf_token(&html);

    for (path, method) in [
        ("/books/11111111-1111-1111-1111-111111111111", "DELETE"),
        (
            "/admin/invites/11111111-1111-1111-1111-111111111111",
            "DELETE",
        ),
        (
            "/admin/users/11111111-1111-1111-1111-111111111111/permissions",
            "PATCH",
        ),
    ] {
        app.post(path)
            .with_cookies_from(&page)
            .header("sec-fetch-site", "cross-site")
            .form(json!({ "_method": method }))
            .await
            .assert_header("x-csrf-error", "token-mismatch");

        app.post(path)
            .with_cookies_from(&page)
            .header("sec-fetch-site", "cross-site")
            .form(json!({ "_method": method, "_token": token }))
            .await
            .assert_redirect_to("/login");
    }
}

fn browser_app() -> ApplicationBuilder {
    crate::testing::configure().with_env("DATABASE_URL", "postgres://localhost/papyrd_unused")
}

fn csrf_token(html: &str) -> &str {
    html.split_once("name=\"_token\" value=\"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .map(|(token, _)| token)
        .expect("the sign-in form renders a session token")
}
