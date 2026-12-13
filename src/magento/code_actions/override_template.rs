//! "Override in theme" for a Magento template: copy the version a theme
//! renders into the theme, at `<theme>/<Vendor_Module>/templates/<path>`,
//! where Magento picks it over the module's.
//!
//! Offered on a template name (in a block's PHP or a layout), for each of
//! the project's own themes that has no version of the template yet, and
//! in a module's template file, for each such theme that renders that very
//! file.  A layout's or a template's area limits the themes to that area's,
//! unless it is `base`, which every area falls back to.

use std::path::Path;

use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::diagnostics::checked_byte_range_to_lsp_range;
use crate::magento::template_names::TemplateOverride;
use crate::magento::{Area, TEMPLATE_EXTENSION};
use crate::symbol_map::{StringKeyKind, SymbolKind};
use crate::text_position::ranges_overlap;

impl Backend {
    pub(crate) fn collect_override_magento_template_actions(
        &self,
        uri: &str,
        content: &str,
        params: &CodeActionParams,
        out: &mut Vec<CodeActionResponse>,
    ) {
        if !self.is_magento_project() || !self.caps().file_create {
            return;
        }
        let path = crate::util::uri_to_path(uri);
        let overrides = match self.template_name_at(uri, content, params) {
            Some(key) => {
                // A layout renders in its own area; a block's PHP can be
                // rendered in any.
                let area = path
                    .as_deref()
                    .filter(|_| {
                        crate::magento::xml_names::xml_kind(uri)
                            == Some(crate::magento::xml_names::XmlKind::Layout)
                    })
                    .and_then(|path| self.magento_components().area_of(path));
                self.magento_template_overrides(&key, area)
            }
            None => match path {
                Some(path) => self.module_template_overrides(&path),
                None => return,
            },
        };

        for TemplateOverride {
            theme,
            target,
            source,
        } in overrides
        {
            let Some(target_uri) = crate::util::path_to_url(&target) else {
                continue;
            };
            let Some(copy) = self
                .open_buffer_at_path(&source)
                .map(|buffer| buffer.to_string())
                .or_else(|| std::fs::read_to_string(&source).ok())
            else {
                continue;
            };
            out.push(CodeActionResponse::CodeAction(CodeAction {
                title: format!("Override in theme '{theme}'"),
                kind: Some(CodeActionKind::Refactor),
                diagnostics: None,
                edit: Some(crate::code_actions::create_file_edit(
                    target_uri.clone(),
                    copy,
                    Vec::new(),
                )),
                command: Some(self.build_code_lens_command(
                    "Open the theme's template".to_string(),
                    target_uri,
                    Position::new(0, 0),
                )),
                is_preferred: None,
                disabled: None,
                data: None,
                tags: None,
            }));
        }
    }

    /// The key of the template name the request range touches.
    fn template_name_at(
        &self,
        uri: &str,
        content: &str,
        params: &CodeActionParams,
    ) -> Option<String> {
        let symbol_map = self.symbol_map_for(uri)?;
        symbol_map.spans.iter().find_map(|span| {
            let SymbolKind::StringKey {
                kind: StringKeyKind::MagentoTemplate,
                key,
                ..
            } = &span.kind
            else {
                return None;
            };
            let range =
                checked_byte_range_to_lsp_range(content, span.start as usize, span.end as usize)?;
            ranges_overlap(&range, &params.range).then(|| key.clone())
        })
    }

    /// The themes the module template at `path` can be overridden in: those
    /// of its area that render this very file.
    fn module_template_overrides(&self, path: &Path) -> Vec<TemplateOverride> {
        if path
            .extension()
            .is_none_or(|extension| extension != TEMPLATE_EXTENSION)
        {
            return Vec::new();
        }
        let path = crate::util::canonical_path_for_comparison(path);
        let components = self.magento_components();
        let Some(module) = components.module_at(&path) else {
            return Vec::new();
        };
        let Ok(relative) = path.strip_prefix(&module.dir) else {
            return Vec::new();
        };
        let parts: Vec<&str> = relative
            .components()
            .filter_map(|part| part.as_os_str().to_str())
            .collect();
        let ["view", area, "templates", template @ ..] = parts.as_slice() else {
            return Vec::new();
        };
        let Some(area) = Area::from_folder(area) else {
            return Vec::new();
        };
        if template.is_empty() {
            return Vec::new();
        }
        let key = format!("{}::{}", module.name, template.join("/"));
        let mut overrides = self.magento_template_overrides(&key, Some(area));
        overrides.retain(|candidate| candidate.source == path);
        overrides
    }
}
