use axum::extract::DefaultBodyLimit;
use laravel::{
    http::{
        layer,
        middleware::{LimitBody, LimitUploads},
    },
    prelude::*,
    routing::{Action, resource},
};

use crate::http::handlers::{
    admin::{invites, permissions, users},
    assets, authors, books, registrations, sessions,
};

pub fn routes(route: &mut Router) {
    route.get("/", books::index);
    resource!(books::{index, create, store, show, destroy})
        .middleware_for([Action::Store], LimitBody::megabytes(512))
        .middleware_for([Action::Store], LimitUploads::megabytes(512))
        .middleware_for(
            [Action::Store],
            layer(DefaultBodyLimit::max(512 * 1024 * 1024)),
        );
    route.get("/books/{book}/cover", assets::covers::show);
    route.get("/books/{book}/download", assets::downloads::show);
    resource!(authors::{index, show});

    route.prefix("/admin").group(|route| {
        resource!(users::{index});
        route.get("/users/{user}/permissions/edit", permissions::edit);
        route.patch("/users/{user}/permissions", permissions::update);
        resource!(invites::{index, store, destroy});
    });

    route.get("/register", registrations::create);
    route.post("/register", registrations::store);
    route.get("/login", sessions::create);
    route.post("/login", sessions::store);
    route.post("/logout", sessions::destroy);
}
