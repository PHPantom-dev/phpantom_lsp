//! "Add view model" for a Magento layout block: write a class in a module's
//! `ViewModel` namespace implementing `ArgumentInterface`, and give it to
//! the block as its `view_model` argument, which its template reads with
//! `$block->getViewModel()`.
//!
//! Offered on the opening tag of a `<block>` or `<referenceBlock>` that has
//! no `view_model` argument yet.  The class goes in the module the layout
//! belongs to, or, for a theme's layout, the module that holds the block's
//! class, and only in a module of the project's own.

use std::path::Path;

use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::magento::Module;
use crate::magento::code_actions::create_hook::{
    NameWriter, NewHook, free_class_file, indent_unit, insert_at, position_of, render_class,
    upper_first, xml_escape,
};
use crate::magento::di::di_name;
use crate::magento::xml_names::{XmlKind, xml_kind};
use crate::xml::{XmlEvent, read};

const ARGUMENT_INTERFACE: &str = "Magento\\Framework\\View\\Element\\Block\\ArgumentInterface";

/// The argument a block's template reads with `getViewModel()`.
const VIEW_MODEL: &str = "view_model";

/// The block whose opening tag the cursor is on, and where its arguments
/// go.
struct BlockAt {
    /// `block` or `referenceBlock`.
    element: String,
    start: usize,
    end: usize,
    is_empty: bool,
    name: Option<String>,
    class: Option<String>,
    template: Option<String>,
    /// The block's own `<arguments>`: where its opening tag starts and
    /// ends, and whether it is empty.
    arguments: Option<(usize, usize, bool)>,
    has_view_model: bool,
}

impl Backend {
    pub(crate) fn collect_add_magento_view_model_actions(
        &self,
        uri: &str,
        content: &str,
        params: &CodeActionParams,
        out: &mut Vec<CodeActionResponse>,
    ) {
        if !self.is_magento_project()
            || !self.caps().file_create
            || xml_kind(uri) != Some(XmlKind::Layout)
        {
            return;
        }
        let cursor = crate::text_position::position_to_byte_offset(content, params.range.start);
        let Some(block) = block_at(content, cursor) else {
            return;
        };
        if block.has_view_model {
            return;
        }
        let Some(layout_path) = crate::util::uri_to_path(uri) else {
            return;
        };
        let Some(module) = self.view_model_module(uri, &layout_path, &block) else {
            return;
        };

        let base = view_model_base(&block);
        let Some((class_name, class_path)) = free_class_file(&module.dir.join("ViewModel"), &base)
        else {
            return;
        };
        let namespace = self.hook_namespace(&module, "ViewModel", &class_path);
        let class_fqn = format!("{namespace}\\{class_name}");
        let mut names = NameWriter::new(&namespace, &class_name);
        let interface = names.write_class(ARGUMENT_INTERFACE);
        let source = render_class(
            &namespace,
            &class_name,
            Some(&format!("implements {interface}")),
            &names,
            "",
            true,
        );
        let open_at = position_of(&source, &format!("class {class_name}"), "class ".len());

        let argument = format!(
            "<argument name=\"{VIEW_MODEL}\" xsi:type=\"object\">{}</argument>",
            xml_escape(&class_fqn)
        );
        let edit = argument_edit(content, &block, &argument);
        let title = match &block.name {
            Some(name) => format!("Add view model to block '{name}'"),
            None => "Add view model to block".to_string(),
        };
        let hook = NewHook {
            class_path,
            source,
            open_at,
            xml_path: layout_path,
            xml_new: None,
            xml_edit: Some(edit),
            also: Vec::new(),
        };
        if let Some(action) = self.hook_action(title, hook) {
            out.push(action);
        }
    }

    /// The module of the project's own the view model of `block`, in the
    /// layout at `path`, goes in: the layout's module, or for a theme's
    /// layout the first of the block's classes declared in such a module.
    fn view_model_module(&self, uri: &str, path: &Path, block: &BlockAt) -> Option<Module> {
        if self.magento_components().module_at(path).is_some() {
            return self.project_module_at(uri);
        }
        if self.package_info_for_path(path).0 != crate::ClassCompletionOrigin::Project {
            return None;
        }
        let di = self.magento_di();
        let classes: Vec<String> = match (&block.class, &block.name) {
            (Some(class), _) => vec![
                di.virtual_type_class(class, None)
                    .unwrap_or_else(|| class.clone()),
            ],
            (None, Some(name)) => self
                .magento_layout_names()
                .block_classes(name)
                .map(<[String]>::to_vec)
                .unwrap_or_default(),
            (None, None) => Vec::new(),
        };
        drop(di);
        classes.iter().find_map(|class| {
            let declared = self.class_declaration_uri(class)?;
            self.project_module_at(&declared)
        })
    }
}

