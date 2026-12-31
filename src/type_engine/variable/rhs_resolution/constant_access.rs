//! Global constant reads: `PHP_EOL`, `SORT_ASC`, and the project's own
//! `const` and `define()` constants, typed from their initializers.

use mago_span::HasSpan;
use mago_syntax::cst::ConstantAccess;

use crate::atom::bytes_to_str;
use crate::php_type::PhpType;
use crate::type_engine::resolver::VarResolutionCtx;
use crate::types::ResolvedType;
use crate::util::strip_fqn_prefix;

/// Resolve a global constant access to the type its value holds.
pub(super) fn resolve_rhs_constant_access(
    ca: &ConstantAccess<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    let name = bytes_to_str(ca.name.value());
    let name_clean = strip_fqn_prefix(name);
    // `true`, `false`, `null` are parsed as ConstantAccess by
    // some AST variants — handle them the same as literals.
    match crate::ci_map::fold(name_clean).as_ref() {
        "true" | "false" => {
            return vec![ResolvedType::from_type_string(PhpType::bool())];
        }
        "null" => {
            return vec![ResolvedType::from_type_string(PhpType::null())];
        }
        _ => {}
    }
    // A check on the constant narrowed what it holds here.  It is keyed
    // fully qualified, as `condition_facts::expr_to_subject_key` keys it.
    if let Some(resolver) = ctx.scope_var_resolver {
        let mut key = String::with_capacity(name_clean.len() + 1);
        key.push('\\');
        key.push_str(name_clean);
        let narrowed = resolver(&key);
        if !narrowed.is_empty() {
            return narrowed;
        }
    }
    if let Some(ts) = global_constant_type(name, ca.name.span().start.offset, ctx) {
        return crate::type_engine::type_resolution::resolved_types_for_hint(
            ts,
            "",
            ctx.file.all_classes,
            ctx.file.class_loader,
        );
    }
    crate::resolution::environment_constant_type(
        name_clean,
        ctx.file.backend.map(|backend| backend.php_version()),
    )
    .map(|ts| vec![ResolvedType::from_type_string(ts)])
    .unwrap_or_default()
}

/// The type the global constant `name` holds, read from its initializer.
///
/// `offset` is where `name` is written, or `0` when it was not written in
/// the file at all. A name the initializer itself uses is looked up through
/// the same constant loader, so an unqualified `ONE` in `const TWO = ONE * 2;`
/// finds the reading namespace's `ONE` the way the reference to `TWO` found
/// that namespace's `TWO`. The text-only resolver the fold falls back to has
/// no namespace to try.
pub(super) fn global_constant_type(
    name: &str,
    offset: u32,
    ctx: &VarResolutionCtx<'_>,
) -> Option<PhpType> {
    let value = ctx.lookup_constant(name, offset)??;
    let _guard = crate::type_engine::call_resolution::claim_global_constant_initializer(name)?;
    let rctx = ctx.as_resolution_ctx();
    let resolve = |text: &str| {
        let text = text.trim();
        let is_constant_name = text
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_' || b == b'\\')
            && text
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'\\')
            // `true`, `false` and `null` are the values themselves, not the
            // stubs' `TRUE` constant, whose `(bool)1` reads only as a `bool`.
            && !["true", "false", "null"]
                .iter()
                .any(|keyword| strip_fqn_prefix(text).eq_ignore_ascii_case(keyword));
        is_constant_name
            .then(|| global_constant_type(text, 0, ctx))
            .flatten()
            .or_else(|| crate::Backend::resolve_arg_text_to_type(text, &rctx))
    };
    // An array initialiser's elements fold the way a whole one does, so
    // `[ONE, 'c' => true ? 0 : 1]` keeps its shape.
    let resolve_element = |text: &str| {
        crate::type_engine::type_ops::const_fold::fold_constant_expression(text, &resolve)
            .or_else(|| resolve(text))
    };
    super::infer_type_from_constant_value_resolved(&value, &resolve_element).or_else(|| {
        crate::type_engine::type_ops::const_fold::folded_constant_type(
            strip_fqn_prefix(name),
            &value,
            &resolve,
        )
        .or_else(|| crate::type_engine::call_resolution::global_constant_object_type(&value, &rctx))
        // A closure in a constant expression (PHP 8.5): the classes its
        // signature names were qualified when the declaring file was parsed.
        .or_else(|| {
            crate::completion::source::helpers::closure_literal_parts(&value)?;
            crate::Backend::resolve_arg_text_to_type(&value, &rctx)
        })
    })
}
