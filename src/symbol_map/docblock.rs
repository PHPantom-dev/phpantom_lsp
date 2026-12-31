//! Docblock symbol extraction helpers for the symbol map.
//!
//! This module scans PHPDoc comment blocks for the symbols the symbol map
//! cares about — type references in `@param`, `@return`, `@var`, `@extends`
//! and friends, the members `@method` and `@property` declare, `@template`
//! parameters, `@see` references, and the `$variables` a docblock names — and
//! emits [`SymbolSpan`] entries with file-level byte offsets.
//!
//! It works from the PHPDoc CST produced by `mago-phpdoc-syntax`, via
//! [`with_docblock_cst`].  The parser is anchored at the docblock's own
//! position in the file, so every type, identifier and variable node already
//! carries the offset we need, including nodes buried inside a type written
//! across continuation lines.  Nothing here re-derives tag structure from the
//! raw text: the grammar has already split type from variable from prose.

use std::borrow::Cow;

use mago_database::file::FileId;
use mago_phpdoc_syntax::cst::r#type as type_ast;
use mago_phpdoc_syntax::cst::{
    AssertPattern, ConstantExpression, Element, MethodTagValue, MethodTemplateParameterList,
    PropertyTagValue, Tag, TagValue, TemplateTagValue as CstTemplateTagValue,
    TemplateTagValueVariance, Text, TextSegment, Variable,
};
use mago_span::{HasSpan, Position, Span};
use mago_syntax::cst::*;

use crate::docblock::{TagKind, VarComment, tag_kind};

use crate::docblock::parser::{type_text, with_docblock_cst};
use crate::php_type::PhpType;
use crate::types::{TemplateVariance, trim_see_punctuation};

use super::{
    ClassRefContext, DocblockMemberRef, PropertyUse, SelfStaticParentKind, SubjectText, SymbolKind,
    SymbolSpan, TemplateParamDef, self_static_parent_kind,
};
use crate::util::strip_fqn_prefix;

// ─── Navigability filter ────────────────────────────────────────────────────

/// Returns `true` when a type name refers to a class/interface that the
/// user should be able to navigate to.
///
/// Uses simple string splitting instead of `PhpType::parse()` + `base_name()`
/// because this is called for every type span during symbol-map extraction
/// and must stay allocation-free.
pub(crate) fn is_navigable_type(name: &str) -> bool {
    let base = name.split('<').next().unwrap_or(name);
    let base = base.split('{').next().unwrap_or(base);
    let base = base.trim();
    if base.is_empty() {
        return false;
    }
    // A hyphenated spelling no keyword covers is a pseudo-type we have no model
    // for, not a class — PHP identifiers cannot contain `-`, so there is
    // nothing to navigate to and nothing to report as missing.
    !crate::php_type::is_keyword_type(base) && !crate::php_type::is_unmodelled_pseudo_type(base)
}

// ─── Span construction helpers ──────────────────────────────────────────────

/// Construct a `ClassReference` `SymbolSpan` from a raw identifier string.
///
/// Detects whether the name is fully-qualified (leading `\`) and sets
/// `is_fqn` accordingly.  The leading `\` is stripped from the stored
/// `name` in all cases.
pub(super) fn class_ref_span(start: u32, end: u32, raw_name: &str) -> SymbolSpan {
    class_ref_span_ctx(start, end, raw_name, ClassRefContext::Other)
}

/// Like [`class_ref_span`] but with an explicit [`ClassRefContext`].
pub(crate) fn class_ref_span_ctx(
    start: u32,
    end: u32,
    raw_name: &str,
    ctx: ClassRefContext,
) -> SymbolSpan {
    let is_fqn = raw_name.starts_with('\\');
    let name = crate::atom::atom(strip_fqn_prefix(raw_name));
    SymbolSpan {
        start,
        end,
        kind: SymbolKind::ClassReference {
            name,
            is_fqn,
            context: ctx,
        },
    }
}

// ─── Docblock text retrieval ────────────────────────────────────────────────

/// Like [`crate::docblock::get_docblock_text_for_node`] but also returns
/// the byte offset of the `/**` opening within the file.
pub fn get_docblock_text_with_offset<'a>(
    trivia: &'a [Trivia<'a>],
    content: &str,
    node: &impl HasSpan,
) -> Option<(&'a str, u32)> {
    use crate::atom::bytes_to_str;
    let node_start = node.span().start.offset;
    let candidate_idx = trivia.partition_point(|t| t.span.start.offset < node_start);
    if candidate_idx == 0 {
        return None;
    }

    let content_bytes = content.as_bytes();
    let mut covered_from = node_start;

    for i in (0..candidate_idx).rev() {
        let t = &trivia[i];
        let t_end = t.span.end.offset;

        let gap = content_bytes
            .get(t_end as usize..covered_from as usize)
            .unwrap_or(&[]);
        if !gap.iter().all(u8::is_ascii_whitespace) {
            return None;
        }

        match t.kind {
            TriviaKind::DocBlockComment => {
                return Some((bytes_to_str(t.value), t.span.start.offset));
            }
            TriviaKind::WhiteSpace
            | TriviaKind::SingleLineComment
            | TriviaKind::MultiLineComment
            | TriviaKind::HashComment => {
                covered_from = t.span.start.offset;
            }
        }
    }

    None
}

/// A docblock written above a statement in a body, which may be a plain
/// comment's (see [`VarComment`]).
pub(super) struct InlineDocblock<'a> {
    /// Where the comment starts in the file.
    pub(super) start: u32,
    /// The docblock: the comment's own text, or the one a plain comment
    /// that is a single `@var` tag stands for.
    pub(super) text: Cow<'a, str>,
    /// Where the docblock's text starts for every name in it to sit at its
    /// place in the file.
    pub(super) offset: u32,
}

impl<'a> InlineDocblock<'a> {
    /// Read the comment trivia `trivia` as a docblock: a docblock as
    /// written, or a plain comment that is a single `@var` tag as the
    /// docblock it stands for.  `None` for any other comment.
    pub(super) fn read(trivia: &Trivia<'a>) -> Option<Self> {
        if !matches!(
            trivia.kind,
            TriviaKind::DocBlockComment | TriviaKind::MultiLineComment
        ) {
            return None;
        }
        let text = crate::atom::bytes_to_str(trivia.value);
        let start = trivia.span.start.offset;
        if let Some(comment) = VarComment::read(text)
            && let Some(offset) = comment.docblock_start(start)
        {
            return Some(Self {
                start,
                offset,
                text: Cow::Owned(comment.docblock),
            });
        }
        (trivia.kind == TriviaKind::DocBlockComment).then_some(Self {
            start,
            text: Cow::Borrowed(text),
            offset: start,
        })
    }
}

/// The docblocks stacked directly above `node`, nearest first, read as
/// [`InlineDocblock::read`] reads them.  They are separated only by
/// whitespace and other comments, and any code ends the stack, as it does
/// the stack the forward walker applies the `@var` tags of.
pub(super) fn inline_docblocks_above<'a>(
    trivia: &'a [Trivia<'a>],
    content: &str,
    node: &impl HasSpan,
) -> Vec<InlineDocblock<'a>> {
    let node_start = node.span().start.offset;
    let above = trivia.partition_point(|t| t.span.start.offset < node_start);
    let content_bytes = content.as_bytes();
    let mut covered_from = node_start;
    let mut docblocks = Vec::new();
    for t in trivia[..above].iter().rev() {
        let gap = content_bytes
            .get(t.span.end.offset as usize..covered_from as usize)
            .unwrap_or(&[]);
        if !gap.iter().all(u8::is_ascii_whitespace) {
            break;
        }
        docblocks.extend(InlineDocblock::read(t));
        covered_from = t.span.start.offset;
    }
    docblocks
}

// ─── Docblock tag scanning ──────────────────────────────────────────────────

/// What a docblock declares beyond the [`SymbolSpan`] entries that
/// [`extract_docblock_symbols`] pushes directly.
#[derive(Debug, Default)]
pub(super) struct DocblockSymbols {
    /// `@template` parameter definitions, as
    /// `(name, offset of the name token, bound, variance)`.
    pub templates: Vec<(String, u32, Option<PhpType>, TemplateVariance)>,
    /// Inline `<T of Bound>` template parameters declared on an individual
    /// `@method` or type alias tag.
    ///
    /// Unlike [`Self::templates`], each entry already carries its own scope
    /// (the tag's own span) rather than deferring to the caller: the scope
    /// must be confined to that one tag, since a different tag in the same
    /// docblock may reuse the same template name for something unrelated.
    pub inline_templates: Vec<TemplateParamDef>,
    /// The parameters this docblock names: the variable of a `@param` tag, and
    /// the subject of any conditional type (`$strict` in
    /// `($strict is true ? A : B)`).
    ///
    /// Each entry is `(name_without_dollar, offset_of_the_dollar)`.  Callers
    /// turn them into [`SymbolKind::Variable`] spans and `DocblockParam`
    /// definition sites, so rename and find-references cover parameter names
    /// mentioned in docblocks.
    pub param_vars: Vec<(String, u32)>,
    /// The variables an inline `@var Type $name` declares, in the same shape
    /// as [`Self::param_vars`].
    pub var_vars: Vec<(String, u32)>,
    /// The class named by PHPUnit's `@coversDefaultClass`, if this docblock
    /// carries one.  A test class's default flows down to the docblocks of
    /// its methods, where `@covers ::name` then means "that class's method"
    /// rather than "the global function".
    pub covers_default_class: Option<crate::atom::Atom>,
}

