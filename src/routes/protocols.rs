use laravel::{auth::Authenticate, prelude::*};

use crate::http::{
    guards::{KosyncAuth, OpdsBasicAuth},
    handlers::{kosync, opds, opds_v1},
};

pub fn routes(routes: &mut Router) {
    routes
        .prefix("/opds")
        .middleware(Authenticate::via::<OpdsBasicAuth>())
        .group(|routes| {
            routes.get("/", opds::show);
            routes.get("/publications", opds::publications::index);
            routes.get("/publications/recent", opds::recent_publications::index);
            routes.get("/publications/{id}", opds::publications::show);
            routes.get("/authors", opds::authors::index);
            routes.get("/authors/{author_key}", opds::authors::show);
        });
    routes
        .prefix("/opdsv1")
        .middleware(Authenticate::via::<OpdsBasicAuth>())
        .group(|routes| {
            routes.get("/", opds_v1::show);
            routes.get("/publications", opds_v1::publications::index);
            routes.get("/publications/recent", opds_v1::recent_publications::index);
            routes.get("/publications/{id}", opds_v1::publications::show);
            routes.get("/authors", opds_v1::authors::index);
            routes.get("/authors/{author_key}", opds_v1::authors::show);
        });
    routes.post("/users/create", kosync::registrations::store);
    routes
        .middleware(Authenticate::via::<KosyncAuth>())
        .group(|routes| {
            routes.get("/users/auth", kosync::authorizations::show);
            routes.put("/syncs/progress", kosync::progress::update);
            routes.get("/syncs/progress/{document}", kosync::progress::show);
        });
    routes.get("/healthcheck", kosync::health::show);
}
