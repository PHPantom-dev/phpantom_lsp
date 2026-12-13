//! Lowering a Blade template to the virtual PHP the rest of the server
//! reads it as.

use std::sync::Arc;

use crate::Backend;
use crate::blade::call_site_inference::BladeScope;
use crate::parser::TemplateLowering;

impl Backend {
    /// Lower the Blade template at `uri` against the scope its renders
    /// give it, `None` when the file is no Blade template.
    pub(crate) fn lower_blade_template(
        &self,
        uri: &str,
        content: &str,
    ) -> Option<TemplateLowering> {
        if !self.is_blade_file(uri) {
            return None;
        }

        let injected = self
            .blade
            .injected_vars
            .read()
            .get(uri)
            .cloned()
            .unwrap_or_default();
        let components = self.blade_component_resolver(&injected.components);
        // Read under the guard rather than cloned: the set is small but
        // this runs on every keystroke in a template, and nothing the
        // preprocessor does can write it back.
        let directives = self.blade.directives.read();
        let own_class = crate::blade::template_component_class(uri, content);
        let (virtual_php, source_map) = crate::blade::preprocessor::preprocess_template(
            content,
            &injected.vars,
            crate::blade::template_kind(uri, content),
            injected.this_class.as_deref(),
            own_class.as_deref(),
            Some(&components),
            &directives,
        );
        Some(TemplateLowering {
            virtual_php: Arc::new(virtual_php),
            source_map,
            scope: Some(injected),
            tempest_scope: None,
        })
    }

    /// Whether a lowering seeded from `scope` describes variables the
    /// template at `uri` no longer has, since call-site re-inference wrote
    /// it a newer scope.
    pub(crate) fn is_stale_blade_scope(&self, uri: &str, scope: &BladeScope) -> bool {
        match self.blade.injected_vars.read().get(uri) {
            Some(current) => current != scope,
            None => *scope != BladeScope::default(),
        }
    }
}
