//! Magento 2 projects: detection, and the modules and themes a project
//! registers.
//!
//! Magento finds its components through the `registration.php` file each
//! one has, which calls `ComponentRegistrar::register()` with the kind of
//! component, its name, and its folder.  Composer loads those of installed
//! packages as autoload files, and `app/etc/NonComposerComponentRegistration.php`
//! globs for those under `app/code` and `app/design`.  The map built here
//! from the same files is what template names, layout files, and the module
//! XML items start from.
//!
//! Magento support is compiled only with the `magento` Cargo feature.  The
//! core reaches it through the items this module exports and the `Backend`
//! methods named `*magento*`, never through its submodules' internals.  With
//! the feature off they come from `disabled.rs`, with the same signatures,
//! and find nothing, so no call site needs a `#[cfg]` of its own.  See
//! "Framework Features" in `docs/ARCHITECTURE.md`.

#[cfg(feature = "magento")]
pub(crate) mod acl;
#[cfg(feature = "magento")]
pub(crate) mod calls;
#[cfg(feature = "magento")]
pub(crate) mod code_actions;
#[cfg(feature = "magento")]
mod code_lens;
#[cfg(feature = "magento")]
pub(crate) mod config_paths;
#[cfg(feature = "magento")]
pub(crate) mod data_fixtures;
#[cfg(feature = "magento")]
pub(crate) mod data_object;
#[cfg(feature = "magento")]
pub(crate) mod db_schema;
#[cfg(feature = "magento")]
pub(crate) mod declaration_names;
#[cfg(feature = "magento")]
pub(crate) mod di;
#[cfg(feature = "magento")]
pub(crate) mod di_document;
#[cfg(feature = "magento")]
pub(crate) mod events;
#[cfg(feature = "magento")]
pub(crate) mod extension_attributes;
#[cfg(feature = "magento")]
pub(crate) mod extraction;
#[cfg(feature = "magento")]
mod generated;
#[cfg(feature = "magento")]
pub(crate) mod layout;
#[cfg(feature = "magento")]
pub(crate) mod layout_names;
#[cfg(feature = "magento")]
pub(crate) mod menu;
#[cfg(feature = "magento")]
pub(crate) mod module_names;
#[cfg(feature = "magento")]
pub(crate) mod object_types;
#[cfg(feature = "magento")]
pub(crate) mod plugins;
#[cfg(feature = "magento")]
mod preferred_members;
#[cfg(feature = "magento")]
pub(crate) mod project;
#[cfg(feature = "magento")]
pub(crate) mod references;
#[cfg(feature = "magento")]
pub(crate) mod rename;
#[cfg(feature = "magento")]
pub(crate) mod routes;
#[cfg(feature = "magento")]
pub(crate) mod runtime_checks;
#[cfg(feature = "magento")]
pub(crate) mod template_names;
#[cfg(feature = "magento")]
pub(crate) mod templates;
#[cfg(feature = "magento")]
pub(crate) mod ui_components;
#[cfg(feature = "magento")]
pub(crate) mod unknown_members;
#[cfg(feature = "magento")]
pub(crate) mod view_files;
#[cfg(feature = "magento")]
pub(crate) mod webapi;
#[cfg(feature = "magento")]
pub(crate) mod webapi_docblocks;
#[cfg(feature = "magento")]
mod xml_name_completion;
#[cfg(feature = "magento")]
mod xml_name_diagnostics;
#[cfg(feature = "magento")]
pub(crate) mod xml_names;

#[cfg(feature = "magento")]
pub(crate) use calls::{
    block_data_type, block_lookup_type, extension_attributes_call_type,
    try_resolve_block_data_type, try_resolve_block_lookup_type,
    try_resolve_extension_attributes_type,
};
#[cfg(feature = "magento")]
pub(crate) use extraction::{
    emit_magento_enabled_modules, record_magento_module_registration,
    record_magento_string_constant, record_magento_template_call, record_magento_template_property,
};
#[cfg(feature = "magento")]
pub(crate) use generated::CLASS_LOAD_HOOKS;
#[cfg(feature = "magento")]
pub(crate) use project::*;

#[cfg(not(feature = "magento"))]
mod disabled;
#[cfg(not(feature = "magento"))]
pub(crate) use disabled::*;

#[cfg(all(test, feature = "magento"))]
mod tests;
