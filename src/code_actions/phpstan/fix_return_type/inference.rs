//! Return-type inference from function bodies.
//!
//! Walks the `return` statements of a function via the AST and
//! resolves each returned expression's type through the shared RHS
//! resolution pipeline (the same one hover, completion, and
//! diagnostics use).

use std::sync::Arc;

use mago_span::HasSpan;
use mago_syntax::cst::expression::Expression;
use mago_syntax::cst::variable::Variable;

use crate::Backend;
use crate::atom::bytes_to_str;
use crate::class_lookup::Fqn;
use crate::code_actions::cursor_context::{FunctionKinds, FunctionLike, find_enclosing_function};
use crate::parser::with_parsed_program;
use crate::php_type::{PhpType, TypeKind};
use crate::return_collection::collect_returns;
use crate::type_engine::resolver::{FileCtx, Loaders, VarResolutionCtx};
use crate::type_engine::variable::forward_walk::{BodyOwner, FunctionLikeBody};
use crate::type_engine::variable::iterable_elements::resolve_expression_type;
use crate::type_engine::variable::resolution::{VarQuery, return_values_in_body};
use crate::types::{ClassInfo, FunctionLoader, ResolvedType};

// ── Return type inference result ────────────────────────────────────────────

/// The result of inferring a return type from a function body.
///
/// Separates the native PHP type hint (for the `: type` declaration)
/// from the effective PHPStan type (for a `@return` docblock tag).
/// When the two are identical, no docblock is needed.
pub(crate) struct InferredReturnType {
    /// Valid native PHP type hint (e.g. `array`, `int`, `Foo`).
    pub(crate) native: PhpType,
    /// Full effective type including generics/shapes (e.g. `list<string>`).
    /// `None` when the native type already captures the full type.
    pub(crate) effective: Option<PhpType>,
    /// Whether every `return` in the body contributed the same type.
    ///
    /// One `return` (or several that agree) leaves nothing for the join to
    /// reconstruct: the answer is whatever that expression resolves to,
    /// nullable or generic or otherwise. Several that disagree make the
    /// result a reconstruction of the control flow instead, and it is only
    /// as complete as the branch analysis behind it — a body whose third
    /// `return` this walk mistyped or dropped still reports the other two
    /// as if they were the whole answer. Callers that have a declared type
    /// to fall back on use this to decide whether the reading is worth
    /// preferring over the declaration.
    pub(crate) returns_agree: bool,
}

// ── Backend methods ─────────────────────────────────────────────────────────

impl Backend {
    /// Infer the return type of the innermost function, method, closure or
    /// arrow function whose declaration contains `offset` (a method's
    /// `name_offset` will do) from what its body returns.
    ///
    /// Returns an [`InferredReturnType`] that separates the native PHP
    /// type hint from the richer effective type.  When they differ (e.g.
    /// `list<string>` vs `array`), the caller should add a `@return` tag.
    ///
    /// When `self_as_marker` is `true`, `return $this;` yields the self-like
    /// marker `$this` so the type engine can map it to the receiver class
    /// rather than the (possibly trait) class that declares the method.
    pub(crate) fn infer_return_type_at(
        &self,
        uri: &str,
        content: &str,
        offset: u32,
        self_as_marker: bool,
    ) -> Option<InferredReturnType> {
        // Set up the resolution infrastructure from Backend state.
        let local_classes: Vec<Arc<ClassInfo>> = self
            .symbols
            .uri_classes_index
            .read()
            .get(uri)
            .cloned()
            .unwrap_or_default();
        let block = self.import_block_in(uri, content, offset as usize);
        let class_loader = self.resolved_class_loader_with(&local_classes);
        let source_class_loader =
            self.class_loader_with(&local_classes, &block.use_map, &block.namespace);
        let function_loader = self.function_loader_with(
            None,
            &block.use_map,
            &block.symbol_imports.functions,
            &block.namespace,
        );

        infer_return_type_at(
            FileCtx::new(content, &local_classes, &class_loader, &source_class_loader)
                .with_imports(Some(&block.use_map))
                .with_backend(Some(self))
                .with_namespace(block.namespace.as_deref()),
            offset,
            Some(&function_loader),
            if self_as_marker {
                LateBound::Markers
            } else {
                LateBound::Classes
            },
        )
    }
}