/// Where a docblock walk writes what it finds.
struct DocblockSink<'a> {
    spans: &'a mut Vec<SymbolSpan>,
    found: &'a mut DocblockSymbols,
}

/// Scan a docblock for the symbols the symbol map needs and emit
/// `SymbolSpan` entries with file-level byte offsets.
pub(super) fn extract_docblock_symbols(
    docblock: &str,
    base_offset: u32,
    spans: &mut Vec<SymbolSpan>,
) -> DocblockSymbols {
    extract_docblock_symbols_covering(docblock, base_offset, spans, None)
}

/// [`extract_docblock_symbols`] for a docblock that sits inside a class
/// carrying `@coversDefaultClass`.
///
/// `inherited_default` is that class's default; a `@coversDefaultClass` in
/// this docblock itself takes precedence over it.
pub(super) fn extract_docblock_symbols_covering(
    docblock: &str,
    base_offset: u32,
    spans: &mut Vec<SymbolSpan>,
    inherited_default: Option<crate::atom::Atom>,
) -> DocblockSymbols {
    let mut found = DocblockSymbols {
        // Read up-front rather than when the tag is walked: PHPUnit does not
        // care whether `@coversDefaultClass` precedes or follows the
        // `@covers ::member` tags it gives a subject to.
        covers_default_class: find_covers_default_class(docblock).or(inherited_default),
        ..DocblockSymbols::default()
    };
    let mut sink = DocblockSink {
        spans,
        found: &mut found,
    };

    with_docblock_cst(docblock, docblock_span(docblock, base_offset), |document| {
        for element in document.elements.iter() {
            match element {
                Element::Tag(tag) => emit_tag_symbols(tag, docblock, base_offset, &mut sink),
                // Free text ahead of the first tag, e.g. `Wraps {@see Foo}.`
                Element::Text(text) => {
                    scan_text_for_inline_see(text, docblock, base_offset, sink.spans);
                }
                Element::Code(_) => {}
            }
        }
    });

    found
}

/// The span a docblock occupies in the file, which anchors the PHPDoc parser
/// so that every node it produces reports a file offset.
fn docblock_span(docblock: &str, base_offset: u32) -> Span {
    Span::new(
        FileId::zero(),
        Position::new(base_offset),
        Position::new(base_offset + docblock.len() as u32),
    )
}

