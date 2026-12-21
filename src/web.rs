use axum::{
    Router,
    extract::DefaultBodyLimit,
    http::{Method, header},
};
use laravel::http::{
    MiddlewareConfig, layer,
    middleware::{
        ConvertEmptyStringsToNull, HandleCors, LimitBody, LimitUploads, SecurityHeaders,
        SpoofMethods, Timeout, TrimStrings, TrustHosts,
    },
};
use tower_http::{
    cors::{Any, CorsLayer},
    services::ServeDir,
    trace::TraceLayer,
};

use crate::handlers;

pub fn laravel_routes(routes: &mut laravel::routing::Router) {
    routes.get("/", handlers::books::index);
    routes.get("/books", handlers::books::index);
    routes.get("/books/{id}", handlers::books::show);
    routes.post("/books/{id}/delete", handlers::books::delete);
    routes.get("/books/{id}/cover", handlers::assets::cover_image);
    routes.get("/books/{id}/download", handlers::assets::download_epub);
    routes.get("/authors", handlers::authors::index);
    routes.get("/authors/{author_key}", handlers::authors::show);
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
        .remove::<HandleCors>()
        .remove::<SpoofMethods>()
        .remove::<SecurityHeaders>()
        .remove::<TrimStrings>()
        .remove::<ConvertEmptyStringsToNull>()
        .append(Timeout::none());
}

pub fn app(laravel: Router) -> Router {
    Router::new()
        .nest_service("/static", ServeDir::new("static"))
        .fallback_service(laravel)
        .layer(
            CorsLayer::new()
                .allow_origin(Any)
                .allow_headers([header::ACCEPT, header::AUTHORIZATION, header::CONTENT_TYPE])
                .allow_methods([
                    Method::GET,
                    Method::POST,
                    Method::OPTIONS,
                    Method::HEAD,
                    Method::PUT,
                    Method::PATCH,
                    Method::DELETE,
                ]),
        )
        .layer(TraceLayer::new_for_http())
}

#[cfg(test)]
mod tests {
    use laravel::{Application, testing::MakesHttpRequests};
    use serde_json::json;

    use super::{laravel_routes, middleware};

    #[tokio::test]
    async fn protocol_routes_keep_their_unauthorized_responses() {
        let app = Application::configure()
            .with_routing(|routing, _| {
                routing.routes(laravel_routes);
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
    }
}
