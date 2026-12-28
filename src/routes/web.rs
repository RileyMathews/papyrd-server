use laravel::{
    auth::Authenticate,
    http::middleware::LimitUploads,
    prelude::*,
    routing::{Action, resource},
};

use crate::http::{
    guards::MediaAuth,
    handlers::{
        admin::{invites, permissions, users},
        assets, authors, books, registrations, sessions,
    },
};

pub fn routes(route: &mut Router) {
    route.middleware(Authenticate).group(|route| {
        route.get("/", books::home);
        resource!(books::{index, create, store, show, destroy})
            .middleware_for([Action::Store], LimitUploads::megabytes(512));
        resource!(authors::{index, show});

        route.prefix("/admin").group(|route| {
            resource!(users::{index});
            route.get("/users/{user}/permissions/edit", permissions::edit);
            route.patch("/users/{user}/permissions", permissions::update);
            resource!(invites::{index, store, destroy});
        });
    });
    route
        .middleware(Authenticate::via::<MediaAuth>())
        .group(|route| {
            route.get("/books/{book}/cover", assets::covers::show);
            route.get("/books/{book}/download", assets::downloads::show);
        });

    route.get("/register", registrations::create);
    route.post("/register", registrations::store);
    route.get("/login", sessions::create);
    route.post("/login", sessions::store);
    route.post("/logout", sessions::destroy);
}