/// The `<block>` or `<referenceBlock>` of the layout `content` whose
/// opening tag holds `cursor`.
fn block_at(content: &str, cursor: usize) -> Option<BlockAt> {
    let mut found: Option<BlockAt> = None;
    // The depth of each open element, and the depth of the found block.
    let mut depth = 0usize;
    let mut block_depth = 0usize;
    for event in read(content) {
        match event {
            XmlEvent::Start(element) => {
                let name = element.name();
                match &mut found {
                    None => {
                        if matches!(name, "block" | "referenceBlock")
                            && element.start() <= cursor
                            && cursor <= element.end()
                        {
                            let attribute = |attribute: &str| {
                                element
                                    .attribute(&[attribute])
                                    .map(|value| di_name(&value.value).to_string())
                                    .filter(|value| !value.is_empty())
                            };
                            let block = BlockAt {
                                element: name.to_string(),
                                start: element.start(),
                                end: element.end(),
                                is_empty: element.is_empty,
                                name: attribute("name"),
                                class: attribute("class"),
                                template: attribute("template"),
                                arguments: None,
                                has_view_model: false,
                            };
                            if element.is_empty {
                                return Some(block);
                            }
                            found = Some(block);
                            block_depth = depth + 1;
                        }
                    }
                    Some(block) => {
                        if depth == block_depth && name == "arguments" && block.arguments.is_none()
                        {
                            block.arguments =
                                Some((element.start(), element.end(), element.is_empty));
                        } else if depth == block_depth + 1
                            && name == "argument"
                            && block.arguments.is_some()
                            && element
                                .attribute(&["name"])
                                .is_some_and(|value| value.value.trim() == VIEW_MODEL)
                        {
                            block.has_view_model = true;
                        }
                    }
                }
                if !element.is_empty {
                    depth += 1;
                }
            }
            XmlEvent::End(_) => {
                if found.is_some() && depth == block_depth {
                    return found;
                }
                depth = depth.saturating_sub(1);
            }
            XmlEvent::Text(_) => {}
        }
    }
    found
}

/// The view model's class name, before a free one is found: the block's
/// name, or its template's file name, or its class's short name.
fn view_model_base(block: &BlockAt) -> String {
    let camel = |text: &str| -> String {
        text.split(|c: char| !c.is_ascii_alphanumeric())
            .map(upper_first)
            .collect()
    };
    let template = block.template.as_deref().map(|template| {
        let path = template
            .rsplit_once("::")
            .map_or(template, |(_, path)| path);
        let file = path.rsplit('/').next().unwrap_or(path);
        file.strip_suffix(".phtml").unwrap_or(file)
    });
    let class = block.class.as_deref().map(crate::util::short_name);
    [block.name.as_deref(), template, class]
        .into_iter()
        .flatten()
        .map(camel)
        .find(|name| name.starts_with(|c: char| c.is_ascii_alphabetic()))
        .unwrap_or_else(|| "Block".to_string())
}

/// The edit to the layout `content` that gives `block` the argument
/// `argument`, in its `<arguments>`, created when it has none.
fn argument_edit(content: &str, block: &BlockAt, argument: &str) -> TextEdit {
    let unit = indent_unit(content);
    match block.arguments {
        Some((start, end, false)) => {
            let indent = crate::code_actions::indent_of_line_at(content, start);
            insert_at(content, end, format!("\n{indent}{unit}{argument}"))
        }
        Some((start, end, true)) => {
            let indent = crate::code_actions::indent_of_line_at(content, start);
            close_empty(
                content,
                end,
                format!(">\n{indent}{unit}{argument}\n{indent}</arguments>"),
            )
        }
        None => {
            let indent = crate::code_actions::indent_of_line_at(content, block.start);
            let arguments = format!(
                "\n{indent}{unit}<arguments>\n{indent}{unit}{unit}{argument}\n{indent}{unit}</arguments>"
            );
            if block.is_empty {
                close_empty(
                    content,
                    block.end,
                    format!(">{arguments}\n{indent}</{}>", block.element),
                )
            } else {
                insert_at(content, block.end, arguments)
            }
        }
    }
}

/// The edit replacing the `/>` that ends an empty element at `end` with
/// `text`.
pub(super) fn close_empty(content: &str, end: usize, text: String) -> TextEdit {
    let slash = content[..end - 2].trim_end().len();
    TextEdit {
        range: Range::new(
            crate::text_position::offset_to_position(content, slash),
            crate::text_position::offset_to_position(content, end),
        ),
        new_text: text,
    }
}
