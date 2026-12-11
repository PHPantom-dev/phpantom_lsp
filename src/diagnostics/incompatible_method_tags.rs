//! An `@method` tag whose return type is not a subtype of the method it
//! redeclares.
//!
//! A tag names something `__call()` handles, so a tag for a method the
//! class inherits says nothing PHP acts on, but every tool that reads
//! PHPDoc takes its type at its word.  One that widens the inherited
//! return type hands every caller the wider type.  laravel-ide-helper
//! writes such a tag for `query()`, `newQuery()` and `newModelQuery()` on
//! every model (`Builder<static>|User`, where `query()` never returns a
//! `User`), and for the `SoftDeletes` scopes on every soft-deleting one.

use std::sync::Arc;

use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::atom::Atom;
use crate::class_lookup::{Fqn, ResolvedClassLoader, is_subtype_of_typed};
use crate::types::{ClassInfo, ClassLikeKind, MethodInfo};

use super::helpers::{FileDiagnosticContext, make_diagnostic};

pub(crate) const CODE: &str = "incompatible_method_tag";

/// The Eloquent model every query-factory tag laravel-ide-helper writes
/// redeclares a method of.
const ELOQUENT_MODEL: &str = "Illuminate\\Database\\Eloquent\\Model";

/// One `@method` tag that widens the method it redeclares.
pub(crate) struct IncompatibleMethodTag {
    /// Byte offset of the method name in the tag.
    pub(crate) name_offset: usize,
    /// Length of the method name.
    pub(crate) name_len: usize,
    pub(crate) message: String,
    /// The byte range of the docblock lines the tag spans, when removing it
    /// loses nothing: the inherited return type is a subtype of the tag's,
    /// so the inherited declaration already says everything the tag does.
    pub(crate) removal: Option<(usize, usize)>,
}

impl Backend {
    pub fn collect_incompatible_method_tag_diagnostics(
        &self,
        uri: &str,
        content: &str,
        out: &mut Vec<Diagnostic>,
    ) {
        let ctx = FileDiagnosticContext::gather(self, uri);
        self.collect_incompatible_method_tag_diagnostics_with_context(&ctx, uri, content, out);
    }

    pub(crate) fn collect_incompatible_method_tag_diagnostics_with_context(
        &self,
        ctx: &FileDiagnosticContext,
        uri: &str,
        content: &str,
        out: &mut Vec<Diagnostic>,
    ) {
        for tag in self.incompatible_method_tags(ctx, content) {
            if let Some(diagnostic) = self.incompatible_method_tag_diagnostic(uri, content, &tag) {
                out.push(diagnostic);
            }
        }
    }

    /// The diagnostic reported for `tag`, on the method name in the tag.
    pub(crate) fn incompatible_method_tag_diagnostic(
        &self,
        uri: &str,
        content: &str,
        tag: &IncompatibleMethodTag,
    ) -> Option<Diagnostic> {
        let range = self.offset_range_to_lsp_range(
            uri,
            content,
            tag.name_offset,
            tag.name_offset + tag.name_len,
        )?;
        Some(make_diagnostic(
            range,
            DiagnosticSeverity::Warning,
            CODE,
            tag.message.clone(),
        ))
    }

    /// Every `@method` tag on a class declared in the file whose return
    /// type is not a subtype of the method the class inherits under that
    /// name, from its parents, its traits (real methods or their own tags)
    /// or its interfaces.
    pub(crate) fn incompatible_method_tags(
        &self,
        ctx: &FileDiagnosticContext,
        content: &str,
    ) -> Vec<IncompatibleMethodTag> {
        let mut found = Vec::new();
        let class_loaders = self.resolved_class_loaders(&ctx.file);
        for class in ctx.file.classes.iter() {
            if matches!(class.kind, ClassLikeKind::Interface | ClassLikeKind::Trait) {
                continue;
            }
            let Some(doc) = class.doc_members.as_deref() else {
                continue;
            };
            if doc.methods.is_empty() {
                continue;
            }
            let class_loader = class_loaders.at(class.start_offset);
            let mut inherited = InheritedMethods::new(class, class_loader);
            for tag in &doc.methods {
                if let Some(found_tag) = check_tag(class, tag, &mut inherited, content) {
                    found.push(found_tag);
                }
            }
        }
        found
    }
}

/// What a class inherits, resolved the first time a tag needs it.
struct InheritedMethods<'a, 'l> {
    class: &'a ClassInfo,
    class_loader: &'a ResolvedClassLoader<'l>,
    base: Option<Arc<ClassInfo>>,
    tags: Option<Vec<Arc<MethodInfo>>>,
}

impl<'a, 'l> InheritedMethods<'a, 'l> {
    fn new(class: &'a ClassInfo, class_loader: &'a ResolvedClassLoader<'l>) -> Self {
        Self {
            class,
            class_loader,
            base: None,
            tags: None,
        }
    }

