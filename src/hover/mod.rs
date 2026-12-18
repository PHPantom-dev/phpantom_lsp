//! Hover support (`textDocument/hover`).
//!
//! This module resolves the symbol under the cursor and returns a
//! human-readable description including type information, method
//! signatures, and docblock descriptions.
//!
//! The implementation reuses the same symbol-map lookup that powers
//! go-to-definition, and the same type-resolution pipeline that
//! powers completion.
//!
//! [`Backend::handle_hover`] dispatches by symbol kind into the sibling
//! submodules: [`member`] (methods / properties / constants),
//! [`variable`], [`class`] (also `self` / `static` / `parent` / `$this`),
//! [`function`], [`constants`], and [`laravel`]; [`see_refs`] and
//! [`templates`] serve several of them.  The [`formatting`] submodule
//! holds the shared Markdown builders.

mod class;
mod constants;
mod expression_type;
pub(crate) mod formatting;
mod function;
mod member;
mod see_refs;
mod string_keys;
mod templates;
mod variable;

use tower_lsp_server::gen_lsp_types::*;

use crate::class_lookup::Fqn;
use crate::class_lookup::find_class_at_offset;
use crate::references::MemberRefKind;
use crate::resolution::FileLoaders;
use crate::symbol_map::{SymbolKind, SymbolSpan};
use crate::type_engine::call_resolution::NamedArgumentDeclaration;
use crate::types::*;
use crate::{Backend, ClassCompletionOrigin};

use crate::laravel::hover_command_own_param;
pub(crate) use formatting::*;

// Re-export `pub(crate)` items so external callers keep using `crate::hover::`.
pub(crate) use formatting::{
    extract_description_from_info, extract_var_description_from_info, hover_for_function,
    shorten_php_type,
};
pub(crate) use member::{MemberKindForOrigin, find_declaring_class};

/// A symbol-map hit's position, with the file's context and loaders read
/// once for whichever hover path the symbol's kind takes.
struct HoverSite<'a> {
    uri: &'a str,
    content: &'a str,
    offset: u32,
    ctx: &'a FileContext,
    loaders: &'a FileLoaders<'a>,
}

impl HoverSite<'_> {
    /// The class the hovered code is written in, if any.
    fn current_class(&self) -> Option<&ClassInfo> {
        self.loaders.enclosing_class(self.offset)
    }
}

/// Whether PHP's embedded stubs declare `name`.
///
/// A stub path that redeclares one of PHP's own classes or functions (a
/// phpstorm-stubs checkout, say) still describes PHP, so hover gives those
/// the PHP badge rather than naming the stub path.
fn embedded_stub_declares(index: &crate::ci_map::CiMap<&'static str>, name: &str) -> bool {
    index.contains_key(name.strip_prefix('\\').unwrap_or(name))
}

impl Backend {
    /// Return a Markdown provenance line for a class FQN, or `None` for
    /// project-local classes.
    pub(crate) fn provenance_line_for_class(&self, fqn: &str) -> Option<String> {
        let class_uri = self.class_declaration_uri(fqn)?;
        if self.is_external_stub_uri(&class_uri)
            && embedded_stub_declares(&self.stub_index.read(), fqn)
        {
            return format_provenance_line(ClassCompletionOrigin::CoreStub, None);
        }
        let (origin, pkg_name) = self.package_info_for_uri(&class_uri);
        format_provenance_line(origin, pkg_name.as_deref())
    }

    /// Return a Markdown provenance line for a function by name.
    ///
    /// By the time hover asks for provenance the function has already
    /// been resolved, so `global_functions` holds its defining URI
    /// (including `phpantom-stub-fn://` for built-ins). Falls back to
    /// the autoload index for functions discovered by the byte-level
    /// scan but not yet parsed.
    pub(crate) fn provenance_line_for_function(&self, func_name: &str) -> Option<String> {
        let uri = self
            .symbols
            .global_functions
            .read()
            .get(func_name)
            .map(|(uri, _)| uri.clone());
        if let Some(uri) = uri {
            if self.is_external_stub_uri(&uri)
                && embedded_stub_declares(&self.stub_function_index.read(), func_name)
            {
                return format_provenance_line(ClassCompletionOrigin::CoreStub, None);
            }
            let (origin, pkg_name) = self.package_info_for_uri(&uri);
            return format_provenance_line(origin, pkg_name.as_deref());
        }
        let path = self
            .symbols
            .autoload_function_index
            .read()
            .get(func_name)
            .cloned()?;
        if self.has_external_stubs()
            && self.external_stubs().contains_path(&path)
            && embedded_stub_declares(&self.stub_function_index.read(), func_name)
        {
            return format_provenance_line(ClassCompletionOrigin::CoreStub, None);
        }
        let (origin, pkg_name) = self.package_info_for_path(&path);
        format_provenance_line(origin, pkg_name.as_deref())
    }

