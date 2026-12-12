//! The calls that render an Inertia page by name.

use crate::symbol_map::extraction::laravel::{matches_laravel_class, matches_laravel_facade};

/// Whether a static call renders the Inertia page its first argument names:
/// `Inertia::render('Users/Index')`, and `Inertia::modal(…)`, which the
/// Inertia Modal package adds.
pub(crate) fn is_render_call(clean_subject: &str, member_name: &str) -> bool {
    matches_laravel_class(clean_subject, "Inertia", "Inertia")
        && (member_name.eq_ignore_ascii_case("render") || member_name.eq_ignore_ascii_case("modal"))
}

/// Whether a helper function renders the Inertia page its first argument
/// names: `inertia('Users/Index')`.
pub(crate) fn is_render_function(name: &str) -> bool {
    name.eq_ignore_ascii_case("inertia")
}

/// The argument `Route::inertia('/about', 'About')` names its page in,
/// after the URI it binds.
pub(crate) const ROUTE_PAGE_ARG: usize = 1;

/// Whether a static call binds a URI straight to an Inertia page.
pub(crate) fn is_route_call(clean_subject: &str, member_name: &str) -> bool {
    matches_laravel_facade(clean_subject, "Route") && member_name.eq_ignore_ascii_case("inertia")
}
