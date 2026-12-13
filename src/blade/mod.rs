#[cfg(feature = "laravel")]
pub(crate) mod backing_class;
#[cfg(feature = "laravel")]
pub(crate) mod balance;
#[cfg(feature = "laravel")]
pub(crate) mod block_index;
#[cfg(feature = "laravel")]
pub(crate) mod blocks;
#[cfg(feature = "laravel")]
pub(crate) mod call_site_inference;
#[cfg(feature = "laravel")]
mod call_site_refresh;
#[cfg(feature = "laravel")]
pub(crate) mod code_actions;
#[cfg(feature = "laravel")]
mod completion;
#[cfg(feature = "laravel")]
pub(crate) mod component_members;
#[cfg(feature = "laravel")]
pub(crate) mod component_names;
#[cfg(feature = "laravel")]
pub(crate) mod component_tags;
#[cfg(feature = "laravel")]
pub(crate) mod contract;
#[cfg(feature = "laravel")]
mod definition;
#[cfg(feature = "laravel")]
pub(crate) mod diagnostics;
#[cfg(feature = "laravel")]
pub mod directive_completion;
#[cfg(feature = "laravel")]
pub mod directives;
#[cfg(feature = "laravel")]
pub(crate) mod discovery;
#[cfg(feature = "laravel")]
pub(crate) mod echo_delimiter;
#[cfg(feature = "laravel")]
mod folding;
#[cfg(feature = "laravel")]
pub mod formatting;
#[cfg(feature = "laravel")]
mod hover;
#[cfg(feature = "laravel")]
pub(crate) mod implicit_props;
#[cfg(feature = "laravel")]
pub(crate) mod layout;
#[cfg(feature = "laravel")]
pub(crate) mod livewire_views;
#[cfg(feature = "laravel")]
mod lowering;
#[cfg(feature = "laravel")]
pub(crate) mod markers;
#[cfg(feature = "laravel")]
pub(crate) mod multi_file;
#[cfg(feature = "laravel")]
pub(crate) mod outline;
#[cfg(feature = "laravel")]
pub(crate) mod pairing;
#[cfg(feature = "laravel")]
pub mod preprocessor;
#[cfg(feature = "laravel")]
pub(crate) mod rename;
#[cfg(feature = "laravel")]
mod semantic_tokens;
#[cfg(feature = "laravel")]
pub(crate) mod shared_vars;
#[cfg(feature = "laravel")]
pub(crate) mod signature;
#[cfg(feature = "laravel")]
pub mod source_map;
#[cfg(feature = "laravel")]
pub(crate) mod state;
#[cfg(feature = "laravel")]
pub(crate) mod translate;
#[cfg(feature = "laravel")]
pub(crate) mod unknown_components;
#[cfg(feature = "laravel")]
pub(crate) mod use_block;
#[cfg(feature = "laravel")]
pub(crate) mod use_directive;
#[cfg(feature = "laravel")]
pub(crate) mod view_call_walker;
#[cfg(feature = "laravel")]
pub(crate) mod view_paths;
#[cfg(feature = "laravel")]
pub(crate) mod wire_attributes;

#[cfg(feature = "laravel")]
mod names;

#[cfg(feature = "laravel")]
pub use names::*;
#[cfg(feature = "laravel")]
pub use view_paths::discover_view_paths;

#[cfg(feature = "laravel")]
pub(crate) use blocks::BlockKind;
#[cfg(feature = "laravel")]
pub(crate) use call_site_inference::BladeScope;
#[cfg(feature = "laravel")]
pub(crate) use code_actions::{build_use_directive_deletion_edit, range_touches_template_import};
#[cfg(feature = "laravel")]
pub(crate) use markers::{forwards_scope, with_marker_stubs};
#[cfg(feature = "laravel")]
pub(crate) use rename::collect_use_directive_edits;
#[cfg(feature = "laravel")]
pub(crate) use use_block::analyze_blade_use_block;
#[cfg(feature = "laravel")]
pub(crate) use use_directive::find_use_directive;

/// Number of lines the Blade preprocessor injects as a prologue
/// (<?php header, the `$errors`, `$__env` and `$app` declarations, wrapper function, etc.).
pub const PROLOGUE_LINES: u32 = 8;

#[cfg(not(feature = "laravel"))]
mod disabled;
#[cfg(not(feature = "laravel"))]
pub(crate) use disabled::*;

#[cfg(all(test, feature = "laravel"))]
mod tests {
    use super::*;

    #[test]
    fn test_is_blade_file_by_extension() {
        assert!(is_blade_file("file:///app/views/welcome.blade.php"));
        assert!(!is_blade_file("file:///app/controllers/Home.php"));
    }

    #[test]
    fn test_is_blade_file_by_language_id() {
        let backend = crate::Backend::test_defaults();
        // Not blade by extension
        let uri = "file:///app/views/welcome.php";
        assert!(!backend.is_blade_file(uri));

        // Register via language_id
        backend.blade.uris.write().insert(uri.to_string());
        assert!(backend.is_blade_file(uri));
    }

    #[test]
    fn template_kind_reads_only_real_component_directives() {
        let view = "file:///resources/views/page.blade.php";
        assert_eq!(
            template_kind(view, "@props(['caption'])\n"),
            TemplateKind::Component
        );
        assert_eq!(
            template_kind(view, "@aware(['color'])\n"),
            TemplateKind::Component
        );
        // A dynamic list is still a component; the directive is the signal.
        assert_eq!(
            template_kind(view, "@props($dynamic)\n"),
            TemplateKind::Component
        );
        // Inert to Blade, so it makes nothing a component.
        assert_eq!(
            template_kind(view, "{{-- @props(['caption']) --}}\n"),
            TemplateKind::View
        );
        assert_eq!(
            template_kind(view, "@php\n$x = \"@props(['caption'])\";\n@endphp\n"),
            TemplateKind::View
        );
        // The path convention is conclusive on its own.
        assert_eq!(
            template_kind(
                "file:///resources/views/components/box.blade.php",
                "{{ $slot }}"
            ),
            TemplateKind::Component
        );
    }
}