    /// Handle a `textDocument/hover` request.
    ///
    /// Returns `Some(Hover)` when the symbol under the cursor can be
    /// resolved to a meaningful description, or `None` when resolution
    /// fails or the cursor is not on a navigable symbol.
    pub fn handle_hover(&self, uri: &str, content: &str, position: Position) -> Option<Hover> {
        // Inside a request this re-enters the scope `with_file_content`
        // opened; a caller holding its own content (the type-assertion
        // runner, in-process tests) gets the same caches a request does.
        let _scope = self.enter_request_scope_borrowed(uri, content);
        let offset = crate::text_position::position_to_offset(content, position);
        if let Some(hover) = self.tempest_view_argument_hover(uri, content, position) {
            return Some(hover);
        }

        // An attribute read off a Twig variable is no span of the
        // template's map: what it reads depends on the variable's type.
        if self.is_twig_template_uri(uri)
            && let Some(Some(hover)) =
                crate::util::catch_panic_unwind_safe("hover", uri, Some(position), || {
                    self.twig_attribute_hover(uri, content, offset as usize)
                })
        {
            return Some(hover);
        }

        if let Some(symbol) = self.lookup_symbol_map(uri, offset)
            && let Some(Some(mut hover)) =
                crate::util::catch_panic_unwind_safe("hover", uri, Some(position), || {
                    self.hover_from_symbol(&symbol, uri, content, offset)
                })
        {
            hover.range = Some(symbol_span_to_range(content, &symbol));
            return Some(hover);
        }

        // Retry one byte earlier for end-of-token edge cases.
        if offset > 0
            && let Some(symbol) = self.lookup_symbol_map(uri, offset - 1)
            && let Some(Some(mut hover)) =
                crate::util::catch_panic_unwind_safe("hover", uri, Some(position), || {
                    self.hover_from_symbol(&symbol, uri, content, offset - 1)
                })
        {
            hover.range = Some(symbol_span_to_range(content, &symbol));
            return Some(hover);
        }

        if let Some(hover) = self.validation_string_hover(uri, content, position) {
            return Some(hover);
        }

        // A table or column a `yiisoft/db` query names.
        if let Some(hover) = self.yii_query_hover(uri, content, offset) {
            return Some(hover);
        }

        // ── model-property<Model> string hover ─────────────────
        // When the cursor is inside a string argument whose parameter
        // is typed as model-property<Model>, show the property's type
        // and source info (same as hovering over $model->property).
        if let Some(hover) = self.try_model_property_hover(uri, content, position) {
            return Some(hover);
        }

        // ── dropped trailing statement ──────────────────────────
        // An incomplete construct at the end of a file (`$obj->` or
        // `Foo::` with nothing typed after it yet) is a parse error mago's
        // recovery drops entirely rather than keeping as an error node, so
        // the symbol map has no span there at all — not just a gap between
        // spans, but nothing past the last one it could build. Recover the
        // bare `$variable` or class name touching the cursor from the raw
        // text and feed it into the same variable/class hover paths a
        // symbol-map hit would have used.
        if let Some(hover) = self.hover_dropped_tail_identifier(uri, content, offset) {
            return Some(hover);
        }

        None
    }

    /// Fallback for [`handle_hover`] when the symbol map has nothing at or
    /// after `offset`: read the `$variable` or bare identifier touching the
    /// cursor directly from `content` and hover it through the normal
    /// variable/class paths.
    ///
    /// Only consulted when nothing in the map extends this far, so it never
    /// second-guesses successfully parsed code, and a cursor inside a
    /// string literal or comment is left alone.
    fn hover_dropped_tail_identifier(
        &self,
        uri: &str,
        content: &str,
        offset: u32,
    ) -> Option<Hover> {
        let last_span_end = {
            let map = self.symbol_map_for(uri)?;
            if !map.spans.iter().all(|s| s.end <= offset) {
                return None;
            }
            map.spans.iter().map(|s| s.end).max().unwrap_or(0)
        };

        let (is_variable, name, token_start) = identifier_token_at(content, offset as usize)?;
        // Text past the last span is not necessarily code: a string literal
        // or comment there is left alone, as one before it is.
        if inside_string_or_comment(
            content.as_bytes(),
            last_span_end as usize,
            token_start as usize,
        ) {
            return None;
        }

        let ctx = self.file_context_at(uri, offset);
        let current_class = find_class_at_offset(&ctx.classes, offset);

        let mut hover = if is_variable {
            self.hover_variable(&name, uri, content, offset, current_class, &ctx)?
        } else {
            let class_loader = self.class_loader(&ctx);
            self.hover_class_reference(&name, uri, content, &class_loader, offset)?
        };
        let token_end = token_start + name.len() as u32 + u32::from(is_variable);
        hover.range = Some(Range {
            start: crate::text_position::offset_to_position(content, token_start as usize),
            end: crate::text_position::offset_to_position(content, token_end as usize),
        });
        Some(hover)
    }

