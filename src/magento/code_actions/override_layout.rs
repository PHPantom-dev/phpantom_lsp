//! "Extend in theme" and "Override in theme" for a Magento layout file.
//!
//! In a module's layout, or a parent theme's, offered for each of the
//! project's own themes of its area that neither extends nor overrides it
//! yet.  Extending writes an empty file of the same name in the theme's
//! `Vendor_Module/layout/`, which Magento merges with the file; overriding
//! copies the file into `layout/override/base/` (for a module's) or
//! `layout/override/theme/<Vendor>/<parent>/` (for a parent theme's),
//! which Magento loads instead of it.

use std::path::Path;

use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::magento::layout::{LayoutOverride, layout_overrides};
use crate::xml::{XmlEvent, read};

/// The root element of a layout of handles, which a layout without one
/// gets.
const PAGE_ROOT: (&str, &str) = (
    "page",
    "urn:magento:framework:View/Layout/etc/page_configuration.xsd",
);

impl Backend {
    pub(crate) fn collect_override_magento_layout_actions(
        &self,
        uri: &str,
        content: &str,
        _params: &CodeActionParams,
        out: &mut Vec<CodeActionResponse>,
    ) {
        if !self.is_magento_project() || !self.caps().file_create {
            return;
        }
        let Some(path) = crate::util::uri_to_path(uri) else {
            return;
        };
        let overrides = layout_overrides(&path, &self.magento_components(), |dir| {
            self.package_info_for_path(dir).0 == crate::ClassCompletionOrigin::Project
        });
        if overrides.is_empty() {
            return;
        }
        let extension = empty_layout(content);
        for LayoutOverride {
            theme,
            extended,
            overridden,
        } in overrides
        {
            out.extend(self.create_layout_action(
                format!("Extend layout in theme '{theme}'"),
                &extended,
                extension.clone(),
            ));
            if let Some(overridden) = overridden {
                out.extend(self.create_layout_action(
                    format!("Override layout in theme '{theme}'"),
                    &overridden,
                    content.to_string(),
                ));
            }
        }
    }

    /// An action titled `title` that creates the file at `path` holding
    /// `text` and opens it.
    fn create_layout_action(
        &self,
        title: String,
        path: &Path,
        text: String,
    ) -> Option<CodeActionResponse> {
        let target_uri = crate::util::path_to_url(path)?;
        Some(CodeActionResponse::CodeAction(CodeAction {
            title,
            kind: Some(CodeActionKind::Refactor),
            diagnostics: None,
            edit: Some(crate::code_actions::create_file_edit(
                target_uri.clone(),
                text,
                Vec::new(),
            )),
            command: Some(self.build_code_lens_command(
                "Open the theme's layout".to_string(),
                target_uri,
                Position::new(0, 0),
            )),
            is_preferred: None,
            disabled: None,
            data: None,
            tags: None,
        }))
    }
}

/// A layout with nothing in it, of the same root element and schema as
/// `content`, the layout it extends.
fn empty_layout(content: &str) -> String {
    let root = read(content).find_map(|event| match event {
        XmlEvent::Start(element) => Some(element),
        _ => None,
    });
    let (name, schema) = match &root {
        Some(element) => (
            element.name(),
            element
                .attribute(&["xsi:noNamespaceSchemaLocation"])
                .map(|schema| schema.value.trim().to_string()),
        ),
        None => (PAGE_ROOT.0, Some(PAGE_ROOT.1.to_string())),
    };
    match schema.filter(|schema| !schema.is_empty()) {
        Some(schema) => format!(
            "<?xml version=\"1.0\"?>\n<{name} xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:noNamespaceSchemaLocation=\"{schema}\">\n</{name}>\n"
        ),
        None => format!("<?xml version=\"1.0\"?>\n<{name}>\n</{name}>\n"),
    }
}