    /// The method the class inherits as `name` and the name of the class
    /// that declares it: a real method up the parent chain or in a trait
    /// first, since PHP reaches `__call()` only when there is none, then a
    /// tag on a trait, parent or interface.
    fn find(&mut self, name: &str) -> Option<(Arc<MethodInfo>, Atom)> {
        let (class, class_loader) = (self.class, self.class_loader);
        let base = self.base.get_or_insert_with(|| {
            crate::virtual_members::resolve::resolve_class_base_cached(class, class_loader)
        });
        if let Some(method) = base
            .methods
            .iter()
            .find(|m| !m.is_virtual && m.name.eq_ignore_ascii_case(name))
        {
            let declares = |c: &ClassInfo| c.get_method(name).is_some_and(|m| !m.is_virtual);
            let (source, _) =
                crate::inheritance::find_declaring_ancestor(class, class_loader, &declares)?;
            return Some((Arc::clone(method), source));
        }

        let tags = self.tags.get_or_insert_with(|| {
            crate::virtual_members::phpdoc::inherited_method_tags(class, class_loader)
        });
        let method = tags.iter().find(|m| m.name.eq_ignore_ascii_case(name))?;
        let declares = |c: &ClassInfo| {
            c.doc_members.as_deref().is_some_and(|doc| {
                doc.methods
                    .iter()
                    .any(|m| m.name.eq_ignore_ascii_case(name))
            })
        };
        let (source, _) =
            crate::inheritance::find_declaring_ancestor(class, class_loader, &declares)?;
        Some((Arc::clone(method), source))
    }

    /// The template parameters a type written up the class's ancestry can
    /// still name after the class's bindings were applied.
    fn template_params(&self, source: &str, method: &MethodInfo) -> Vec<Atom> {
        let mut names: Vec<Atom> = self.class.template_params.clone();
        for (_, ancestor) in crate::inheritance::ancestors(self.class, self.class_loader) {
            names.extend(ancestor.template_params.iter().copied());
        }
        if let Some(declaring) = (self.class_loader)(Fqn::new(source)) {
            names.extend(declaring.template_params.iter().copied());
        }
        names.extend(method.template_params().iter().copied());
        names
    }
}

fn check_tag(
    class: &ClassInfo,
    tag: &MethodInfo,
    inherited: &mut InheritedMethods<'_, '_>,
    content: &str,
) -> Option<IncompatibleMethodTag> {
    let tagged = tag.return_type.as_ref()?;
    // A method the class declares itself wins over the tag at every call,
    // and an override is checked against its parent on its own terms.
    if class
        .methods
        .iter()
        .any(|m| !m.is_virtual && m.name.eq_ignore_ascii_case(&tag.name))
    {
        return None;
    }
    let (method, source) = inherited.find(&tag.name)?;
    let declared = method.return_type.as_ref()?;

    // A type that still names a template parameter the class leaves
    // unbound is not one the tag can be measured against.
    if declared.references_any_name(&inherited.template_params(&source, &method)) {
        return None;
    }

    let fqn = class.fqn();
    let tagged_here = tagged.replace_self(&fqn);
    let declared_here = declared.replace_self(&fqn);
    let class_loader = inherited.class_loader;
    if is_subtype_of_typed(&tagged_here, &declared_here, class_loader) {
        return None;
    }

    let name_offset = class.doc_tag_offset(&tag.name, "method")? as usize;
    let removal = is_subtype_of_typed(&declared_here, &tagged_here, class_loader)
        .then(|| tag_line_span(content, name_offset))
        .flatten();

    let source = source.trim_start_matches('\\');
    let mut message = format!(
        "@method {}() returns {}, which is not compatible with {}::{}(): {}.",
        tag.name, tagged, source, method.name, declared,
    );
    if removal.is_some() {
        message.push_str(" Remove the tag to use the inherited declaration.");
    }
    if source == ELOQUENT_MODEL
        && matches!(method.name.as_str(), "query" | "newQuery" | "newModelQuery")
    {
        message.push_str(
            " Set ide-helper.write_query_methods to false to stop laravel-ide-helper writing it.",
        );
    }

    Some(IncompatibleMethodTag {
        name_offset,
        name_len: tag.name.len(),
        message,
        removal,
    })
}

/// The byte range of the docblock lines the tag at `offset` spans: its own
/// line and the description lines that continue it, each with its line
/// terminator.  `None` when the tag shares a line with the docblock's
/// delimiters, where removing the line would take more than the tag.
fn tag_line_span(content: &str, offset: usize) -> Option<(usize, usize)> {
    let start = content[..offset].rfind('\n').map_or(0, |nl| nl + 1);
    let line_end = |from: usize| {
        content[from..]
            .find('\n')
            .map_or(content.len(), |nl| from + nl + 1)
    };
    let first = &content[start..line_end(start)];
    if first.contains("/**") || first.contains("*/") {
        return None;
    }
    let mut end = line_end(start);
    while end < content.len() {
        let next_end = line_end(end);
        let line = content[end..next_end].trim();
        let text = line.trim_start_matches('*').trim();
        if line.contains("*/") || text.is_empty() || text.starts_with('@') {
            break;
        }
        end = next_end;
    }
    Some((start, end))
}