    /// Hover for a named-argument label: the property it fills when the
    /// parameter promotes one, and the parameter itself otherwise.
    ///
    /// A label is the only spelling of a parameter outside its declaration,
    /// so it is worth the same hover the parameter would show.  This is what
    /// makes `#[Foo(bar: 1)]` hover `bar` whether or not `Foo`'s constructor
    /// promotes it, and what hovers a label at a built-in, whose declaration
    /// has no text to navigate to.
    fn hover_named_argument(&self, uri: &str, content: &str, symbol: &SymbolSpan) -> Option<Hover> {
        let declaration = self.named_argument_declaration(uri, content, symbol)?;
        if declaration.promotes_property
            && let Some(hover) = self.hover_promoted_property(&declaration)
        {
            return Some(hover);
        }
        Some(make_hover(parameter_hover_body(declaration.parameter?)))
    }

    /// The hover of the property a promoted parameter declares, which is the
    /// member a label naming that parameter is also a reference to.
    fn hover_promoted_property(&self, declaration: &NamedArgumentDeclaration) -> Option<Hover> {
        let owner = self.find_or_load_class(declaration.class.as_ref()?)?;
        let class_loader = |name: Fqn<'_>| self.find_or_load_class(&name);
        let bare = declaration
            .parameter
            .as_ref()
            .map(|parameter| parameter.bare_name());
        // The promoted property is declared at its parameter's own token; a
        // property of the same name elsewhere is a different member.
        let property = owner.properties.iter().find(|property| {
            declaration
                .name_token
                .is_some_and(|token| property.name_offset == token.0)
                || bare.is_some_and(|name| property.name == name)
        })?;
        Some(self.hover_for_property(property, &owner, &class_loader))
    }

    /// Dispatch a symbol-map hit to the hover path for its kind.
    fn hover_from_symbol(
        &self,
        symbol: &SymbolSpan,
        uri: &str,
        content: &str,
        cursor_offset: u32,
    ) -> Option<Hover> {
        let ctx = self.file_context_at(uri, cursor_offset);
        let loaders = self.file_loaders(&ctx);
        let site = HoverSite {
            uri,
            content,
            offset: cursor_offset,
            ctx: &ctx,
            loaders: &loaders,
        };

        // A Drupal hook implementation's name, outside the hook part the
        // map gives its own span, still names the hook.
        if let SymbolKind::FunctionCall {
            is_definition: true,
            ..
        } = symbol.kind
            && let Some(map) = self.symbol_map_for(uri)
            && let Some(SymbolSpan {
                kind: SymbolKind::StringKey { kind, key, .. },
                start,
                ..
            }) = self.drupal_hook_of_function(&map, symbol)
        {
            return self
                .string_key_kind_enabled(*kind)
                .then(|| self.hover_string_key(kind, key, uri, *start))
                .flatten();
        }

        match &symbol.kind {
            SymbolKind::Variable { name } | SymbolKind::CompactVariable { name } => {
                self.hover_variable_symbol(&site, symbol, name)
            }
            SymbolKind::MemberAccess {
                subject_text,
                member_name,
                is_static,
                docblock_ref,
                ..
            } => self.hover_member_access(
                &site,
                subject_text,
                member_name,
                *is_static,
                MemberRefKind::of_access(symbol)?,
                *docblock_ref,
            ),
            SymbolKind::NamedArgument { .. } => self.hover_named_argument(uri, content, symbol),
            SymbolKind::ClassReference {
                name,
                is_fqn,
                context,
            } => self.hover_class_symbol(&site, name, *is_fqn, *context),
            SymbolKind::SelfStaticParent(ssp_kind) => {
                self.hover_self_static_parent(&site, *ssp_kind)
            }
            // The user is already at the declaration: hover would just
            // repeat the signature, docblock or value that is on screen.
            SymbolKind::ClassDeclaration { .. }
            | SymbolKind::MemberDeclaration { .. }
            | SymbolKind::NamespaceDeclaration { .. }
            | SymbolKind::FunctionCall {
                is_definition: true,
                ..
            }
            | SymbolKind::ConstantReference {
                is_definition: true,
                ..
            } => None,
            SymbolKind::FunctionCall {
                name,
                is_docblock_reference,
                ..
            } => self.hover_function_symbol(&site, symbol.start, name, *is_docblock_reference),
            SymbolKind::ConstantReference { name, .. } => {
                self.hover_constant_reference(&site, symbol.start, name)
            }
            SymbolKind::StringKey { kind, key, .. } => {
                if !self.string_key_kind_enabled(*kind) {
                    return None;
                }
                self.hover_string_key(kind, key, uri, symbol.start)
            }
            SymbolKind::CommandOwnParam {
                name, is_option, ..
            } => hover_command_own_param(content, cursor_offset as usize, name, *is_option),
            SymbolKind::LaravelMacroString { .. }
            | SymbolKind::Keyword
            | SymbolKind::CastType
            | SymbolKind::ServiceArgument { .. }
            | SymbolKind::Comment => None,
        }
    }
}

