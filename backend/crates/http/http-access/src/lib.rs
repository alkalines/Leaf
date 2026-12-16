//! Access HTTP surface: roles, role assignment, server subusers, and the
//! server permission catalog.

pub mod catalog;
pub mod roles;
pub mod subusers;

use axum::Router;
use http_core::AppState;

pub use catalog::{PermissionCatalogView, PermissionGroupView, catalog};
pub use roles::{
    CreateRole, RoleAssignment, RoleView, UpdateRole, assign_user_roles, create, get, list,
    list_user_roles, remove, remove_user_roles, replace_user_roles, update,
};
pub use subusers::{AddSubuser, SubuserView, UpdateSubuser};

/// Build the access router.
pub fn router() -> Router<AppState> {
    Router::new()
        .merge(roles::router())
        .merge(subusers::router())
        .merge(catalog::router())
}

/// The `OpenAPI` paths this crate owns.
#[must_use]
pub fn document() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(
        paths(
            roles::list,
            roles::create,
            roles::get,
            roles::update,
            roles::remove,
            roles::list_user_roles,
            roles::replace_user_roles,
            roles::assign_user_roles,
            roles::remove_user_roles,
            subusers::list,
            subusers::add,
            subusers::get,
            subusers::update,
            subusers::remove,
            catalog::catalog
        ),
        components(schemas(
            RoleView,
            CreateRole,
            UpdateRole,
            RoleAssignment,
            SubuserView,
            AddSubuser,
            UpdateSubuser,
            PermissionGroupView,
            PermissionCatalogView
        ))
    )]
    struct Document;

    use utoipa::OpenApi as _;

    Document::openapi()
}
