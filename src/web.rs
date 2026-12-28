use axum::extract::DefaultBodyLimit;
use laravel::http::{
    MiddlewareConfig, layer,
    middleware::{
        ConvertEmptyStringsToNull, LimitBody, LimitUploads, SecurityHeaders, SpoofMethods, Timeout,
        TrimStrings, TrustHosts,
    },
};

use crate::handlers;

pub fn protocol_routes(routes: &mut laravel::routing::Router) {
    routes.get("/opds", handlers::opds::root);
    routes.get("/opds/publications", handlers::opds::publications_feed);
    routes.get(
        "/opds/publications/recent",
        handlers::opds::recent_publications_feed,
    );
    routes.get("/opds/authors", handlers::opds::authors_feed);
    routes.get(
        "/opds/authors/{author_key}",
        handlers::opds::author_publications_feed,
    );
    routes.get(
        "/opds/publications/{id}",
        handlers::opds::publication_document,
    );
    routes.get("/opdsv1", handlers::opds_v1::root);
    routes.get("/opdsv1/publications", handlers::opds_v1::publications_feed);
    routes.get(
        "/opdsv1/publications/recent",
        handlers::opds_v1::recent_publications_feed,
    );
    routes.get("/opdsv1/authors", handlers::opds_v1::authors_feed);
    routes.get(
        "/opdsv1/authors/{author_key}",
        handlers::opds_v1::author_publications_feed,
    );
    routes.get(
        "/opdsv1/publications/{id}",
        handlers::opds_v1::publication_document,
    );
    routes.post("/users/create", handlers::kosync::register);
    routes.get("/users/auth", handlers::kosync::authorize);
    routes.put("/syncs/progress", handlers::kosync::update_progress);
    routes.get("/syncs/progress/{document}", handlers::kosync::get_progress);
    routes.get("/healthcheck", handlers::kosync::healthcheck);
}

pub fn browser_routes(routes: &mut laravel::routing::Router) {
    routes.get("/", handlers::books::index);
    routes.get("/books", handlers::books::index);
    routes.get("/books/{id}", handlers::books::show);
    routes.post("/books/{id}/delete", handlers::books::delete);
    routes.get("/books/{id}/cover", handlers::assets::cover_image);
    routes.get("/books/{id}/download", handlers::assets::download_epub);
    routes.get("/authors", handlers::authors::index);
    routes.get("/authors/{author_key}", handlers::authors::show);
    routes.get("/admin/users", handlers::admin::users);
    routes.get(
        "/admin/users/{id}/permissions",
        handlers::admin::edit_permissions_form,
    );
    routes.post(
        "/admin/users/{id}/permissions",
        handlers::admin::update_permissions,
    );
    routes.get("/admin/invites", handlers::admin::invites);
    routes.post("/admin/invites", handlers::admin::create_invite);
    routes.post("/admin/invites/{id}/expire", handlers::admin::expire_invite);
    routes.get("/signup", handlers::auth::signup_form);
    routes.post("/signup", handlers::auth::signup);
    routes.get("/signin", handlers::auth::signin_form);
    routes.post("/signin", handlers::auth::signin);
    routes.post("/signout", handlers::auth::signout);
    routes.get("/upload", handlers::upload::upload_form);
    routes
        .post("/upload", handlers::upload::upload)
        .middleware(LimitBody::megabytes(512))
        .middleware(LimitUploads::megabytes(512))
        .middleware(layer(DefaultBodyLimit::max(512 * 1024 * 1024)));
}

pub fn middleware(middleware: &mut MiddlewareConfig) {
    middleware
        .remove::<TrustHosts>()
        .remove::<SpoofMethods>()
        .remove::<SecurityHeaders>()
        .remove::<TrimStrings>()
        .remove::<ConvertEmptyStringsToNull>()
        .append(Timeout::none());
}

#[cfg(test)]
mod tests {
    use laravel::{Application, testing::MakesHttpRequests};
    use serde_json::json;

    use super::{browser_routes, middleware, protocol_routes};
    use crate::{auth::BrowserUsers, config::configure_browser_sessions};

    #[tokio::test]
    async fn protocol_routes_keep_their_unauthorized_responses() {
        let app = Application::configure()
            .with_routing(|routing, _| {
                routing.web(browser_routes);
                routing.routes(protocol_routes);
            })
            .with_middleware(|config, _| middleware(config))
            .try_create()
            .unwrap();

        for (path, accept) in [
            ("/opds", "application/opds+json"),
            ("/opdsv1", "application/atom+xml"),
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
            .json(
                json!({ "document": "test", "progress": "1", "percentage": 0.1, "device": "test" }),
            )
            .await
            .assert_unauthorized();
    }

    #[tokio::test]
    async fn signin_form_posts_with_the_browser_session_token() {
        let app = Application::configure()
            .for_testing(env!("CARGO_MANIFEST_DIR"))
            .with_env("PAPYRD_SESSION_SECRET", "test-only-secret")
            .with_config(configure_browser_sessions)
            .with_services(|services| {
                services.singleton(async |_| Ok(BrowserUsers));
            })
            .with_auth(|auth, _| {
                auth.session::<BrowserUsers>();
            })
            .with_routing(|routing, _| {
                routing.web(browser_routes);
            })
            .with_middleware(|config, _| middleware(config))
            .try_create()
            .unwrap();

        app.get("/").await.assert_redirect_to("/signin");
        let page = app.get("/signin").await;
        page.assert_ok();
        let html = page.text();
        let token = html
            .split_once("name=\"_token\" value=\"")
            .and_then(|(_, rest)| rest.split_once('"'))
            .map(|(token, _)| token)
            .expect("the sign-in form renders a session token");

        app.post("/signin")
            .with_cookies_from(&page)
            .header("sec-fetch-site", "cross-site")
            .form(json!({ "username": "", "password": "test" }))
            .await
            .assert_header("x-csrf-error", "token-mismatch");

        app.post("/signin")
            .with_cookies_from(&page)
            .header("sec-fetch-site", "cross-site")
            .form(json!({ "_token": token, "username": "", "password": "test" }))
            .await
            .assert_ok()
            .assert_see("Enter your username.");
    }
}
