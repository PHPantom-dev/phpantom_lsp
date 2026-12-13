//! Tempest support, and the seam the core reaches it through.
//!
//! Tempest support is compiled only with the `tempest` Cargo feature. The
//! core reaches it through the items this module exports and the `Backend`
//! methods named `*tempest*`, never through its submodules. With the
//! feature off they come from `disabled.rs`, with the same signatures, and
//! find nothing, so no call site needs a `#[cfg]` of its own. See
//! "Framework Features" in `docs/ARCHITECTURE.md`.
//!
//! What the support covers:
//!
//! - `.view.php` templates are lowered to PHP for the type engine (see
//!   `preprocessor` and `syntax`), with the variables their renders pass
//!   inferred from the call sites (see `inference` and `view_data`).
//! - View components, their attributes and slots (see `components` and
//!   `component_context`), and view paths (see `paths`).
//! - Route attributes, their parameters and the `uri()` helper (see
//!   `routes`, `route_decorators` and `extraction`).
//! - Model property names in the database helpers (see `model_properties`).

#[cfg(feature = "tempest")]
mod component_context;
#[cfg(feature = "tempest")]
mod components;
#[cfg(feature = "tempest")]
mod configuration;
#[cfg(feature = "tempest")]
mod custom_views;
#[cfg(feature = "tempest")]
mod discovery;
#[cfg(feature = "tempest")]
mod extraction;
#[cfg(feature = "tempest")]
mod inference;
#[cfg(feature = "tempest")]
mod model_properties;
#[cfg(feature = "tempest")]
mod paths;
#[cfg(feature = "tempest")]
pub(crate) mod preprocessor;
#[cfg(feature = "tempest")]
mod project;
#[cfg(feature = "tempest")]
mod route_decorators;
#[cfg(feature = "tempest")]
mod routes;
#[cfg(feature = "tempest")]
mod syntax;
#[cfg(feature = "tempest")]
mod view_data;
#[cfg(feature = "tempest")]
mod view_parameters;
#[cfg(feature = "tempest")]
mod wrappers;

#[cfg(feature = "tempest")]
pub(crate) use discovery::TempestState;
#[cfg(feature = "tempest")]
pub(crate) use extraction::{record_function_call, record_route_attributes};
#[cfg(feature = "tempest")]
pub(crate) use inference::Scope;
#[cfg(feature = "tempest")]
pub(crate) use project::is_view;
#[cfg(feature = "tempest")]
pub(crate) use routes::{FileRoutes, FileRoutesBuilder};

#[cfg(not(feature = "tempest"))]
mod disabled;
#[cfg(not(feature = "tempest"))]
pub(crate) use disabled::*;

#[cfg(all(test, feature = "tempest"))]
mod tests;
