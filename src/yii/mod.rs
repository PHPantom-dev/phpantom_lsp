//! Yii 3: the views an application renders and the path aliases it names
//! them through, the route names it declares and the arguments a handler
//! takes from its route's path, the DI definitions it configures its
//! container with, the listeners it attaches to its events, and the
//! properties its form fields and hydration maps name.
//!
//! A view is named by a path (`__DIR__ . '/template'`) or by a name the
//! renderer's view path prefixes (`render('index')` after
//! `withViewPath('@views/blog')`).  Symbol-map extraction
//! (`extraction/views.rs`) spells each one as the path it names,
//! alias and all, as a [`YiiView`](crate::symbol_map::StringKeyKind::YiiView)
//! key, and [`views`] resolves that key to a template file through the
//! aliases the project's configuration declares (see [`aliases`]).
//!
//! A route is declared in PHP, by a `Route` definition in the arrays the
//! router's configuration returns, and read in PHP, so both sides are spans
//! in the symbol maps of PHP files (see `extraction/routes.rs`).
//! The files that declare one are tracked with Symfony's (see
//! [`crate::symfony`]), and what a route's name alone does not say, its path
//! and its handler, is kept beside its span (see
//! [`crate::symbol_map::RouteSite`] and [`routes`]).
//!
//! A DI definition is recognised by its shape wherever it is written, and
//! its keys are spans on the class it builds (see [`definitions`]).
//!
//! The `$params` a configuration file is handed are merged from the params
//! files the merge plan lists, and the keys a file reads from them are
//! spans keyed by their path (see [`params`]).
//!
//! The files an asset bundle's `$css` and `$js` list are spans keyed by
//! the directory the bundle names and the entry (see [`assets`]).
//!
//! The `config-plugin` of a `composer.json`, or of the PHP file its
//! `config-plugin-file` names, names those groups and lists their files;
//! it is read where it is written (see [`config_plugin`]).
//!
//! The listeners the events configuration attaches to an event class are
//! read from the files of the events groups, the project's and the
//! installed packages' (see [`events`]).
//!
//! The message IDs a `translate()` call names are spans keyed by the
//! category they are looked up in, and are declared by the message files
//! of the directories the DI definitions give their message sources (see
//! [`translations`]).
//!
//! The attributes and relations an Active Record names as strings are read
//! against the record (see [`active_record`]), and the attributes of a
//! record that declares no properties against the columns the project's
//! migrations give its table (see [`migrations`]).  The tables and columns
//! a `yiisoft/db` query names are read against the same tables (see
//! [`queries`]).
//!
//! The properties a form field and a hydration map name are member
//! accesses on the object they are given (see [`forms`]).
//!
//! The key paths `ArrayHelper` reads are walked through the value they
//! read (see [`array_helper`]).
//!
//! The parameters a render call passes its view are spans keyed by the view
//! and the name, read against the `@var` block the template opens with (see
//! [`view_parameters`]).
//!
//! Yii support is compiled only with the `yii` Cargo feature.  The core
//! reaches it through the items this module exports and the `Backend`
//! methods named `*yii*`, never through its submodules.  With the feature
//! off they come from `disabled.rs`, with the same signatures, and find
//! nothing, so no call site needs a `#[cfg]` of its own.  See "Framework
//! Features" in `docs/ARCHITECTURE.md`.

#[cfg(feature = "yii")]
pub(crate) mod active_record;
#[cfg(feature = "yii")]
pub(crate) mod aliases;
#[cfg(feature = "yii")]
pub(crate) mod array_helper;
#[cfg(feature = "yii")]
pub(crate) mod assets;
#[cfg(feature = "yii")]
pub(crate) mod code_actions;
#[cfg(feature = "yii")]
pub(crate) mod completion;
#[cfg(feature = "yii")]
pub(crate) mod config_plugin;
#[cfg(feature = "yii")]
pub(crate) mod definitions;
#[cfg(feature = "yii")]
pub(crate) mod diagnostics;
#[cfg(feature = "yii")]
pub(crate) mod events;
#[cfg(feature = "yii")]
pub(crate) mod extraction;
#[cfg(feature = "yii")]
pub(crate) mod forms;
#[cfg(feature = "yii")]
pub(crate) mod migrations;
#[cfg(feature = "yii")]
pub(crate) mod params;
#[cfg(feature = "yii")]
pub(crate) mod project;
#[cfg(feature = "yii")]
pub(crate) mod queries;
#[cfg(feature = "yii")]
pub(crate) mod relations;
#[cfg(feature = "yii")]
pub(crate) mod routes;
#[cfg(feature = "yii")]
pub(crate) mod translations;
#[cfg(feature = "yii")]
pub(crate) mod view_parameters;
#[cfg(feature = "yii")]
pub(crate) mod views;

#[cfg(feature = "yii")]
pub(crate) mod sites;

#[cfg(feature = "yii")]
pub(crate) use extraction::{
    ExtractionState, emit_yii_active_record_spans, emit_yii_asset_bundle_spans,
    emit_yii_definition_spans, emit_yii_form_property_spans, emit_yii_route_argument_spans,
    enter_class_like, leave_class_like, mark_yii_param_reads_optional, note_yii_query_assignment,
    record_yii_alias, record_yii_css_class_sites, record_yii_param_read, record_yii_query_chain,
    record_yii_route_chain, record_yii_translator_sites, record_yii_url_argument_sites,
    record_yii_view_sites,
};
#[cfg(feature = "yii")]
pub(crate) use project::{YiiState, css_class_names};
#[cfg(feature = "yii")]
pub(crate) use sites::FileFacts;

#[cfg(not(feature = "yii"))]
mod disabled;
#[cfg(not(feature = "yii"))]
pub(crate) use disabled::*;

#[cfg(all(test, feature = "yii"))]
mod tests;
