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
pub(crate) const BLOCK_VARIABLE: &str = "$block";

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

    /// What a call on `$block` in the template at `uri` reads of the
    /// arguments the layouts give the blocks that render it:
    /// `getData('name')`, and the magic getter `getName()` where no class
    /// of the block declares it (`declares`), as `DataObject::__call()`
    /// maps it to the same key.  `None` when the layouts give no such
    /// argument, and for a file that is no template.
    pub(crate) fn magento_block_data_type(
        &self,
        uri: &str,
        read: BlockDataRead<'_>,
        declares: impl Fn(&str) -> bool,
    ) -> Option<PhpType> {
        let key = match read {
            BlockDataRead::GetData(key) => std::borrow::Cow::Borrowed(key),
            BlockDataRead::Getter(method) => {
                let rest = method
                    .get(..3)?
                    .eq_ignore_ascii_case("get")
                    .then(|| &method[3..])?;
                if rest.is_empty() || declares(method) {
                    return None;
                }
                std::borrow::Cow::Owned(data_key(rest))
            }
        };
        self.magento_block_arguments(uri)?
            .arguments
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, ty)| ty.clone())
    }

    /// The blocks that render the template at `uri`, with the arguments the
    /// layouts give them.  `None` for a file that is no template.
    pub(crate) fn magento_block_arguments(
        &self,
        uri: &str,
    ) -> Option<std::sync::Arc<super::layout::RenderingBlocks>> {
        if !self.is_magento_template(uri) {
            return None;
        }
        self.magento_template_rendering(&crate::util::uri_to_path(uri)?)
    }
}

impl Backend {
    /// Complete the name of an argument the layouts give the blocks that
    /// render the template at `uri` in `$block->getData('|')`.
    pub(crate) fn try_magento_block_data_completion(
        &self,
        uri: &str,
        content: &str,
        position: tower_lsp_server::gen_lsp_types::Position,
        code: &crate::completion::source::code_context::CodeContext<'_>,
    ) -> Option<tower_lsp_server::gen_lsp_types::CompletionResponse> {
        use tower_lsp_server::gen_lsp_types::{
            CompletionItem, CompletionItemKind, CompletionItemTextEdit, CompletionResponse, Range,
            TextEdit,
        };
        let cursor = crate::text_position::position_to_offset(content, position) as usize;
        let call = crate::completion::source::string_call::detect_string_call_context(
            content, cursor, code,
        )?;
        if call.arg_index != 0
            || call.is_static
            || !call.method_name.eq_ignore_ascii_case("getData")
            || call.subject.as_deref() != Some(BLOCK_VARIABLE)
        {
            return None;
        }
        let blocks = self.magento_block_arguments(uri)?;
        let prefix = call.partial.as_bytes();
        let range = Range {
            start: crate::text_position::offset_to_position(content, call.string_content_start),
            end: position,
        };
        let items: Vec<CompletionItem> = blocks
            .arguments
            .iter()
            .filter(|(name, _)| {
                name.as_bytes()
                    .get(..prefix.len())
                    .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
            })
            .enumerate()
            .map(|(at, (name, ty))| CompletionItem {
                label: name.clone(),
                kind: Some(CompletionItemKind::Property),
                detail: Some(ty.to_string()),
                sort_text: Some(format!("{at:05}")),
                filter_text: Some(name.clone()),
                text_edit: Some(CompletionItemTextEdit::TextEdit(TextEdit {
                    range,
                    new_text: name.clone(),
                })),
                ..Default::default()
            })
            .collect();
        (!items.is_empty()).then_some(CompletionResponse::CompletionItemList(items))
    }
}

/// A read of a block's data.
#[derive(Clone, Copy)]
pub(crate) enum BlockDataRead<'a> {
    /// `getData('key')`.
    GetData(&'a str),
    /// A call to the method of this name with no arguments.
    Getter(&'a str),
}

/// The data key a magic accessor reads, the rest of its name after `get`:
/// `DataObject::_underscore()`, which puts `_` before each capital and
/// each run of digits and lowercases the result (`ViewModel` is
/// `view_model`, `Address2` is `address_2`).
pub(crate) fn data_key(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 4);
    let mut in_digits = false;
    for c in name.chars() {
        let digit = c.is_ascii_digit();
        if c.is_ascii_uppercase() || (digit && !in_digits) {
            out.push('_');
        }
        in_digits = digit;
        out.push(c.to_ascii_lowercase());
    }
    out.trim_matches('_').to_string()
}