// ── Shared return-type inference ────────────────────────────────────────────

/// How [`infer_return_type_at`] spells a type bound late over the class the
/// function is declared in: `return $this`, a copy of `$this`, and
/// `new static()`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LateBound {
    /// The `$this` and `static` markers, which the type engine maps to the
    /// receiver class rather than the (possibly trait) class that declares
    /// the method.
    Markers,
    /// The class, as a native return type has to.
    Classes,
    /// The class, except that `new static()` stays `static`, which a
    /// docblock can spell.
    Docblock,
}

/// Infer the return type of a function by walking all `return`
/// statements reachable from its body (not crossing into nested
/// closures/arrow functions, which have their own return types).  An
/// arrow function returns its expression.
///
/// Every returned expression is resolved through
/// [`resolve_expression_type`] — the same RHS resolution pipeline used
/// by hover, completion, and diagnostics — so literals, array shapes,
/// `new` instantiations, method calls, and variables are all handled
/// consistently and any future improvement to that pipeline benefits
/// this inference automatically.
///
/// Returns an [`InferredReturnType`] that separates the native PHP
/// type hint from the richer effective type.  When they differ (e.g.
/// `list<string>` vs `array`), the caller should add a `@return` tag.
///
/// `late_bound` decides how a return bound late over the enclosing class
/// is spelled.  The type engine needs the markers so that a fluent method
/// inherited from a trait maps to the class the method is *called on*,
/// not the trait that lexically declares it.
///
/// This is the shared core used by:
/// - `Backend::infer_return_type_at` (PHPStan code actions)
/// - `enrichment_return_type` (Generate / Update PHPDoc)
///
/// The function inferred is the innermost function, method, closure or
/// arrow function whose declaration contains `offset`.
fn infer_return_type_at(
    file: FileCtx<'_>,
    offset: u32,
    function_loader: FunctionLoader<'_>,
    late_bound: LateBound,
) -> Option<InferredReturnType> {
    let FileCtx {
        content,
        all_classes: local_classes,
        class_loader,
        ..
    } = file;
    let enclosing_class = local_classes.iter().find(|c| {
        !c.name.starts_with("__anonymous@") && offset >= c.start_offset && offset <= c.end_offset
    });
    let no_class;
    let enclosing_class: &ClassInfo = match enclosing_class {
        Some(cls) => cls,
        None => {
            no_class = crate::class_lookup::class_context_placeholder(content, offset);
            &no_class
        }
    };

    let (mut return_types, has_bare_return, has_return_with_value) =
        with_parsed_program(content, "fix_return_type_infer", |program, _content| {
            let function = find_enclosing_function(program, offset, FunctionKinds::All)?;

            let mut returns: Vec<(Option<&Expression<'_>>, usize, usize, usize)> = Vec::new();
            if let FunctionLike::ArrowFunction(arrow) = function {
                let span = arrow.expression.span();
                let (start, end) = (span.start.offset as usize, span.end.offset as usize);
                returns.push((Some(arrow.expression), start, end, start));
            } else {
                collect_returns(function.body()?.statements.iter(), &mut returns);
            }

            // Several `return`s share one walk of the body.  One it does
            // not reach is read on its own below.
            let owner = match function {
                FunctionLike::Method(method) => Some(BodyOwner::method(method)),
                FunctionLike::Function(func) => Some(BodyOwner::function(func)),
                // Their scope starts with what the code around them holds.
                FunctionLike::Closure(_) | FunctionLike::ArrowFunction(_) => None,
            };
            let body = owner
                .zip(function.body())
                .map(|(owner, block)| FunctionLikeBody {
                    parameters: function.parameter_list(),
                    block,
                    span_start: function.span().start.offset,
                    owner,
                });
            let valued = returns.iter().filter(|(expr, ..)| expr.is_some()).count();
            let walked = body
                .filter(|_| valued > 1)
                .and_then(|body| {
                    let query = VarQuery {
                        loaders: Loaders::with_function(function_loader),
                        ..VarQuery::new(
                            "",
                            file,
                            Some(enclosing_class),
                            body.block.right_brace.start.offset,
                        )
                    };
                    return_values_in_body(program, query, body)
                })
                .unwrap_or_default();

            let mut return_types: Vec<PhpType> = Vec::new();
            let mut has_bare_return = false;
            let mut has_return_with_value = false;

            for (maybe_expr, start, _end, stmt_start) in returns {
                let Some(expr) = maybe_expr else {
                    has_bare_return = true;
                    continue;
                };
                has_return_with_value = true;

                // `return $this;` is a fluent self-return.  Yield the
                // self-like marker so the caller maps it to the actual
                // receiver class rather than the class that lexically
                // declares the method (which for a trait method is the
                // trait, not the using class).
                if late_bound == LateBound::Markers && is_this_variable(expr) {
                    return_types.push(PhpType::this());
                    continue;
                }

                let reached = walked
                    .iter()
                    .find(|(at, _)| *at as usize == stmt_start)
                    .and_then(|(_, value)| value.as_deref());
                let resolved = match reached {
                    Some(types) => (!types.is_empty()).then(|| ResolvedType::types_joined(types)),
                    None => {
                        let ctx = VarResolutionCtx {
                            loaders: Loaders::with_function(function_loader),
                            ..VarResolutionCtx::new("", file, enclosing_class, start as u32)
                        };
                        resolve_expression_type(expr, &ctx)
                    }
                };
                let mut ty =
                    resolved.map_or_else(PhpType::mixed, |ty| ty.without_closure_binding());
                // `new static()` and a copy of `$this` resolve to a type
                // bound late over the declaring class.  Hand them back as
                // the `static` and `$this` markers for the same reason as
                // `$this` above, so a call through a subclass gives the
                // subclass.  A code action writes the class instead, as it
                // does for `return $this`.
                ty = match late_bound {
                    LateBound::Markers => {
                        late_bound_over_class_to_marker(&ty, &enclosing_class.fqn())
                    }
                    LateBound::Classes => late_bound_as_class(&ty),
                    LateBound::Docblock => late_bound_as_class(&static_over_class_to_keyword(
                        &ty,
                        &enclosing_class.fqn(),
                    )),
                };
                let ty = ty.resolve_names(&|name: &str| {
                    if let Some(cls) = class_loader(Fqn::new(name)) {
                        cls.fqn().to_string()
                    } else {
                        name.to_string()
                    }
                });
                return_types.push(ty);
            }

            Some((return_types, has_bare_return, has_return_with_value))
        })?;

    if !has_return_with_value && !has_bare_return {
        return Some(InferredReturnType {
            native: PhpType::void(),
            effective: None,
            returns_agree: true,
        });
    }

    if return_types.is_empty() && has_bare_return {
        return Some(InferredReturnType {
            native: PhpType::void(),
            effective: None,
            returns_agree: true,
        });
    }

    if has_bare_return {
        return_types.push(PhpType::null());
    }

    let returns_agree = return_types
        .split_first()
        .is_none_or(|(first, rest)| rest.iter().all(|ty| ty.equivalent(first)));

    // Keep exact literal alternatives in the effective PHPDoc type while
    // removing only alternatives made redundant by a broad scalar branch.
    let effective = PhpType::join_runtime_value_types(return_types);

    // The existing inference guard limits unrelated return domains, not the
    // number of exact values within one scalar domain. Otherwise four literal
    // returns would regress from one inferable `string` domain to no code
    // action merely because the shared resolver became more precise.
    let mut complexity_domains: Vec<PhpType> = Vec::new();
    for member in effective.union_members() {
        let domain = match member.as_literal() {
            Some(crate::php_type::LiteralValue::Int(_)) => PhpType::int(),
            Some(crate::php_type::LiteralValue::Float(_)) => PhpType::float(),
            Some(crate::php_type::LiteralValue::String(_)) => PhpType::string(),
            None => member.clone(),
        };
        if !complexity_domains
            .iter()
            .any(|existing| existing.equivalent(&domain))
        {
            complexity_domains.push(domain);
        }
    }
    if complexity_domains.len() > 3 {
        return None;
    }

    // Convert effective type → native PHP type hint. A body that only ever
    // returns `true` is typed `bool` in the signature rather than the
    // standalone `true` type: that spelling needs PHP 8.2, and tightening a
    // method's declared return to one boolean half would reject a subclass
    // that legitimately returns the other. The exact value survives in the
    // `@return` docblock.
    let native = effective
        .widen_boolean_literals()
        .to_native_hint_typed()
        .unwrap_or_else(PhpType::mixed);

    let needs_docblock = !native.equivalent(&effective);
    Some(InferredReturnType {
        native,
        effective: if needs_docblock {
            Some(effective)
        } else {
            None
        },
        returns_agree,
    })
}

/// Whether `expr` is the bare `$this` variable.
fn is_this_variable(expr: &Expression<'_>) -> bool {
    matches!(expr, Expression::Variable(Variable::Direct(dv)) if bytes_to_str(dv.name) == "$this")
}

/// Replace every `static` and `$this` bound over `class_fqn` in `ty` with
/// the bare `static` and `$this` markers, keeping any type arguments the
/// bound carries (`static<T>`).  A bound over any other class came from a
/// call on a different receiver and stays as it is.
fn late_bound_over_class_to_marker(ty: &PhpType, class_fqn: &str) -> PhpType {
    let recurse = |t: &PhpType| late_bound_over_class_to_marker(t, class_fqn);
    match ty.raw_kind() {
        TypeKind::StaticType(bound, args) if bound.as_str() == class_fqn => {
            late_bound_marker("static", args.as_ref(), &recurse)
        }
        TypeKind::ThisType(bound, args) if bound.as_str() == class_fqn => {
            late_bound_marker("$this", args.as_ref(), &recurse)
        }
        _ => ty.map_children(&recurse),
    }
}

/// Replace every `static` bound over `class_fqn` in `ty` with the bare
/// `static` keyword, keeping any type arguments the bound carries.
fn static_over_class_to_keyword(ty: &PhpType, class_fqn: &str) -> PhpType {
    let recurse = |t: &PhpType| static_over_class_to_keyword(t, class_fqn);
    match ty.raw_kind() {
        TypeKind::StaticType(bound, args) if bound.as_str() == class_fqn => {
            late_bound_marker("static", args.as_ref(), &recurse)
        }
        _ => ty.map_children(&recurse),
    }
}

/// The `static` / `$this` keyword with the type arguments of the bound
/// `class` (`static<T>`), each passed through `map`, or the bare keyword
/// when the bound has none.
fn late_bound_marker(
    keyword: &str,
    class: Option<&PhpType>,
    map: &dyn Fn(&PhpType) -> PhpType,
) -> PhpType {
    match class.map(PhpType::kind) {
        Some(TypeKind::Generic(g)) => PhpType::generic(keyword, g.args.iter().map(map).collect()),
        _ => PhpType::named(crate::atom::atom(keyword)),
    }
}

/// Spell every type bound late in `ty` (`static(C)`, `$this(C)`) as the
/// class `C` it is bound over, which is a type a declaration can name.  One
/// bound over no class, as a body read without its class gives, is spelled
/// as the keyword itself.
fn late_bound_as_class(ty: &PhpType) -> PhpType {
    match ty.raw_kind() {
        TypeKind::StaticType(bound, _) if bound.is_empty() => PhpType::static_(),
        TypeKind::ThisType(bound, _) if bound.is_empty() => PhpType::this(),
        TypeKind::StaticType(..) | TypeKind::ThisType(..) => match ty.late_bound_class() {
            Some(class) => class.map_children(&late_bound_as_class),
            None => ty.clone(),
        },
        _ => ty.map_children(&late_bound_as_class),
    }
}

/// Infer a `@return` type string for the function whose declaration
/// contains `decl_offset` (the start of its declaration will do).
///
/// Returns `Some("list<string>")` when the body analysis produces a
/// type richer than the native hint, or `None` when inference fails
/// or the native type already captures the full information.
///
/// This is the entry point for docblock generation (`enrichment_plain`
/// replacement for `@return`); it delegates to [`infer_return_type_at`].
pub(crate) fn enrichment_return_type(
    file: FileCtx<'_>,
    decl_offset: u32,
    function_loader: FunctionLoader<'_>,
) -> Option<PhpType> {
    let inferred = infer_return_type_at(
        file,
        decl_offset,
        function_loader,
        // Docblock generation wants a concrete written type, not a `$this`
        // marker, so resolve `return $this` to the enclosing class.
        LateBound::Docblock,
    )?;

    // Return the effective type if it's richer than the native hint,
    // otherwise return the native type (which may still be useful for
    // callers that want any inferred type, e.g. `void`).
    Some(inferred.effective.unwrap_or(inferred.native))
}