/// Whether `target` lies inside a string literal or comment, scanning
/// from `from`, a point known to be outside both.
fn inside_string_or_comment(bytes: &[u8], from: usize, target: usize) -> bool {
    let mut pos = from;
    while pos < target {
        let end = match bytes[pos] {
            b'\'' | b'"' => crate::text_scan::skip_string_forward(bytes, pos),
            _ => match crate::text_scan::skip_php_comment(bytes, pos) {
                Some(end) => end,
                None => {
                    pos += 1;
                    continue;
                }
            },
        };
        if end > target {
            return true;
        }
        pos = end;
    }
    false
}

/// Whether `c` can appear inside a PHP identifier.  PHP allows every byte
/// from `0x80` up, which is why this is not just `is_alphanumeric`.
fn is_php_identifier_char(c: char) -> bool {
    c == '_' || c.is_ascii_alphanumeric() || (c as u32) >= 0x80
}

/// Find the `$variable` or bare identifier touching byte offset `offset`
/// in `content`, for cursor positions no AST node covers.
///
/// Returns `(is_variable, name, token_start)`: `name` excludes the `$`
/// sigil, and `token_start` is the byte offset of the `$` for a variable
/// or of the identifier's first byte otherwise. `None` when the offset
/// (or the byte just before it, for end-of-token cursors) does not sit on
/// an identifier character.
fn identifier_token_at(content: &str, offset: usize) -> Option<(bool, String, u32)> {
    let anchor = if content
        .get(offset..)
        .and_then(|s| s.chars().next())
        .is_some_and(is_php_identifier_char)
    {
        offset
    } else {
        let prev = content.get(..offset).and_then(|s| s.chars().next_back())?;
        if !is_php_identifier_char(prev) {
            return None;
        }
        offset - prev.len_utf8()
    };

    let mut start = anchor;
    while start > 0 {
        let Some(prev) = content[..start].chars().next_back() else {
            break;
        };
        if !is_php_identifier_char(prev) {
            break;
        }
        start -= prev.len_utf8();
    }

    let mut end = anchor;
    if let Some(c) = content[anchor..].chars().next()
        && is_php_identifier_char(c)
    {
        end += c.len_utf8();
    }
    while end < content.len() {
        let Some(c) = content[end..].chars().next() else {
            break;
        };
        if !is_php_identifier_char(c) {
            break;
        }
        end += c.len_utf8();
    }

    let is_variable = start > 0 && content.as_bytes()[start - 1] == b'$';
    let name = content[start..end].to_string();
    let token_start = if is_variable { start - 1 } else { start };
    Some((is_variable, name, token_start as u32))
}

/// A parameter as hover spells its declaration: the type it accepts, the
/// `&` or `...` it was written with, its default, and its `@param` text.
fn parameter_hover_body(parameter: ParameterInfo) -> String {
    let mut line = String::from("```php\n<?php\n");
    if let Some(ty) = parameter
        .type_hint
        .as_ref()
        .or(parameter.native_type_hint.as_ref())
    {
        line.push_str(&ty.to_string());
        line.push(' ');
    }
    if parameter.is_reference {
        line.push('&');
    }
    if parameter.is_variadic {
        line.push_str("...");
    }
    line.push_str(&parameter.name);
    if let Some(default) = &parameter.default_value {
        line.push_str(" = ");
        line.push_str(default);
    }
    let block = format!("{line}\n```");
    match &parameter.description {
        Some(description) => format!("{block}\n\n{description}"),
        None => block,
    }
}

#[cfg(test)]
mod tests;
