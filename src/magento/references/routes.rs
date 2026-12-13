//! Find References on a Magento action class lists the URL paths that reach
//! it beside the references to the class.  They are not references a rename
//! may rewrite: a path names the action by its route and folder, not by the
//! class's name.

use tower_lsp_server::gen_lsp_types::Location;

use crate::Backend;

use crate::symbol_map::{SymbolKind, SymbolSpan};
use crate::util::build_fqn;

impl Backend {
    /// Add the URL paths that reach the class `sym` declares or names to
    /// its `locations`.
    pub(crate) fn link_magento_route_references(
        &self,
        sym: &SymbolSpan,
        uri: &str,
        locations: &mut Vec<Location>,
    ) {
        if !self.is_magento_project() {
            return;
        }
        let fqn = match &sym.kind {
            SymbolKind::ClassDeclaration { name } => {
                let ctx = self.file_context(uri);
                build_fqn(name, ctx.namespace_at(sym.start).as_deref())
            }
            SymbolKind::ClassReference { name, is_fqn, .. } => {
                if *is_fqn {
                    name.to_string()
                } else {
                    self.file_context(uri).resolve_name_at(name, sym.start)
                }
            }
            _ => return,
        };
        for location in self.magento_url_path_references(&fqn) {
            if !locations.contains(&location) {
                locations.push(location);
            }
        }
    }
}
