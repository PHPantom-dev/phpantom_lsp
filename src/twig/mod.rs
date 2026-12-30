//! Twig templates, in any project that uses Twig: where they live, the
//! names they are loaded by, the places that name one, and how one is
//! formatted (see [`formatting`]).
//!
//! The template names a project's PHP and templates read are
//! [`TwigTemplate`](crate::symbol_map::StringKeyKind::TwigTemplate) string
//! keys, declared by each template (see [`templates`]) and gathered with
//! Symfony's names (see [`crate::symfony`]).  The roots they are resolved
//! against are discovered from the names the templates reference (see
//! [`roots`]), so every template file in the workspace is remembered here
//! with those names, and the roots rediscovered when they change.
//!
//! Twig support is compiled only with the `twig` Cargo feature.  The core
//! reaches it through the items this module exports and the `Backend`
//! methods named `*twig*`, never through its submodules.  With the feature
//! off they come from `disabled.rs`, with the same signatures, and find
//! nothing, so no call site needs a `#[cfg]` of its own.  Symfony and
//! Drupal, which require the feature, read templates with [`syntax`] too.
//! See "Framework Features" in `docs/ARCHITECTURE.md`.

#[cfg(feature = "twig")]
pub(crate) mod block_navigation;
#[cfg(feature = "twig")]
pub(crate) mod blocks;
#[cfg(feature = "twig")]
pub(crate) mod callables;
#[cfg(feature = "twig")]
mod completion;
#[cfg(feature = "twig")]
mod extraction;
#[cfg(feature = "twig")]
mod formatting;
#[cfg(feature = "twig")]
mod hover;
#[cfg(feature = "twig")]
mod project;
#[cfg(feature = "twig")]
pub(crate) mod roots;
#[cfg(feature = "twig")]
pub(crate) mod sites;
#[cfg(feature = "twig")]
pub(crate) mod syntax;
#[cfg(feature = "twig")]
pub(crate) mod templates;
#[cfg(feature = "twig")]
pub(crate) mod types;
#[cfg(feature = "twig")]
pub(crate) mod variables;

#[cfg(feature = "twig")]
pub(crate) use callables::TwigCallables;
#[cfg(feature = "symfony")]
pub(crate) use extraction::TEMPLATE_ATTRIBUTE;
#[cfg(feature = "twig")]
pub(crate) use extraction::{
    emit_twig_callable_attributes, emit_twig_callable_instantiation, emit_twig_global_declarations,
    note_twig_loader_class, record_template_action_context, record_twig_email_context,
    record_twig_render_context,
};
#[cfg(feature = "twig")]
pub(crate) use formatting::{discover_twig_templates, format_twig_content};
#[cfg(feature = "twig")]
pub(crate) use project::TwigState;
#[cfg(feature = "twig")]
pub(crate) use roots::{
    is_candidate_path as is_template_candidate_path, is_candidate_uri as is_template_candidate_uri,
    is_twig_path, is_twig_uri,
};
#[cfg(feature = "twig")]
pub(crate) use sites::FileFacts;
#[cfg(feature = "twig")]
pub(crate) use templates::looks_like_template_name;
#[cfg(feature = "twig")]
pub(crate) use variables::is_twig_variable_name;

#[cfg(not(feature = "twig"))]
mod disabled;
#[cfg(not(feature = "twig"))]
pub(crate) use disabled::*;

#[cfg(all(test, feature = "twig"))]
mod tests;
