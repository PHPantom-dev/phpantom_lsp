//! The variables Magento's PHP template engine hands a template.
//!
//! `Magento\Framework\View\TemplateEngine\Php::render()` includes a
//! template from inside the method, so the template sees the method's
//! `$block` parameter and `$this`, the engine, which forwards the calls it
//! has no method for to the block.  Before the include it extracts the
//! engine's `blockVariables`, which `app/etc/di.xml` fills with the
//! escaper, the secure HTML renderer, and the locale formatter.

use std::path::{Component, Path};

use super::{Area, MagentoComponents, TEMPLATE_EXTENSION};
use crate::Backend;

/// Each variable a template is handed, and the class it is at least.
///
/// `$block` is whichever block renders the template, which only the layout
/// names; every block that renders a template is a `Template`.
/// `$secureRenderer` is the renderer's generated proxy, a subclass.
pub(crate) const TEMPLATE_VARIABLES: [(&str, &str); 5] = [
    ("$block", "Magento\\Framework\\View\\Element\\Template"),
    ("$this", "Magento\\Framework\\View\\TemplateEngine\\Php"),
    ("$escaper", "Magento\\Framework\\Escaper"),
    (
        "$secureRenderer",
        "Magento\\Framework\\View\\Helper\\SecureHtmlRenderer",
    ),
    (
        "$localeFormatter",
        "Magento\\Framework\\Locale\\LocaleFormatter",
    ),
];

/// The class the variable `name` is handed to a template as.
pub(crate) fn template_variable_class(name: &str) -> Option<&'static str> {
    TEMPLATE_VARIABLES
        .iter()
        .find(|(variable, _)| *variable == name)
        .map(|(_, class)| *class)
}

impl MagentoComponents {
    /// Whether the file at `path` is a PHP template: a `.phtml` file under
    /// a module's `view/<area>/templates`, or under a theme's
    /// `Vendor_Module/templates`, where a theme overrides a module's
    /// templates.
    pub fn is_template(&self, path: &Path) -> bool {
        if path
            .extension()
            .is_none_or(|extension| extension != TEMPLATE_EXTENSION)
        {
            return false;
        }
        let path = &crate::util::canonical_path_for_comparison(path);
        if let Some(theme) = self.theme_holding(path) {
            let Ok(relative) = path.strip_prefix(&theme.dir) else {
                return false;
            };
            let mut parts = relative.components().map(folder_name);
            return matches!(
                (parts.next(), parts.next()),
                (Some(Some(module)), Some(Some("templates"))) if module.contains('_')
            );
        }
        let Some(module) = self.module_holding(path) else {
            return false;
        };
        let Ok(relative) = path.strip_prefix(&module.dir) else {
            return false;
        };
        let mut parts = relative.components().map(folder_name);
        matches!(
            (parts.next(), parts.next(), parts.next()),
            (Some(Some("view")), Some(Some(area)), Some(Some("templates")))
                if Area::from_folder(area).is_some()
        )
    }
}

/// The name of a path component that is a plain folder or file name.
fn folder_name(component: Component<'_>) -> Option<&str> {
    match component {
        Component::Normal(name) => name.to_str(),
        _ => None,
    }
}

impl Backend {
    /// Whether the file at `uri` is a template of the workspace's Magento
    /// projects, which Magento's template engine hands
    /// [`TEMPLATE_VARIABLES`].
    pub(crate) fn is_magento_template(&self, uri: &str) -> bool {
        // Checked first: this runs for every file whose top level is walked.
        if !uri.ends_with(TEMPLATE_EXTENSION) || !self.is_magento_project() {
            return false;
        }
        crate::util::uri_to_path(uri)
            .is_some_and(|path| self.magento.components.read().is_template(&path))
    }
}
