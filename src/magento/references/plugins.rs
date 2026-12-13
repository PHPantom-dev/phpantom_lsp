//! Find References on a method of a Magento project lists the plugin
//! methods that intercept it beside its calls.  They are not references a
//! rename may rewrite: `beforeSave()` keeps its prefix whatever `save()` is
//! renamed to.

use tower_lsp_server::gen_lsp_types::Location;

use crate::Backend;

use crate::symbol_map::{SymbolKind, SymbolSpan};

impl Backend {
    /// Add the plugin methods that intercept the method `sym` declares or
    /// calls to its `locations`.
    pub(crate) fn link_magento_plugin_references(
        &self,
        sym: &SymbolSpan,
        uri: &str,
        content: &str,
        locations: &mut Vec<Location>,
    ) {
        if !self.is_magento_project() {
            return;
        }
        let (method, classes) = match &sym.kind {
            SymbolKind::MemberDeclaration {
                name,
                is_static: false,
                is_method: true,
            } => {
                let ctx = self.file_context(uri);
                let Some(class) =
                    crate::class_lookup::find_class_at_offset(&ctx.classes, sym.start)
                else {
                    return;
                };
                (name.as_str(), vec![class.fqn().to_string()])
            }
            SymbolKind::MemberAccess {
                subject_text,
                member_name,
                is_static: false,
                is_method_call: true,
                ..
            } => {
                let (Some(source), Some(file_content)) = (
                    self.symbol_map_source(uri, content),
                    self.reference_file_content(uri),
                ) else {
                    return;
                };
                let classes = self.resolve_subject_to_fqns(
                    subject_text.as_str(source),
                    false,
                    &self.file_context(uri),
                    sym.start,
                    &file_content,
                );
                (member_name.as_str(), classes)
            }
            _ => return,
        };
        for location in self.magento_plugin_method_locations(&classes, method) {
            if !locations.contains(&location) {
                locations.push(location);
            }
        }
    }
}
