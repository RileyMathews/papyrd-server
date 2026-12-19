use laravel::{
    http::{
        Method, MiddlewareConfig, StatusCode, header, layer,
        middleware::{HandleCors, LimitBody, LimitUploads, SpoofMethods, Timeout, TrustHosts},
    },
    routing::Router,
};
use tower_http::{
    cors::{Any, CorsLayer},
    trace::TraceLayer,
};

use crate::handlers;

pub fn routes(route: &mut Router) {
    route.get("/", handlers::books::index);
    route.get("/books", handlers::books::index);
    route.get("/books/{id}", handlers::books::show);
    route.get("/books/{id}/cover", handlers::assets::cover_image);
    route.get("/books/{id}/download", handlers::assets::download_epub);
    route.post("/books/{id}/delete", handlers::books::delete);
    route.get("/authors", handlers::authors::index);
    route.get("/authors/{author_key}", handlers::authors::show);

    route.get("/opds", handlers::opds::root);
    route.get("/opds/publications", handlers::opds::publications_feed);
    route.get(
        "/opds/publications/recent",
        handlers::opds::recent_publications_feed,
    );
    route.get("/opds/authors", handlers::opds::authors_feed);
    route.get(
        "/opds/authors/{author_key}",
        handlers::opds::author_publications_feed,
    );
    route.get(
        "/opds/publications/{id}",
        handlers::opds::publication_document,
    );

    route.get("/opdsv1", handlers::opds_v1::root);
    route.get("/opdsv1/publications", handlers::opds_v1::publications_feed);
    route.get(
        "/opdsv1/publications/recent",
        handlers::opds_v1::recent_publications_feed,
    );
    route.get("/opdsv1/authors", handlers::opds_v1::authors_feed);
    route.get(
        "/opdsv1/authors/{author_key}",
        handlers::opds_v1::author_publications_feed,
    );
    route.get(
        "/opdsv1/publications/{id}",
        handlers::opds_v1::publication_document,
    );

    route.post("/users/create", handlers::kosync::register);
    route.get("/users/auth", handlers::kosync::authorize);
    route.put("/syncs/progress", handlers::kosync::update_progress);
    route.get("/syncs/progress/{document}", handlers::kosync::get_progress);
    route.get("/healthcheck", handlers::kosync::healthcheck);

    route.get("/admin/users", handlers::admin::users);
    route.get(
        "/admin/users/{id}/permissions",
        handlers::admin::edit_permissions_form,
    );
    route.post(
        "/admin/users/{id}/permissions",
        handlers::admin::update_permissions,
    );
    route.get("/admin/invites", handlers::admin::invites);
    route.post("/admin/invites", handlers::admin::create_invite);
    route.post("/admin/invites/{id}/expire", handlers::admin::expire_invite);

    route.get("/signup", handlers::auth::signup_form);
    route.post("/signup", handlers::auth::signup);
    route.get("/signin", handlers::auth::signin_form);
    route.post("/signin", handlers::auth::signin);
    route.post("/signout", handlers::auth::signout);
    route.get("/upload", handlers::upload::upload_form);
    route
        .post("/upload", handlers::upload::upload)
        .middleware(LimitBody::megabytes(512))
        .middleware(LimitUploads::megabytes(512));
    route.fallback(async || StatusCode::NOT_FOUND);
}

pub fn middleware(middleware: &mut MiddlewareConfig) {
    // Papyrd uses relative URLs and has no required public hostname setting.
    middleware.remove::<TrustHosts>();
    middleware.remove::<SpoofMethods>();
    middleware.remove::<HandleCors>();
    middleware.append(Timeout::none());
    middleware.append(layer(TraceLayer::new_for_http()));
    middleware.append(layer(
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
    ));
}
