use laravel::{Application, foundation::ApplicationBuilder, testing::MakesHttpRequests};
use serde_json::json;

use super::{protocols, web};
use crate::{
    auth::BrowserUsers,
    config::{Config, configure_browser_sessions},
    http::middleware,
    state::AppState,
};

#[tokio::test]
async fn protocol_routes_keep_their_unauthorized_responses() {
    let app = Application::configure()
        .with_routing(|routing, _| {
            routing.web(web::routes);
            routing.routes(protocols::routes);
        })
        .with_middleware(|config, _| middleware::configure(config))
        .try_create()
        .unwrap();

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

    app.get("/users/auth")
        .await
        .assert_unauthorized()
        .assert_header("content-type", "application/vnd.koreader.v1+json")
        .assert_json(json!({ "code": 2001, "message": "Unauthorized" }));

    app.put("/syncs/progress")
        .header("sec-fetch-site", "cross-site")
        .json(json!({ "document": "test", "progress": "1", "percentage": 0.1, "device": "test" }))
        .await
        .assert_unauthorized();

    app.post("/users/create")
        .header("x-http-method-override", "DELETE")
        .await
        .assert_status(402)
        .assert_header("content-type", "application/vnd.koreader.v1+json")
        .assert_json(json!({ "code": 2005, "message": "User registration is disabled." }));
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
    let storage_root = std::env::temp_dir().join(format!("papyrd-routes-{}", uuid::Uuid::new_v4()));
    let state = AppState::new(Config {
        database_url: String::new(),
        ingest_root: storage_root.join("ingest"),
        storage_root: storage_root.clone(),
        disable_signup_after_first_user: true,
        invite_expiration_seconds: 86_400,
    })
    .unwrap();
    let app = browser_app()
        .with_services(move |services| {
            services.instance(state);
        })
        .try_create()
        .unwrap();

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

    std::fs::remove_dir(storage_root.join("media")).unwrap();
    std::fs::remove_dir(storage_root).unwrap();
}

fn browser_app() -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_env("PAPYRD_SESSION_SECRET", "test-only-secret")
        .with_config(configure_browser_sessions)
        .with_services(|services| {
            services.singleton(async |_| Ok(BrowserUsers));
        })
        .with_auth(|auth, _| {
            auth.discover(env!("CARGO_CRATE_NAME"))
                .session::<BrowserUsers>();
        })
        .with_routing(|routing, _| {
            routing.web(web::routes);
        })
        .with_middleware(|config, _| middleware::configure(config))
}

fn csrf_token(html: &str) -> &str {
    html.split_once("name=\"_token\" value=\"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .map(|(token, _)| token)
        .expect("the sign-in form renders a session token")
}
