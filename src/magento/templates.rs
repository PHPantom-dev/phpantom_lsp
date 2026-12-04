//! The variables Magento's PHP template engine hands a template.
//!
//! `Magento\Framework\View\TemplateEngine\Php::render()` includes a
//! template from inside the method, so the template sees the method's
//! `$block` parameter and `$this`, the engine, which forwards the calls it
//! has no method for to the block.  Before the include it extracts the
//! engine's `blockVariables`, which `app/etc/di.xml` fills with the
//! escaper, the secure HTML renderer, and the locale formatter.

use std::path::{Component, Path};

use super::layout::{TEMPLATE_BLOCK, TemplateFile};
use super::{Area, MagentoComponents, TEMPLATE_EXTENSION};
use crate::Backend;
use crate::atom::atom;
use crate::php_type::PhpType;

/// The variable a template's block is handed in.
const BLOCK_VARIABLE: &str = "$block";

/// Each variable a template is handed, and the class it is at least.
///
/// `$block` is whichever block renders the template, which the layouts and
/// the blocks' own code name (see [`Backend::magento_template_variable_type`]);
/// every block that renders a template is a `Template`.  `$secureRenderer`
/// is the renderer's generated proxy, a subclass.
const TEMPLATE_VARIABLES: [(&str, &str); 5] = [
    (BLOCK_VARIABLE, TEMPLATE_BLOCK),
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

impl MagentoComponents {
    /// Whether the file at `path` is a PHP template: a `.phtml` file under
    /// a module's `view/<area>/templates`, or under a theme's
    /// `Vendor_Module/templates`, where a theme overrides a module's
    /// templates.
    pub fn is_template(&self, path: &Path) -> bool {
        self.template_file(path).is_some()
    }

    /// The template the file at `path` is, when it is one (see
    /// [`MagentoComponents::is_template`]).
    pub(crate) fn template_file(&self, path: &Path) -> Option<TemplateFile> {
        if path
            .extension()
            .is_none_or(|extension| extension != TEMPLATE_EXTENSION)
        {
            return None;
        }
        let path = &crate::util::canonical_path_for_comparison(path);
        if let Some(theme) = self.theme_holding(path) {
            let mut parts = path
                .strip_prefix(&theme.dir)
                .ok()?
                .components()
                .map(folder_name);
            let (Some(Some(module)), Some(Some("templates"))) = (parts.next(), parts.next()) else {
                return None;
            };
            if !module.contains('_') {
                return None;
            }
            return Some(TemplateFile {
                module: module.to_string(),
                path: joined(parts)?,
                area: theme.area,
                theme: Some(theme.name.clone()),
            });
        }
        let module = self.module_holding(path)?;
        let mut parts = path
            .strip_prefix(&module.dir)
            .ok()?
            .components()
            .map(folder_name);
        let (Some(Some("view")), Some(Some(area)), Some(Some("templates"))) =
            (parts.next(), parts.next(), parts.next())
        else {
            return None;
        };
        Some(TemplateFile {
            module: module.name.clone(),
            area: Area::from_folder(area)?,
            path: joined(parts)?,
            theme: None,
        })
    }
}

/// The rest of a path, with `/` between its parts.  `None` when a part is
/// no plain name.
fn joined<'a>(parts: impl Iterator<Item = Option<&'a str>>) -> Option<String> {
    let mut out = String::new();
    for part in parts {
        if !out.is_empty() {
            out.push('/');
        }
        out.push_str(part?);
    }
    (!out.is_empty()).then_some(out)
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

    /// The variables Magento's template engine hands the template at `uri`,
    /// with their types.  `None` for a file that is no template.
    pub(crate) fn magento_template_variables(
        &self,
        uri: &str,
    ) -> Option<Vec<(&'static str, PhpType)>> {
        if !self.is_magento_template(uri) {
            return None;
        }
        Some(
            TEMPLATE_VARIABLES
                .iter()
                .map(|(name, class)| {
                    let ty = match *name {
                        BLOCK_VARIABLE => self.magento_block_type(uri),
                        _ => PhpType::named(atom(class)),
                    };
                    (*name, ty)
                })
                .collect(),
        )
    }

    /// The type the variable `name` is handed to the template at `uri` as.
    /// `None` for a variable the engine does not hand it, and for a file
    /// that is no template.
    pub(crate) fn magento_template_variable_type(&self, uri: &str, name: &str) -> Option<PhpType> {
        let (_, class) = TEMPLATE_VARIABLES
            .iter()
            .find(|(variable, _)| *variable == name)?;
        if !self.is_magento_template(uri) {
            return None;
        }
        Some(match name {
            BLOCK_VARIABLE => self.magento_block_type(uri),
            _ => PhpType::named(atom(class)),
        })
    }

    /// The block classes that render the template at `uri`, as one type:
    /// a union when several do, and a `Template` when nothing names it.
    fn magento_block_type(&self, uri: &str) -> PhpType {
        let classes = crate::util::uri_to_path(uri)
            .and_then(|path| self.magento_template_block_classes(&path));
        match classes.as_deref() {
            Some([class]) => PhpType::named(atom(class)),
            Some(classes) if !classes.is_empty() => PhpType::union(
                classes
                    .iter()
                    .map(|class| PhpType::named(atom(class)))
                    .collect(),
            ),
            _ => PhpType::named(atom(TEMPLATE_BLOCK)),
        }
    }
}
