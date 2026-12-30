//! What template languages share: the source mapping of the virtual PHP a
//! template is lowered to, and the layout of the HTML it is written in.

#[cfg(any(feature = "laravel", feature = "tempest"))]
pub(crate) mod attribute_names;
#[cfg(any(
    feature = "laravel",
    feature = "tempest",
    feature = "twig",
    feature = "yii"
))]
pub(crate) mod call_site;
pub(crate) mod edits;
mod format_options;
#[cfg(any(feature = "laravel", feature = "twig"))]
pub(crate) mod reindent;
#[cfg(any(feature = "laravel", feature = "tempest"))]
pub(crate) mod signature;
pub mod source_map;
pub mod source_spans;
mod translate;
pub(crate) mod use_block;

pub use format_options::TemplateFormatOptions;

#[cfg(all(test, feature = "laravel"))]
mod tests;

/// Name of the function a template's lowering wraps its body in, so that
/// collectors which only analyse function bodies see the template as
/// analysable code.
pub const WRAPPER_FUNCTION: &str = "__blade_template";

impl crate::Backend {
    /// Whether a document is lowered to PHP before analysis.
    pub(crate) fn is_php_template(&self, uri: &str) -> bool {
        self.is_tempest_view(uri) || self.is_blade_file(uri)
    }

    /// Whether `uri` is a template and the call whose arguments start at
    /// byte `args_start` of its virtual PHP `php` is one its lowering made.
    /// See [`source_map::TemplateSourceMap::is_generated_call`].
    pub(crate) fn is_template_lowering_call(
        &self,
        uri: &str,
        php: &str,
        args_start: usize,
    ) -> bool {
        self.is_php_template(uri)
            && self.template_source_map(uri).is_some_and(|map| {
                map.is_generated_call(php, args_start, |offset| {
                    crate::text_position::offset_to_position(php, offset)
                })
            })
    }
}
