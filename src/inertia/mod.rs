//! Inertia support, and the seam the core reaches it through.
//!
//! Inertia support is compiled only with the `inertia` Cargo feature. The
//! core reaches it through the items this module exports and the `Backend`
//! methods named `inertia_*`, never through its submodules. With the feature
//! on they are the implementation below; with it off they come from
//! `disabled.rs`, with the same signatures, and find nothing, so no call
//! site needs a `#[cfg]` of its own. See "Framework Features" in
//! `docs/ARCHITECTURE.md`.
//!
//! What the support covers:
//!
//! - `Inertia::render('Users/Index')`, `inertia()` and `Route::inertia()`
//!   name a page, which navigates, completes and is checked as a string key
//!   (see `calls`).
//! - The pages are looked up under the directories `config/inertia.php`
//!   configures, with the extensions it allows (see `pages`).
//! - The props array of a render completes the props the rendered page
//!   declares, read from its Vue, React or Svelte source (see `props` and
//!   `component_props`).

#[cfg(feature = "inertia")]
mod calls;
#[cfg(feature = "inertia")]
mod component_props;
#[cfg(feature = "inertia")]
mod pages;
#[cfg(feature = "inertia")]
mod props;

#[cfg(feature = "inertia")]
pub(crate) use calls::{ROUTE_PAGE_ARG, is_render_call, is_render_function, is_route_call};
#[cfg(feature = "inertia")]
pub(crate) use pages::InertiaPages;

#[cfg(not(feature = "inertia"))]
mod disabled;
#[cfg(not(feature = "inertia"))]
pub(crate) use disabled::*;