/// Emit the symbols one tag declares.
///
/// Tags the grammar could not parse at all yield nothing: their type text is
/// not a type, so guessing at a class name from it would only produce a
/// reference that resolves to nothing.
fn emit_tag_symbols(tag: &Tag<'_>, docblock: &str, base_offset: u32, sink: &mut DocblockSink<'_>) {
    match &tag.value {
        // ── Tags that lead with a type ──────────────────────────────
        TagValue::Param(value) => {
            emit_type_symbols(value.r#type, sink);
            if let Some(parameter) = value.parameter {
                push_variable_reference(&parameter, &mut sink.found.param_vars);
            }
        }
        TagValue::TypelessParam(value) => {
            push_variable_reference(&value.parameter, &mut sink.found.param_vars);
        }
        TagValue::Return(value) | TagValue::RealReturn(value) => {
            emit_type_symbols(value.r#type, sink);
        }
        TagValue::Var(value) => match (value.r#type, value.variable) {
            // `@var $block Template`, the variable first, as PhpStorm reads
            // it: the grammar takes the variable for the type and leaves the
            // type in the description.
            (type_ast::Type::Variable(variable) | type_ast::Type::ThisVariable(variable), None) => {
                if let Some(description) = &value.description {
                    emit_leading_type_symbols(description.span(), docblock, base_offset, sink);
                }
                push_variable_reference(variable, &mut sink.found.var_vars);
            }
            (ty, variable) => {
                emit_type_symbols(ty, sink);
                if let Some(variable) = variable {
                    push_variable_reference(&variable, &mut sink.found.var_vars);
                }
            }
        },
        TagValue::Throws(value) => emit_type_symbols(value.r#type, sink),
        TagValue::Yield(value) => emit_type_symbols(value.r#type, sink),
        TagValue::Mixin(value) => emit_type_symbols(value.r#type, sink),
        TagValue::Extends(value) => emit_type_symbols(value.r#type, sink),
        TagValue::Implements(value) => emit_type_symbols(value.r#type, sink),
        TagValue::Use(value) => emit_type_symbols(value.r#type, sink),
        TagValue::RequireExtends(value) => emit_type_symbols(value.r#type, sink),
        TagValue::RequireImplements(value) => emit_type_symbols(value.r#type, sink),
        TagValue::Sealed(value) => emit_type_symbols(value.r#type, sink),
        TagValue::Assert(value)
        | TagValue::AssertIfTrue(value)
        | TagValue::AssertIfFalse(value) => {
            if let AssertPattern::Type(asserted) = value.pattern {
                emit_type_symbols(asserted, sink);
            }
        }

        // ── Type alias declarations ─────────────────────────────────
        // The alias name itself is not a class and gets no span, but the
        // definition behind it is an ordinary type, and the class an
        // import names is an ordinary reference to it.
        TagValue::TypeAlias(value) => {
            emit_inline_templates(value.templates, value.span(), docblock, base_offset, sink);
            emit_type_symbols(value.r#type, sink);
        }
        TagValue::TypeAliasImport(value) => {
            let span = value.imported_from.span();
            emit_identifier_span(
                crate::atom::bytes_to_str(value.imported_from.value),
                span.start.offset,
                span.end.offset,
                sink.spans,
            );
        }

        // ── Tags that declare a member or a template parameter ──────
        TagValue::Method(value) => emit_method_tag_symbols(value, docblock, base_offset, sink),
        TagValue::Property(value)
        | TagValue::PropertyRead(value)
        | TagValue::PropertyWrite(value) => emit_property_tag_symbols(value, sink),
        TagValue::Template(value) => emit_template_tag_symbols(value, docblock, base_offset, sink),

        // ── Tags the grammar keeps as free text ─────────────────────
        TagValue::Generic(text) => match tag_kind(tag) {
            kind @ (TagKind::See | TagKind::Link) => {
                emit_see_tag_symbol(&text.value, docblock, base_offset, kind, sink.spans);
            }
            // `@coversDefaultClass` only ever names a class, so the plain
            // `@see` shape covers it; the default it establishes was read
            // before the walk started.
            kind @ (TagKind::Covers | TagKind::Uses | TagKind::CoversDefaultClass) => {
                let default_class = sink.found.covers_default_class;
                emit_covers_tag_symbol(
                    &text.value,
                    docblock,
                    base_offset,
                    default_class,
                    kind == TagKind::Uses,
                    sink.spans,
                );
            }
            kind @ (TagKind::DataProvider | TagKind::Depends | TagKind::CodeceptionHook) => {
                let tag = match kind {
                    TagKind::DataProvider => TestMethodTag::DataProvider,
                    TagKind::Depends => TestMethodTag::Depends,
                    _ => TestMethodTag::CodeceptionHook,
                };
                emit_test_method_tag_symbol(&text.value, docblock, base_offset, tag, sink.spans);
            }
            TagKind::MagentoDataFixture => {
                emit_magento_fixture_tag_symbol(&text.value, docblock, base_offset, sink.spans);
            }
            TagKind::Other if tag.vendor.is_none() => {
                emit_annotation_symbols(tag, &text.value, docblock, base_offset, sink.spans);
            }
            _ => {}
        },
        _ => {}
    }

    // A `{@see ...}` or a `{@link ...}` can turn up in the free-text
    // description of any tag shape that has one (`@param Type $x see
    // {@see Foo}`, `@deprecated in favour of {@see Bar}`, ...), not just in
    // a `@see` tag's own value.
    if let Some(description) = tag_description(&tag.value) {
        scan_text_for_inline_see(&description, docblock, base_offset, sink.spans);
    }
}

/// Emit the return type, name and parameter types of a `@method` tag.
fn emit_method_tag_symbols(
    value: &MethodTagValue<'_>,
    docblock: &str,
    base_offset: u32,
    sink: &mut DocblockSink<'_>,
) {
    if let Some(return_type) = value.return_type {
        emit_type_symbols(return_type, sink);
    }

    sink.spans.push(SymbolSpan {
        start: value.name.span.start.offset,
        end: value.name.span.end.offset,
        kind: SymbolKind::MemberDeclaration {
            name: crate::atom::atom_bytes(value.name.value),
            is_static: value.is_static(),
            is_method: true,
        },
    });

    emit_inline_templates(value.templates, value.span(), docblock, base_offset, sink);

    for parameter in value.parameters.entries.iter() {
        if let Some(declared) = parameter.r#type {
            emit_type_symbols(declared, sink);
        }
        if let Some(default) = &parameter.default {
            emit_constant_expression_symbols(default.value, sink.spans);
        }
    }
}

/// Emit the class names a docblock constant expression (a `@method`
/// parameter default such as `Foo::BAR` or `[Foo::A, Foo::B]`) refers to.
fn emit_constant_expression_symbols(expr: &ConstantExpression<'_>, spans: &mut Vec<SymbolSpan>) {
    match expr {
        ConstantExpression::ClassLikeConstantAccess(access) => {
            emit_identifier_span(
                crate::atom::bytes_to_str(access.class.value),
                access.class.span.start.offset,
                access.class.span.end.offset,
                spans,
            );
        }
        ConstantExpression::UnaryPrefix(unary) => {
            emit_constant_expression_symbols(unary.operand, spans);
        }
        ConstantExpression::Array(array) => {
            for item in array.items.iter() {
                if let Some(key) = item.key {
                    emit_constant_expression_symbols(key, spans);
                }
                emit_constant_expression_symbols(item.value, spans);
            }
        }
        _ => {}
    }
}

/// Emit the type and the member name of a `@property` tag (or one of its
/// `-read` / `-write` variants).
fn emit_property_tag_symbols(value: &PropertyTagValue<'_>, sink: &mut DocblockSink<'_>) {
    if let Some(declared) = value.r#type {
        emit_type_symbols(declared, sink);
    }

    let Some((name, dollar_offset)) = variable_name_and_offset(&value.variable) else {
        return;
    };
    sink.spans.push(SymbolSpan {
        start: dollar_offset + 1,
        end: dollar_offset + 1 + name.len() as u32,
        kind: SymbolKind::MemberDeclaration {
            name: crate::atom::atom(name),
            is_static: false,
            is_method: false,
        },
    });
}

/// Record the inline `<T of Bound>` list of a `@method` or type alias tag.
///
/// Scoped to `scope`, the tag's own span, not the whole class docblock: a
/// different tag in the same docblock may declare an unrelated template
/// under the same name.
fn emit_inline_templates(
    templates: Option<&MethodTemplateParameterList<'_>>,
    scope: Span,
    docblock: &str,
    base_offset: u32,
    sink: &mut DocblockSink<'_>,
) {
    let Some(templates) = templates else {
        return;
    };
    for entry in templates.entries.iter() {
        let (name, name_offset, bound, variance) =
            template_tag_value_parts(&entry.template, docblock, base_offset, sink);
        sink.found.inline_templates.push(TemplateParamDef {
            name_offset,
            name,
            bound,
            variance,
            scope_start: scope.start.offset,
            scope_end: scope.end.offset,
        });
    }
}

/// Record a `@template` declaration and emit the spans of its bound.
fn emit_template_tag_symbols(
    value: &CstTemplateTagValue<'_>,
    docblock: &str,
    base_offset: u32,
    sink: &mut DocblockSink<'_>,
) {
    let parts = template_tag_value_parts(value, docblock, base_offset, sink);
    sink.found.templates.push(parts);
}

/// Read a `TemplateTagValue`'s name, bound and variance, emitting spans for
/// the bound's own type references along the way.
///
/// Shared by `@template` tags and the inline `<T of Bound>` list a
/// `@method` tag may carry — both use the same PHPDoc grammar node.
fn template_tag_value_parts(
    value: &CstTemplateTagValue<'_>,
    docblock: &str,
    base_offset: u32,
    sink: &mut DocblockSink<'_>,
) -> (String, u32, Option<PhpType>, TemplateVariance) {
    let bound = value.bound.map(|bound| {
        emit_type_symbols(bound.r#type, sink);
        PhpType::parse(&type_text(docblock, base_offset, bound.r#type.span()))
    });

    let variance = match value.variance {
        TemplateTagValueVariance::Invariant => TemplateVariance::Invariant,
        TemplateTagValueVariance::Covariant => TemplateVariance::Covariant,
        TemplateTagValueVariance::Contravariant => TemplateVariance::Contravariant,
    };

    (
        crate::atom::bytes_to_str(value.name.value).to_owned(),
        value.name.span.start.offset,
        bound,
        variance,
    )
}

/// Emit the symbol an `@see` or `@link` tag references.
///
/// The PHPDoc grammar keeps both as free text, so the reference is the first
/// whitespace-delimited token of it, less the punctuation of the sentence it
/// stands in; the text node supplies the file offset.
/// `@link` is first of all the tag for an address, which may leave its scheme
/// out (`example.com/docs`), so there only a token spelled like PHP counts.
fn emit_see_tag_symbol(
    text: &Text<'_>,
    docblock: &str,
    base_offset: u32,
    tag: TagKind,
    spans: &mut Vec<SymbolSpan>,
) {
    let start = text.span.start.offset.saturating_sub(base_offset) as usize;
    let end = (text.span.end.offset.saturating_sub(base_offset) as usize).min(docblock.len());
    let Some(raw) = docblock.get(start..end) else {
        return;
    };
    emit_see_text_symbol(raw, text.span.start.offset, tag, spans);
}

/// Emit the reference the value `raw` of a `@see` or `@link` tag starts
/// with, `file_offset` being where `raw` starts in the file.
fn emit_see_text_symbol(raw: &str, file_offset: u32, tag: TagKind, spans: &mut Vec<SymbolSpan>) {
    // An inline tag wrapped after its name continues behind the ` * ` of the
    // next line.
    let trimmed = raw.trim_start_matches(|c: char| c.is_whitespace() || c == '*');
    let Some(reference) = trimmed.split_whitespace().next() else {
        return;
    };
    if tag == TagKind::Link && !is_spelled_like_php(reference) {
        return;
    }
    let reference = trim_see_punctuation(reference);

    let offset = file_offset + (raw.len() - trimmed.len()) as u32;
    emit_see_reference(reference, offset, spans);
}

/// Whether `reference` is written as a class, a member or a function is,
/// leaving aside the punctuation of the sentence it stands in.
///
/// Anything with other punctuation is an address, a path or a host with a
/// port, a part that starts with a digit is an issue number (`Issue#12`) or
/// an IPv6 address, and a lowercase word alone is prose or a host.
pub(crate) fn is_spelled_like_php(reference: &str) -> bool {
    let is_identifier = |part: &str| {
        !part.starts_with(|c: char| c.is_ascii_digit())
            && !part.is_empty()
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || !b.is_ascii())
    };

    let reference = trim_see_punctuation(reference);
    let name = reference.strip_suffix("()").unwrap_or(reference);
    let (path, member) = match name.split_once("::").or_else(|| name.split_once('#')) {
        Some((path, member)) => (path, Some(member)),
        None => (name, None),
    };
    path.strip_prefix('\\')
        .unwrap_or(path)
        .split('\\')
        .all(is_identifier)
        && match member {
            Some(member) => is_identifier(member.strip_prefix('$').unwrap_or(member)),
            None => {
                name.len() < reference.len()
                    || path.contains('\\')
                    || path.starts_with(|c: char| c.is_ascii_uppercase())
            }
        }
}

/// Emit the class a Doctrine-style annotation (`@ORM\Entity`,
/// `@Route("/users")`) names, and the classes of the annotations nested in
/// its arguments (`@ORM\Table(indexes={@ORM\Index(…)})`).
///
/// `value` is the tag's argument text, which the PHPDoc grammar keeps as free
/// text because it does not model the tag.
fn emit_annotation_symbols(
    tag: &Tag<'_>,
    value: &Text<'_>,
    docblock: &str,
    base_offset: u32,
    spans: &mut Vec<SymbolSpan>,
) {
    let name = crate::atom::bytes_to_str(tag.name.value);
    if !is_annotation_name(name) {
        return;
    }
    // The identifier's span includes the `@`.
    let end = tag.name.span.end.offset;
    spans.push(class_ref_span_ctx(
        end - name.len() as u32,
        end,
        name,
        ClassRefContext::Annotation,
    ));

    let start = value.span.start.offset.saturating_sub(base_offset) as usize;
    let end = (value.span.end.offset.saturating_sub(base_offset) as usize).min(docblock.len());
    let Some(arguments) = docblock.get(start..end) else {
        return;
    };
    let bytes = arguments.as_bytes();
    // Only an `@` inside the parentheses, outside a string, and where an
    // argument value can begin starts a nested annotation.  Doctrine escapes
    // a quote inside a string by doubling it, which toggling handles.
    let mut depth = 0u32;
    let mut in_string = false;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => in_string = !in_string,
            _ if in_string => {}
            b'(' => depth += 1,
            b')' => depth = depth.saturating_sub(1),
            b'@' if depth > 0
                && i.checked_sub(1).is_none_or(|p| {
                    matches!(bytes[p], b'(' | b'{' | b'[' | b',' | b'=' | b':')
                        || bytes[p].is_ascii_whitespace()
                }) =>
            {
                let name_start = i + 1;
                let name_end = bytes[name_start..]
                    .iter()
                    .position(|&b| !(b.is_ascii_alphanumeric() || b == b'_' || b == b'\\'))
                    .map_or(bytes.len(), |n| name_start + n);
                let name = arguments[name_start..name_end].trim_end_matches('\\');
                if is_annotation_name(name) {
                    let file_start = value.span.start.offset + name_start as u32;
                    spans.push(class_ref_span_ctx(
                        file_start,
                        file_start + name.len() as u32,
                        name,
                        ClassRefContext::Annotation,
                    ));
                }
                i = name_end;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
}

/// Whether a docblock tag name can be a Doctrine-style annotation class: a
/// class name that is qualified or starts with a capital.  The lowercase
/// tags PHPDoc, PHPUnit and the rest define (`@group`, `@todo`, `@api`) are
/// not.
fn is_annotation_name(name: &str) -> bool {
    let bare = name.strip_prefix('\\').unwrap_or(name);
    let well_formed = bare.split('\\').all(|segment| {
        segment
            .as_bytes()
            .first()
            .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
            && segment
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    });
    well_formed && (bare.contains('\\') || bare.as_bytes()[0].is_ascii_uppercase())
}

// ─── PHPUnit coverage metadata ──────────────────────────────────────────────

const COVERS_DEFAULT_CLASS_TAG: &str = "@coversDefaultClass";

/// The class named by a `@coversDefaultClass` tag in `docblock`.
///
/// Read straight off the raw text rather than the PHPDoc CST so that the
/// answer is available before the tag walk begins, whichever order the tags
/// were written in.  The `contains` check keeps docblocks without the tag —
/// which is nearly all of them — to a single substring search.
fn find_covers_default_class(docblock: &str) -> Option<crate::atom::Atom> {
    let index = docblock.find(COVERS_DEFAULT_CLASS_TAG)?;
    let after_tag = &docblock[index + COVERS_DEFAULT_CLASS_TAG.len()..];
    // A tag's value ends at the newline; without this a bare
    // `@coversDefaultClass` would adopt the next line's `*` or tag name.
    let line = after_tag.split(['\n', '\r']).next()?;
    let name = line.split_whitespace().next()?;
    if name.is_empty() || name == "*" {
        return None;
    }
    Some(crate::atom::atom(name))
}

/// Emit the symbol a PHPUnit `@covers` / `@uses` / `@coversDefaultClass` tag
/// references.
///
/// Like `@see`, these tags reach us as free text, so the reference is the
/// first whitespace-delimited token.
///
/// `@uses` is also phpDocumentor's tag, and WordPress writes a global or a
/// variable there (`@uses global $wp_meta_boxes`).  So under `@uses` only a
/// target shaped like a code unit (a class, `Class::member`, `::name` or
/// `name()`) is held to PHPUnit's standard; a bare lowercase word keeps the
/// `@see` tolerance for a target that resolves to nothing.
fn emit_covers_tag_symbol(
    text: &Text<'_>,
    docblock: &str,
    base_offset: u32,
    default_class: Option<crate::atom::Atom>,
    is_uses: bool,
    spans: &mut Vec<SymbolSpan>,
) {
    let start = text.span.start.offset.saturating_sub(base_offset) as usize;
    let end = (text.span.end.offset.saturating_sub(base_offset) as usize).min(docblock.len());
    let Some(raw) = docblock.get(start..end) else {
        return;
    };
    let trimmed = raw.trim_start();
    let Some(reference) = trimmed.split_whitespace().next() else {
        return;
    };

    let offset = text.span.start.offset + (raw.len() - trimmed.len()) as u32;
    if is_uses && !is_code_unit_shaped(reference) {
        emit_see_reference(reference, offset, spans);
        return;
    }
    // `@covers Foo` and `@covers Foo::bar()` share their emitter with `@see`,
    // so the class reference comes back tagged as an ordinary one.  Retagging
    // whatever this tag just emitted keeps the coverage-specific knowledge in
    // one place instead of threading a context through the `@see` path.
    let first_new = spans.len();
    emit_covers_reference(reference, offset, default_class, spans);
    retag_as_covers_target(&mut spans[first_new..], is_uses);
}

/// Whether a `@uses` target is spelled like a code unit rather than a word of
/// prose: it names a member, calls itself a function with `()`, or starts
/// with an uppercase letter the way a class name does.
fn is_code_unit_shaped(reference: &str) -> bool {
    reference.contains("::")
        || reference.ends_with("()")
        || reference
            .trim_start_matches('\\')
            .starts_with(|c: char| c.is_ascii_uppercase())
}

/// Mark every reference among `spans` as PHPUnit coverage metadata.
///
/// Besides tagging the class references, this undoes two of the `@see`
/// emitter's assumptions.  A bare lowercase name may be a member of the
/// enclosing class under `@see`, but a coverage target that names no class is
/// a *global* function and PHPUnit spells the test class's own members
/// `::name` instead.  And where `@see` tolerates a target that resolves to
/// nothing, because the tag legally carries prose, coverage metadata names a
/// code unit PHPUnit insists exists.
///
/// `@covers Foo::bar` is PHPUnit's spelling of a method.  `@uses` is
/// phpDocumentor's tag as well, where the same text may be a constant or a
/// property, so there the name is left to say no kind.
fn retag_as_covers_target(spans: &mut [SymbolSpan], is_uses: bool) {
    for span in spans {
        let width = (span.end - span.start) as usize;
        match &mut span.kind {
            SymbolKind::ClassReference { context, .. } => {
                *context = ClassRefContext::CoversTarget;
            }
            SymbolKind::FunctionCall {
                is_docblock_reference,
                ..
            } => *is_docblock_reference = false,
            SymbolKind::MemberAccess {
                member_name,
                is_method_call,
                docblock_ref,
                ..
            } => {
                *docblock_ref = DocblockMemberRef::PhpUnit;
                // The span of a `$name` is wider than the name.
                *is_method_call |= !is_uses && width == member_name.len();
            }
            _ => {}
        }
    }
}

/// Emit the spans for one PHPUnit coverage target.
///
/// Everything that names a class (`Foo`, `\App\Foo`, `Foo::bar`) has the same
/// shape as an `@see` reference and is handed to that emitter.  What is unique
/// to `@covers` is the leading-`::` form: `@covers ::name` is a *global
/// function*, unless a `@coversDefaultClass` is in scope, in which case it is
/// that class's method.
fn emit_covers_reference(
    reference: &str,
    file_offset: u32,
    default_class: Option<crate::atom::Atom>,
    spans: &mut Vec<SymbolSpan>,
) {
    let Some(member) = reference.strip_prefix("::") else {
        // `Foo::<public>` and friends are PHPUnit 4's member-visibility
        // selectors, not member names.  Keep the class navigable and drop
        // the selector.
        if let Some((class_part, member_part)) = reference.split_once("::")
            && member_part.starts_with('<')
        {
            emit_see_reference(class_part, file_offset, spans);
            return;
        }
        emit_see_reference(reference, file_offset, spans);
        return;
    };

    // PHPUnit accepts the target with or without a trailing `()`.
    let (member, is_method_call) = match member.strip_suffix("()") {
        Some(member) => (member, true),
        None => (member, false),
    };
    if member.is_empty() || member.starts_with('<') {
        return;
    }

    let member_start = file_offset + 2;
    let member_end = member_start + member.len() as u32;
    let kind = match default_class {
        // A qualified default class is taken as fully qualified, the way
        // `emit_see_reference` reads the tag's own class reference.
        Some(class) => SymbolKind::MemberAccess {
            subject_text: SubjectText::owned(if class.contains('\\') && !class.starts_with('\\') {
                format!("\\{class}")
            } else {
                class.to_string()
            }),
            member_name: crate::atom::atom(member),
            is_static: true,
            is_method_call,
            docblock_ref: DocblockMemberRef::PhpUnit,
            is_array_callable: false,
            is_nullsafe: false,
            usage: PropertyUse::Read,
        },
        None => SymbolKind::FunctionCall {
            name: crate::atom::atom(member.trim_start_matches('\\')),
            is_definition: false,
            // Without a `@coversDefaultClass` this shape is PHPUnit's spelling
            // for a *global* function, not shorthand for a member of the test
            // class, so the enclosing class must not be consulted for it.
            is_docblock_reference: false,
            callback: None,
        },
    };

    spans.push(SymbolSpan {
        start: member_start,
        end: member_end,
        kind,
    });
}

/// Modifiers a `@depends` tag may put ahead of the test it names.
const DEPENDS_MODIFIERS: [&str; 4] = ["clone", "shallowClone", "!clone", "!shallowClone"];

/// A docblock tag that names a test method by string.
#[derive(Clone, Copy, PartialEq, Eq)]
enum TestMethodTag {
    /// `@dataProvider`.
    DataProvider,
    /// `@depends`.
    Depends,
    /// Codeception's `@before`, `@after` and `@prepare`.
    CodeceptionHook,
    /// Magento's fixture tags, when they name a method rather than a file.
    MagentoDataFixture,
}

/// Emit the method a test-metadata tag names.
///
/// A bare name is a method of the test class itself, and in a
/// `@dataProvider` or a `@depends`, `Foo::name` is one of `Foo`.  `@depends`
/// may lead with a cloning modifier, may name a whole test class as
/// `Foo::class`, and in Codeception names another class's test by its
/// signature, `Foo:name`.  Codeception's `@before`, `@after` and `@prepare`
/// only take a method of the test class.
fn emit_test_method_tag_symbol(
    text: &Text<'_>,
    docblock: &str,
    base_offset: u32,
    tag: TestMethodTag,
    spans: &mut Vec<SymbolSpan>,
) {
    let start = text.span.start.offset.saturating_sub(base_offset) as usize;
    let end = (text.span.end.offset.saturating_sub(base_offset) as usize).min(docblock.len());
    let Some(raw) = docblock.get(start..end) else {
        return;
    };
    // A tag with nothing after it on its line (PHPUnit's `@before`, which
    // marks the hook it is written on) gets the description below it as
    // its text, and that names no method.
    let tag_line = docblock[..start]
        .rfind('@')
        .map_or("", |at| &docblock[at..start]);
    if tag_line.contains(['\n', '\r']) {
        return;
    }
    // A modifier alone on its line must not adopt the next line's `*`.
    let line = raw.split(['\n', '\r']).next().unwrap_or_default();

    let mut tokens = line.split_whitespace();
    let Some(mut reference) = tokens.next() else {
        return;
    };
    if tag == TestMethodTag::Depends && DEPENDS_MODIFIERS.contains(&reference) {
        let Some(next) = tokens.next() else {
            return;
        };
        reference = next;
    }
    // `split_whitespace` yields subslices of `line`, so the token's position
    // in it is a pointer difference.
    let offset =
        text.span.start.offset + (reference.as_ptr() as usize - line.as_ptr() as usize) as u32;
    let reference = reference.strip_suffix("()").unwrap_or(reference);
    let member_ref = match tag {
        TestMethodTag::DataProvider => DocblockMemberRef::PhpUnitDataProvider { attribute: false },
        TestMethodTag::Depends | TestMethodTag::MagentoDataFixture => DocblockMemberRef::PhpUnit,
        TestMethodTag::CodeceptionHook => DocblockMemberRef::Codeception,
    };

    if let Some((class_part, member)) = reference.split_once("::") {
        if tag == TestMethodTag::CodeceptionHook {
            return;
        }
        if member.eq_ignore_ascii_case("class") {
            emit_see_reference(class_part, offset, spans);
            return;
        }
        let first_new = spans.len();
        emit_see_reference(reference, offset, spans);
        for span in &mut spans[first_new..] {
            if let SymbolKind::MemberAccess {
                is_method_call,
                docblock_ref,
                ..
            } = &mut span.kind
            {
                *is_method_call = true;
                *docblock_ref = member_ref;
            }
        }
        return;
    }

    if tag == TestMethodTag::Depends
        && let Some((class_part, member)) = reference.split_once(':')
    {
        emit_codeception_signature(class_part, member, offset, spans);
        return;
    }
    if !is_bare_identifier(reference) {
        return;
    }
    // A bare name that is no method of a Cest is a test signature, and a
    // Cept's is its file name (`@depends LoginCept`), not a method.
    if tag == TestMethodTag::Depends && reference.ends_with("Cept") {
        return;
    }
    // A bare name is looked up on the test class, which is what `static`
    // names at the docblock's position.
    spans.push(SymbolSpan {
        start: offset,
        end: offset + reference.len() as u32,
        kind: SymbolKind::MemberAccess {
            subject_text: SubjectText::owned("static".to_owned()),
            member_name: crate::atom::atom(reference),
            is_static: true,
            is_method_call: true,
            docblock_ref: member_ref,
            is_array_callable: false,
            is_nullsafe: false,
            usage: PropertyUse::Read,
        },
    });
}

/// Emit the class and the test a Codeception test signature,
/// `Tests\OtherCest:testCreate`, names.  The class is fully qualified,
/// as the class name in a signature always is.
fn emit_codeception_signature(
    class_part: &str,
    member: &str,
    offset: u32,
    spans: &mut Vec<SymbolSpan>,
) {
    let class = class_part.trim_start_matches('\\');
    if class.is_empty() || !class.split('\\').all(is_bare_identifier) || !is_bare_identifier(member)
    {
        return;
    }
    let fqn = format!("\\{class}");
    spans.push(class_ref_span(
        offset,
        offset + class_part.len() as u32,
        &fqn,
    ));
    let member_start = offset + class_part.len() as u32 + 1;
    spans.push(SymbolSpan {
        start: member_start,
        end: member_start + member.len() as u32,
        kind: SymbolKind::MemberAccess {
            subject_text: SubjectText::owned(fqn),
            member_name: crate::atom::atom(member),
            is_static: true,
            is_method_call: true,
            docblock_ref: DocblockMemberRef::Codeception,
            is_array_callable: false,
            is_nullsafe: false,
            usage: PropertyUse::Read,
        },
    });
}

/// Whether `name` is a PHP identifier.
fn is_bare_identifier(name: &str) -> bool {
    name.chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Emit the fixture a Magento `@magentoDataFixture` tag names: a method
/// the way a `@depends` tag names one, or else a file (see
/// [`crate::magento::data_fixtures`]).
fn emit_magento_fixture_tag_symbol(
    text: &Text<'_>,
    docblock: &str,
    base_offset: u32,
    spans: &mut Vec<SymbolSpan>,
) {
    let start = text.span.start.offset.saturating_sub(base_offset) as usize;
    let end = (text.span.end.offset.saturating_sub(base_offset) as usize).min(docblock.len());
    let Some(raw) = docblock.get(start..end) else {
        return;
    };
    let line = raw.split(['\n', '\r']).next().unwrap_or_default();
    let Some(reference) = line.split_whitespace().next() else {
        return;
    };
    if crate::magento::data_fixtures::names_method(reference) {
        emit_test_method_tag_symbol(
            text,
            docblock,
            base_offset,
            TestMethodTag::MagentoDataFixture,
            spans,
        );
        return;
    }
    let offset =
        text.span.start.offset + (reference.as_ptr() as usize - line.as_ptr() as usize) as u32;
    crate::magento::data_fixtures::push_fixture_spans(reference, offset, spans);
}

/// The name and `$` offset of a variable token, with the `$` stripped from the
/// name.
fn variable_name_and_offset<'a>(variable: &Variable<'a>) -> Option<(&'a str, u32)> {
    let name = crate::atom::bytes_to_str(variable.value).strip_prefix('$')?;

    (!name.is_empty()).then_some((name, variable.span.start.offset))
}

/// Record a reference to a `$variable` named in a docblock.
fn push_variable_reference(variable: &Variable<'_>, into: &mut Vec<(String, u32)>) {
    if let Some((name, dollar_offset)) = variable_name_and_offset(variable) {
        into.push((name.to_owned(), dollar_offset));
    }
}

// ─── Type span emission ─────────────────────────────────────────────────────

/// Emit the symbols of the type a tag's description leads with: the type
/// of a `@var $block Template` tag, which the grammar leaves in the
/// description.  A type written across lines is passed over, since the
/// continuation prefixes between its parts are not part of it.
fn emit_leading_type_symbols(
    description: Span,
    docblock: &str,
    base_offset: u32,
    sink: &mut DocblockSink<'_>,
) {
    let start = description.start.offset.saturating_sub(base_offset) as usize;
    let end = description.end.offset.saturating_sub(base_offset) as usize;
    let Some(text) = docblock.get(start..end) else {
        return;
    };
    let trimmed = text.trim_start();
    let (token, _) = crate::docblock::type_strings::split_type_token(trimmed);
    let token = token.trim_end_matches(['.', ',']);
    if token.is_empty() || token.starts_with('$') || token.contains('\n') {
        return;
    }
    let token_start = description.start.offset + (text.len() - trimmed.len()) as u32;
    let span = Span::new(
        FileId::zero(),
        Position::new(token_start),
        Position::new(token_start + token.len() as u32),
    );
    let arena = mago_allocator::LocalArena::new();
    if let Ok(ty) = mago_phpdoc_syntax::parse_type(&arena, token.as_bytes(), span) {
        emit_type_symbols(&ty, sink);
    }
}

/// Walk a PHPDoc type node and emit [`SymbolSpan`] entries for every navigable
/// type reference (class names, `self`, `static`, `parent`, `$this`), plus a
/// reference for the `$parameter` a conditional type is keyed on.
///
/// Node spans are already file offsets, so nothing has to be adjusted here.
fn emit_type_symbols(ty: &type_ast::Type<'_>, sink: &mut DocblockSink<'_>) {
    use crate::atom::bytes_to_str;
    match ty {
        // ── Composite types ─────────────────────────────────────────
        type_ast::Type::Union(u) => {
            emit_type_symbols(u.left, sink);
            emit_type_symbols(u.right, sink);
        }
        type_ast::Type::Intersection(i) => {
            emit_type_symbols(i.left, sink);
            emit_type_symbols(i.right, sink);
        }
        type_ast::Type::Nullable(n) => {
            emit_type_symbols(n.inner, sink);
        }
        type_ast::Type::Parenthesized(p) => {
            emit_type_symbols(p.inner, sink);
        }

        // ── Named / Reference types ─────────────────────────────────
        type_ast::Type::Reference(r) => {
            let name = crate::php_type::reference_kind_name(&r.kind);
            let id_span = r.kind.span();
            let id_start = id_span.start.offset;
            let id_end = id_span.end.offset;

            // A constant takes no type arguments, so `Foo<Bar>` can only
            // name a class.
            let context = match r.parameters {
                Some(_) => ClassRefContext::Other,
                None => ClassRefContext::DocblockType,
            };
            emit_identifier_span_in(name, id_start, id_end, context, sink.spans);

            if let Some(params) = &r.parameters {
                emit_generic_params(params, sink);
            }
        }

        // ── Array-like types with optional generic parameters ───────
        type_ast::Type::Array(a) => {
            if let Some(params) = &a.parameters {
                emit_generic_params(params, sink);
            }
        }
        type_ast::Type::NonEmptyArray(a) => {
            if let Some(params) = &a.parameters {
                emit_generic_params(params, sink);
            }
        }
        type_ast::Type::AssociativeArray(a) => {
            if let Some(params) = &a.parameters {
                emit_generic_params(params, sink);
            }
        }
        type_ast::Type::ClassStringMap(m) => {
            if let Some(params) = &m.parameters {
                emit_generic_params(params, sink);
            }
        }
        type_ast::Type::List(l) => {
            if let Some(params) = &l.parameters {
                emit_generic_params(params, sink);
            }
        }
        type_ast::Type::NonEmptyList(l) => {
            if let Some(params) = &l.parameters {
                emit_generic_params(params, sink);
            }
        }
        type_ast::Type::Iterable(i) => {
            if let Some(params) = &i.parameters {
                emit_generic_params(params, sink);
            }
        }

        // ── Slice: T[] ──────────────────────────────────────────────
        type_ast::Type::Slice(s) => {
            emit_type_symbols(s.inner, sink);
        }

        // ── Shape types ─────────────────────────────────────────────
        type_ast::Type::Shape(s) => {
            for field in &s.fields {
                emit_type_symbols(field.value, sink);
            }
        }

        // ── Object type (with optional shape) ───────────────────────
        type_ast::Type::Object(o) => {
            if let Some(props) = &o.properties {
                for field in &props.fields {
                    emit_type_symbols(field.value, sink);
                }
            }
        }

        // ── Callable types ──────────────────────────────────────────
        type_ast::Type::Callable(c) => {
            // Emit span for the callable keyword if it's navigable
            // (e.g. `Closure` is a class, `callable` is not).
            let kw_name = bytes_to_str(c.keyword.value);
            let kw_start = c.keyword.span.start.offset;
            let kw_end = c.keyword.span.end.offset;
            emit_identifier_span(kw_name, kw_start, kw_end, sink.spans);

            if let Some(spec) = &c.specification {
                for param in &spec.parameters.entries {
                    if let Some(param_type) = &param.parameter_type {
                        emit_type_symbols(param_type, sink);
                    }
                }
                if let Some(ret) = &spec.return_type {
                    emit_type_symbols(ret.return_type, sink);
                }
            }
        }

        // ── Conditional types ───────────────────────────────────────
        type_ast::Type::Conditional(c) => {
            // `($strict is true ? A : B)` keys the type on a parameter, so the
            // subject is a reference that has to be renamed with it.
            if let type_ast::Type::Variable(subject) = c.subject {
                push_variable_reference(subject, &mut sink.found.param_vars);
            }
            emit_type_symbols(c.target, sink);
            emit_type_symbols(c.then, sink);
            emit_type_symbols(c.r#else, sink);
        }

        // ── class-string / interface-string / enum-string / trait-string ─
        type_ast::Type::ClassString(c) => {
            if let Some(param) = &c.parameter {
                emit_type_symbols(&param.entry.inner, sink);
            }
        }
        type_ast::Type::InterfaceString(i) => {
            if let Some(param) = &i.parameter {
                emit_type_symbols(&param.entry.inner, sink);
            }
        }
        type_ast::Type::EnumString(e) => {
            if let Some(param) = &e.parameter {
                emit_type_symbols(&param.entry.inner, sink);
            }
        }
        type_ast::Type::TraitString(t) => {
            if let Some(param) = &t.parameter {
                emit_type_symbols(&param.entry.inner, sink);
            }
        }

        // ── key-of / value-of ───────────────────────────────────────
        type_ast::Type::KeyOf(k) => {
            emit_type_operand_symbols(&k.parameter.entry.inner, sink);
        }
        type_ast::Type::ValueOf(v) => {
            emit_type_operand_symbols(&v.parameter.entry.inner, sink);
        }

        // ── Index access: T[K] ─────────────────────────────────────
        type_ast::Type::IndexAccess(i) => {
            emit_type_operand_symbols(i.target, sink);
            emit_type_symbols(i.index, sink);
        }

        // ── int-mask / int-mask-of ──────────────────────────────────
        type_ast::Type::IntMask(m) => {
            for entry in &m.parameters.entries {
                emit_int_mask_member_symbols(&entry.inner, sink);
            }
        }
        type_ast::Type::IntMaskOf(m) => {
            emit_int_mask_member_symbols(&m.parameter.entry.inner, sink);
        }

        // ── properties-of ───────────────────────────────────────────
        type_ast::Type::PropertiesOf(p) => {
            emit_type_symbols(&p.parameter.entry.inner, sink);
        }

        // ── Negated / Posited literals ──────────────────────────────
        type_ast::Type::Negated(_) | type_ast::Type::Posited(_) => {
            // Numeric literals — not navigable.
        }

        // ── Variable ($this) ────────────────────────────────────────
        type_ast::Type::ThisVariable(v) => {
            let start = v.span.start.offset;
            let end = v.span.end.offset;
            sink.spans.push(SymbolSpan {
                start,
                end,
                kind: SymbolKind::SelfStaticParent(SelfStaticParentKind::This),
            });
        }
        type_ast::Type::Variable(v) if v.value == b"$this" => {
            let start = v.span.start.offset;
            let end = v.span.end.offset;
            sink.spans.push(SymbolSpan {
                start,
                end,
                kind: SymbolKind::SelfStaticParent(SelfStaticParentKind::This),
            });
        }
        // Other variables (parameter names leaked from @param) are skipped.
        type_ast::Type::Variable(_) => {}

        // ── Member / Alias references ───────────────────────────────
        // ── Member references (`Foo::class`, `Foo::BAR`, `Foo::*`) ──
        type_ast::Type::MemberReference(m) => {
            let id_span = m.kind.span();
            emit_identifier_span(
                crate::php_type::reference_kind_name(&m.kind),
                id_span.start.offset,
                id_span.end.offset,
                sink.spans,
            );
        }
        type_ast::Type::AliasReference(_) => {}

        // ── Keyword types (int, string, bool, void, etc.) ───────────
        // All keyword types are non-navigable *except* `static`, `self`,
        // and `parent` which should produce SelfStaticParent spans.
        type_ast::Type::Mixed(k)
        | type_ast::Type::NonEmptyMixed(k)
        | type_ast::Type::Null(k)
        | type_ast::Type::Void(k)
        | type_ast::Type::Never(k)
        | type_ast::Type::Resource(k)
        | type_ast::Type::ClosedResource(k)
        | type_ast::Type::OpenResource(k)
        | type_ast::Type::True(k)
        | type_ast::Type::False(k)
        | type_ast::Type::Bool(k)
        | type_ast::Type::Float(k)
        | type_ast::Type::Int(k)
        | type_ast::Type::PositiveInt(k)
        | type_ast::Type::NegativeInt(k)
        | type_ast::Type::NonPositiveInt(k)
        | type_ast::Type::NonNegativeInt(k)
        | type_ast::Type::String(k)
        | type_ast::Type::StringableObject(k)
        | type_ast::Type::ArrayKey(k)
        | type_ast::Type::Numeric(k)
        | type_ast::Type::Scalar(k)
        | type_ast::Type::NumericString(k)
        | type_ast::Type::DecimalIntString(k)
        | type_ast::Type::NonDecimalIntString(k)
        | type_ast::Type::NonEmptyString(k)
        | type_ast::Type::NonEmptyLowercaseString(k)
        | type_ast::Type::LowercaseString(k)
        | type_ast::Type::NonEmptyUppercaseString(k)
        | type_ast::Type::UppercaseString(k)
        | type_ast::Type::TruthyString(k)
        | type_ast::Type::NonFalsyString(k)
        | type_ast::Type::UnspecifiedLiteralInt(k)
        | type_ast::Type::UnspecifiedLiteralString(k)
        | type_ast::Type::UnspecifiedLiteralFloat(k)
        | type_ast::Type::NonEmptyUnspecifiedLiteralString(k) => {
            let name = bytes_to_str(k.value);
            if let Some(ssp_kind) = self_static_parent_kind(name) {
                let start = k.span.start.offset;
                let end = k.span.end.offset;
                sink.spans.push(SymbolSpan {
                    start,
                    end,
                    kind: SymbolKind::SelfStaticParent(ssp_kind),
                });
            }
        }

        // ── Literal types ───────────────────────────────────────────
        type_ast::Type::LiteralInt(_)
        | type_ast::Type::LiteralFloat(_)
        | type_ast::Type::LiteralString(_) => {
            // Literals are not navigable.
        }

        // ── int range ───────────────────────────────────────────────
        type_ast::Type::IntRange(_) => {
            // int<min, max> — not navigable.
        }

        // ── Catch-all (non_exhaustive) ──────────────────────────────
        _ => {}
    }
}

/// Emit the operand of a type operator (`key-of<X>`, `value-of<X>`, `X[K]`).
///
/// A bare name in that position is usually array-typed rather than a class:
/// a constant holding an array literal, a `@template` parameter, or a type
/// alias. It is tagged [`ClassRefContext::TypeOperatorOperand`] so the
/// unknown-class diagnostic reads it that way. A structural operand
/// (`key-of<array<string, Foo>>`) is an ordinary type and its own references
/// are emitted as usual.
fn emit_type_operand_symbols(ty: &type_ast::Type<'_>, sink: &mut DocblockSink<'_>) {
    match ty {
        type_ast::Type::Reference(r) if r.parameters.is_none() => {
            let name = crate::php_type::reference_kind_name(&r.kind);
            let span = r.kind.span();
            emit_identifier_span_in(
                name,
                span.start.offset,
                span.end.offset,
                ClassRefContext::TypeOperatorOperand,
                sink.spans,
            );
        }
        _ => emit_type_symbols(ty, sink),
    }
}

/// Emit the members of an `int-mask<A, B>` / `int-mask-of<A|B>` bitmask.
///
/// The parameters name the int constants that make up the mask, so a bare
/// identifier there is a global constant (`PREG_OFFSET_CAPTURE`), never a
/// class. Like the `self::FOO` spelling of the same thing, it is not
/// navigable, so no span is emitted for it. Anything else (a literal, a
/// nested type) is emitted as usual.
fn emit_int_mask_member_symbols(ty: &type_ast::Type<'_>, sink: &mut DocblockSink<'_>) {
    match ty {
        type_ast::Type::Union(u) => {
            emit_int_mask_member_symbols(u.left, sink);
            emit_int_mask_member_symbols(u.right, sink);
        }
        type_ast::Type::Parenthesized(p) => emit_int_mask_member_symbols(p.inner, sink),
        type_ast::Type::Reference(r) if r.parameters.is_none() => {}
        _ => emit_type_symbols(ty, sink),
    }
}

/// Emit a span for a type identifier (class name, or self/static/parent).
///
/// Checks [`is_navigable_type`] and emits either a `ClassReference` or
/// `SelfStaticParent` span as appropriate.
fn emit_identifier_span(name: &str, start: u32, end: u32, spans: &mut Vec<SymbolSpan>) {
    emit_identifier_span_in(name, start, end, ClassRefContext::Other, spans);
}

fn emit_identifier_span_in(
    name: &str,
    start: u32,
    end: u32,
    context: ClassRefContext,
    spans: &mut Vec<SymbolSpan>,
) {
    // Handle `self`, `static`, `parent` — they're class-like but get
    // a special span kind.
    if let Some(ssp_kind) = self_static_parent_kind(name) {
        spans.push(SymbolSpan {
            start,
            end,
            kind: SymbolKind::SelfStaticParent(ssp_kind),
        });
        return;
    }

    // Check navigability (strips leading `\` for the check).
    let check_name = strip_fqn_prefix(name).trim();
    if is_navigable_type(check_name) {
        let is_fqn = name.starts_with('\\');
        let display_name = crate::atom::atom(strip_fqn_prefix(name).trim());
        spans.push(SymbolSpan {
            start,
            end,
            kind: SymbolKind::ClassReference {
                name: display_name,
                is_fqn,
                context,
            },
        });
    }
}

/// Recurse into generic type parameters (`<T, U, V>`).
fn emit_generic_params(params: &type_ast::GenericParameters<'_>, sink: &mut DocblockSink<'_>) {
    let first_span = sink.spans.len();
    for entry in &params.entries {
        emit_type_symbols(&entry.inner, sink);
    }

    // `array<K of Foo, K>` declares `K` for the list alone, so the arguments
    // that name it do not name a class.
    if let Some(template) = params.entries.first().and_then(|e| e.template.as_ref()) {
        let name = crate::atom::bytes_to_str(template.name.value);
        let mut index = first_span;
        while let Some(span) = sink.spans.get(index) {
            if matches!(&span.kind, SymbolKind::ClassReference { name: written, .. } if written.as_str() == name)
            {
                sink.spans.remove(index);
            } else {
                index += 1;
            }
        }
    }
}

// ─── @see tag symbol extraction ─────────────────────────────────────────────

/// Walk a `Text` node's segments for inline `{@see ...}` and `{@link ...}`
/// references.
///
/// Inline tags can turn up in any prose: the free text before the first tag,
/// and the description of every tag shape that has one.  Every one of those
/// is a [`Text`] node, so a single recursive walk over its segments reaches
/// all of them without re-deriving tag structure from raw bytes; a nested
/// `{@see}` (e.g. inside a `{@deprecated ...}` aside) is found by recursing
/// into the inline tag's own description in turn.
fn scan_text_for_inline_see(
    text: &Text<'_>,
    docblock: &str,
    base_offset: u32,
    spans: &mut Vec<SymbolSpan>,
) {
    for segment in text.segments {
        let inline = match segment {
            TextSegment::InlineTag(inline) => inline,
            TextSegment::PlainText(plain) => {
                scan_quoted_prose_for_inline_see(
                    crate::atom::bytes_to_str(plain.value),
                    plain.span.start.offset,
                    spans,
                );
                continue;
            }
            TextSegment::InlineCode(_) => continue,
        };

        if let kind @ (TagKind::See | TagKind::Link) = tag_kind(inline.tag)
            && let TagValue::Generic(value) = &inline.tag.value
        {
            emit_see_tag_symbol(&value.value, docblock, base_offset, kind, spans);
        }

        if let Some(nested) = tag_description(&inline.tag.value) {
            scan_text_for_inline_see(&nested, docblock, base_offset, spans);
        }
    }
}

/// Emit the inline `{@see ...}` and `{@link ...}` references that `prose`,
/// starting at `file_offset`, still spells out as plain text.
///
/// The grammar reads an apostrophe as the start of a quoted string, which
/// swallows the line up to the next one: the tag in `It's a {@see Foo}` is
/// not split off into a segment of its own.
fn scan_quoted_prose_for_inline_see(prose: &str, file_offset: u32, spans: &mut Vec<SymbolSpan>) {
    for (start, opener) in prose.match_indices("{@") {
        let tag_text = &prose[start + opener.len()..];
        let Some((kind, value)) = [(TagKind::See, "see"), (TagKind::Link, "link")]
            .into_iter()
            .find_map(|(kind, name)| Some((kind, tag_text.strip_prefix(name)?)))
        else {
            continue;
        };
        // `{@seealso Foo}` is another tag.
        if !value.starts_with(char::is_whitespace) {
            continue;
        }
        let value_offset = file_offset + (prose.len() - value.len()) as u32;
        let value = value.split_once('}').map_or(value, |(value, _)| value);
        emit_see_text_symbol(value, value_offset, kind, spans);
    }
}

/// The free-text `description` a tag carries, if any; for `@see`/`@link`/and
/// other tags the grammar keeps as raw prose (`TagValue::Generic`/`Invalid`),
/// their whole value stands in for a description.
///
/// Every tag shape that has one keeps it as a `Text` (directly, or behind an
/// `Option` for tags where a description is optional); this is the shared
/// accessor [`scan_text_for_inline_see`] walks to find a `{@see ...}` nested
/// in another tag's prose.
fn tag_description<'a>(value: &TagValue<'a>) -> Option<Text<'a>> {
    match value {
        TagValue::Param(v) => v.description,
        TagValue::TypelessParam(v) => v.description,
        TagValue::ParamOut(v) => v.description,
        TagValue::ParamClosureThis(v) => v.description,
        TagValue::ParamImmediatelyInvokedCallable(v) => v.description,
        TagValue::ParamLaterInvokedCallable(v) => v.description,
        TagValue::Return(v) | TagValue::RealReturn(v) => v.description,
        TagValue::Var(v) => v.description,
        TagValue::Throws(v) => v.description,
        TagValue::Yield(v) => v.description,
        TagValue::Mixin(v) => v.description,
        TagValue::SelfOut(v) => v.description,
        TagValue::Template(v) => v.description,
        TagValue::Extends(v) => v.description,
        TagValue::Implements(v) => v.description,
        TagValue::Use(v) => v.description,
        TagValue::RequireExtends(v) => v.description,
        TagValue::RequireImplements(v) => v.description,
        TagValue::Sealed(v) => v.description,
        TagValue::Inheritors(v) => v.description,
        TagValue::Method(v) => v.description,
        TagValue::Property(v) | TagValue::PropertyRead(v) | TagValue::PropertyWrite(v) => {
            v.description
        }
        TagValue::Assert(v) | TagValue::AssertIfTrue(v) | TagValue::AssertIfFalse(v) => {
            v.description
        }
        TagValue::PureUnlessCallableIsImpure(v) => v.description,
        TagValue::Deprecated(v) => Some(v.description),
        TagValue::Final(v) => Some(v.description),
        TagValue::Internal(v) => Some(v.description),
        TagValue::Api(v) => Some(v.description),
        TagValue::Experimental(v) => Some(v.description),
        TagValue::Pure(v) => Some(v.description),
        TagValue::Impure(v) => Some(v.description),
        TagValue::Readonly(v) => Some(v.description),
        TagValue::Immutable(v) => Some(v.description),
        TagValue::AllowPrivateMutation(v) => Some(v.description),
        TagValue::ReadonlyAllowPrivateMutation(v) => Some(v.description),
        TagValue::MustUse(v) => Some(v.description),
        TagValue::NoNamedArguments(v) => Some(v.description),
        TagValue::NotDeprecated(v) => Some(v.description),
        TagValue::EnumInterface(v) => Some(v.description),
        TagValue::ConsistentConstructor(v) => Some(v.description),
        TagValue::ConsistentTemplates(v) => Some(v.description),
        TagValue::SealProperties(v) => Some(v.description),
        TagValue::NoSealProperties(v) => Some(v.description),
        TagValue::SealMethods(v) => Some(v.description),
        TagValue::NoSealMethods(v) => Some(v.description),
        TagValue::MutationFree(v) => Some(v.description),
        TagValue::ExternalMutationFree(v) => Some(v.description),
        TagValue::SuspendsFiber(v) => Some(v.description),
        TagValue::IgnoreNullableReturn(v) => Some(v.description),
        TagValue::IgnoreFalsableReturn(v) => Some(v.description),
        TagValue::InheritDoc(v) => Some(v.description),
        TagValue::Trace(v) => Some(v.description),
        TagValue::Generic(v) => Some(v.value),
        TagValue::Invalid(v) => Some(v.value),
        TagValue::Where(_) | TagValue::TypeAlias(_) | TagValue::TypeAliasImport(_) => None,
    }
}

/// Parse a single `@see` reference token and emit the appropriate symbol span.
///
/// Supported forms:
/// - `ClassName` → `ClassReference`
/// - `\Fully\Qualified\Name` → `ClassReference` (FQN)
/// - `ClassName::method()` → `MemberAccess` (method call)
/// - `ClassName::$property` → `MemberAccess` (static property)
/// - `ClassName::CONSTANT` → `MemberAccess` (static constant)
/// - `ClassName#method()` → `MemberAccess` (legacy phpDocumentor instance
///   member fragment syntax)
/// - `function()` → `FunctionCall` (standalone function, no `::` or `#`)
/// - `http://...` / `https://...` → skipped (URLs)
fn emit_see_reference(reference: &str, file_offset: u32, spans: &mut Vec<SymbolSpan>) {
    if reference.starts_with("http://") || reference.starts_with("https://") {
        return;
    }

    // Strip trailing `()` if present (used on both methods and functions).
    let (reference, is_method_call) = match reference.strip_suffix("()") {
        Some(reference) => (reference, true),
        None => (reference, false),
    };

    // `@see` references that contain `\` are almost always fully-qualified
    // class names (e.g. `@see App\Models\User`).  Without a leading `\`,
    // `class_ref_span` would set `is_fqn = false`, causing downstream
    // consumers to prepend the current file's namespace and produce a
    // doubled name like `App\Models\App\Models\User`.  Treat any
    // backslash-containing reference as FQN by prepending `\`.
    // `file_offset` points at the original (pre-prefix) token, so the number
    // of synthetic characters we prepend must be subtracted back out of every
    // offset computed on the lengthened string, otherwise the emitted spans
    // are shifted one byte to the right.
    let owned_reference;
    let (reference, prefix_len) = if reference.contains('\\') && !reference.starts_with('\\') {
        owned_reference = format!("\\{reference}");
        (&owned_reference as &str, 1u32)
    } else {
        (reference, 0u32)
    };

    // `Class::member` names a static member; the legacy phpDocumentor
    // fragment syntax `Class#member` an instance property or method.
    let member_separator = match reference.find("::") {
        Some(pos) => Some((pos, 2, true)),
        None => reference.find('#').map(|pos| (pos, 1, false)),
    };
    if let Some((sep_pos, sep_len, is_static)) = member_separator {
        let class_part = &reference[..sep_pos];
        let member_part = &reference[sep_pos + sep_len..];

        if class_part.is_empty() || member_part.is_empty() {
            return;
        }

        let clean_class = class_part.trim_start_matches('\\');
        let is_self_like = self_static_parent_kind(clean_class).is_some();
        if !is_self_like && !is_navigable_type(clean_class) {
            return;
        }

        // Emit a ClassReference or SelfStaticParent span for the class
        // portion. Lengths and the separator position were measured on the
        // prefixed string, so undo the synthetic prefix to land on the
        // original source bytes.
        let class_start = file_offset;
        let class_end = file_offset + class_part.len() as u32 - prefix_len;
        // Pass `class_part` (which keeps any leading `\`, including the
        // synthetic one prepended above) so the emitted ClassReference
        // carries the correct `is_fqn` flag. Passing the stripped
        // `clean_class` would drop the flag and make downstream
        // consumers re-prefix the current namespace, doubling it.
        emit_identifier_span_in(
            class_part,
            class_start,
            class_end,
            ClassRefContext::DocblockSee,
            spans,
        );

        let member_start = file_offset + (sep_pos + sep_len) as u32 - prefix_len;
        // The subject keeps the leading `\` too: the resolver reads the bare
        // name as relative to the file's namespace, as in code.
        let member_name = member_part.strip_prefix('$').unwrap_or(member_part);
        if !member_name.is_empty() {
            let member_end = member_start + member_part.len() as u32;
            spans.push(SymbolSpan {
                start: member_start,
                end: member_end,
                kind: SymbolKind::MemberAccess {
                    subject_text: SubjectText::owned(class_part.to_string()),
                    member_name: crate::atom::atom(member_name),
                    is_static,
                    is_method_call,
                    docblock_ref: DocblockMemberRef::See,
                    is_array_callable: false,
                    is_nullsafe: false,
                    usage: PropertyUse::Read,
                },
            });
        }
    } else {
        // No `::` or `#` — either a class name or a standalone function.
        // Bail out unless this is self/static/parent or a navigable type
        // name; the uppercase/lowercase heuristic below then decides
        // which of the two it is.
        let clean = reference.trim_start_matches('\\');
        let self_like = self_static_parent_kind(clean);
        // A `$variable` names neither a class nor a function.
        if clean.is_empty()
            || clean.starts_with('$')
            || (self_like.is_none() && !is_navigable_type(clean))
        {
            return;
        }

        if self_like.is_some() {
            let start = file_offset;
            let end = file_offset + reference.len() as u32 - prefix_len;
            emit_identifier_span(clean, start, end, spans);
            return;
        }

        // Class names start with uppercase; function names start with
        // lowercase.  PHP convention, not enforced, but a good heuristic.
        // It reads the short name: the namespace in `App\formatPrice` is
        // capitalised whichever kind of symbol it holds.
        let short_name = clean.rsplit('\\').next().unwrap_or(clean);
        if short_name.starts_with(|c: char| c.is_ascii_uppercase()) {
            let start = file_offset;
            let end = file_offset + reference.len() as u32 - prefix_len;
            spans.push(class_ref_span_ctx(
                start,
                end,
                reference,
                ClassRefContext::DocblockSee,
            ));
        } else {
            let start = file_offset;
            let end = file_offset + reference.len() as u32 - prefix_len;
            spans.push(SymbolSpan {
                start,
                end,
                kind: SymbolKind::FunctionCall {
                    name: crate::atom::atom(clean),
                    is_definition: false,
                    is_docblock_reference: true,
                    callback: None,
                },
            });
        }
    }
}
