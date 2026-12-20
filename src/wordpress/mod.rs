//! WordPress support, and the seam the core reaches it through.
//!
//! WordPress support is compiled only with the `wordpress` Cargo feature.
//! The core reaches it through the items this module exports and the
//! `Backend` methods named `wordpress_*`, never through its submodules.
//! With the feature on they are the implementation below; with it off they
//! come from `disabled.rs`, with the same signatures, and find nothing, so
//! no call site needs a `#[cfg]` of its own. See "Framework Features" in
//! `docs/ARCHITECTURE.md`.
//!
//! What the support covers:
//!
//! - The WordPress stubs leave out the constants core `define()`s at
//!   runtime, and declare some return types wider than an argument makes
//!   them (see `stubs`). A return type no PHPDoc type can spell is read
//!   off the call's arguments (see `call_site_returns`).
//! - Hook names tie a listener to the places that fire it, and navigate as
//!   string keys (see `hooks` and `hook_spans`), core's and the
//!   installed plugins' too (see `hook_sources`).
//! - WooCommerce's template loader hands a template the keys of its
//!   arguments array as variables, typed by the calls that render it (see
//!   `templates`).
//! - The callbacks its functions take as a function's name navigate to
//!   the function (see `callbacks`).
//! - Core declares some of its functions twice, and the copies its script
//!   loader uses give way to the real ones (see `script_loader`).

#[cfg(feature = "wordpress")]
mod call_site_returns;
#[cfg(feature = "wordpress")]
mod callbacks;
#[cfg(feature = "wordpress")]
mod hook_sources;
#[cfg(feature = "wordpress")]
mod hook_spans;
#[cfg(feature = "wordpress")]
mod hooks;
#[cfg(feature = "wordpress")]
mod script_loader;
#[cfg(feature = "wordpress")]
mod stubs;
#[cfg(feature = "wordpress")]
mod templates;

#[cfg(feature = "wordpress")]
pub(crate) use call_site_returns::{
    WordPressFunction, classify as classify_call_site_function,
    return_type as call_site_return_type,
};
#[cfg(feature = "wordpress")]
pub(crate) use callbacks::{callable_parameters, compares_callback, emit_callback_entry_spans};
#[cfg(feature = "wordpress")]
pub(crate) use hook_spans::hook_span;
#[cfg(feature = "wordpress")]
pub(crate) use hooks::{HookFiles, is_pattern as is_hook_pattern, is_valid_hook_name};
#[cfg(feature = "wordpress")]
pub(crate) use script_loader::{function_file_outranks, is_script_loader_noops_uri};
#[cfg(feature = "wordpress")]
pub(crate) use stubs::WordPressStubs;
#[cfg(feature = "wordpress")]
pub(crate) use templates::TemplateRenders;

#[cfg(not(feature = "wordpress"))]
mod disabled;
#[cfg(not(feature = "wordpress"))]
pub(crate) use disabled::*;
