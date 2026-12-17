//! What a callee leaves in a by-reference parameter.
//!
//! A parameter declared `?string &$key` describes what the *caller* may
//! hand over, and a callee that unconditionally assigns a `string` to it
//! has said something the declaration cannot: after the call the caller's
//! variable holds a `string`, null included nowhere. PHPStan reads the
//! same thing out of the body; without it every out-parameter reads back
//! at its widest declared form and the reads below the call are checked
//! against a type the callee ruled out.
//!
//! The reading is a *refinement only*: a body whose result the declaration
//! does not already admit is discarded, so an imprecise walk can lose
//! sharpness but never contradict what the signature promises. When the
//! parameter carries no type at all, there is nothing to contradict and
//! the reading stands on its own.
//!
//! The walk is the same forward walker every other consumer asks, run once
//! to the end of the body while it reads the parameter at each point the
//! body can be left through, so branch merging and narrowing are accounted
//! for by the shared pipeline rather than by a second one written here.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use mago_span::HasSpan;
use mago_syntax::cst::Program;
use mago_syntax::cst::argument::ArgumentList;
use mago_syntax::cst::class_like::member::ClassLikeMember;
use mago_syntax::cst::class_like::method::MethodBody;
use mago_syntax::cst::statement::Statement;

use crate::Backend;
use crate::atom::{Atom, AtomMap, atom};
use crate::class_lookup::Fqn;
use crate::parser::with_parsed_program;
use crate::php_type::{PhpType, TypeKind};
use crate::type_engine::conditional_resolution::{
    ConditionalClassContext, TemplateContext, VarClassStringResolver,
    resolve_conditional_with_text_args_and_defaults,
};
use crate::type_engine::resolver::{FileCtx, Loaders, ResolutionCtx};
use crate::type_engine::variable::forward_walk::{BodyOwner, FunctionLikeBody};
use crate::type_engine::variable::resolution::VarQuery;
use crate::types::{ClassInfo, FunctionInfo, ParameterInfo, SharedVec};

// ─── Callee identity ────────────────────────────────────────────────────────

/// The callee a by-reference argument was handed to.
///
/// Carries enough to find the declaration's source, and doubles as the
/// owner whose `@template` parameters an out type may name.
pub(crate) enum OutParamCallee {
    /// A global function, by the signature the function loader answered
    /// with.
    Function(Box<FunctionInfo>),
    /// A method, by the (already fully resolved) receiver class and the
    /// method name the call selected.
    Method(Arc<ClassInfo>, Atom),
}

impl OutParamCallee {
    /// The parameters the callee declares.
    pub(crate) fn parameters(&self) -> SharedVec<ParameterInfo> {
        match self {
            Self::Function(fi) => fi.parameters.clone(),
            Self::Method(cls, name) => cls
                .get_method(name)
                .map(|m| m.parameters.clone())
                .unwrap_or_default(),
        }
    }

    /// The `@template` parameters the callee declares.
    ///
    /// An out type written in one of them (`usort`'s
    /// `array<TKey, TValue> &$array`) describes the caller's variable only
    /// once the call site has bound them, so the by-reference write-back
    /// paths leave such a parameter alone.
    pub(crate) fn template_params(&self) -> &[Atom] {
        match self {
            Self::Function(fi) => &fi.template_params,
            Self::Method(cls, name) => match cls.get_method(name) {
                Some(m) => m.template_params(),
                None => &[],
            },
        }
    }

    /// Whether `out`, a `@param-out` type, names something only the call
    /// can say: a template of the callee or of its class, or `static`.
    pub(crate) fn out_type_needs_call(&self, out: &PhpType) -> bool {
        out.references_any_name(self.template_params())
            || match self {
                Self::Function(_) => false,
                Self::Method(cls, _) => {
                    out.contains_self_ref() || out.references_any_name(&cls.template_params)
                }
            }
    }

    /// `out`, what the callee leaves in a by-reference argument, with the
    /// templates it names replaced by what `subs` binds them to and
    /// `static` by `called`, the object or class the call is made on.
    pub(crate) fn bind_out_type(
        &self,
        out: &PhpType,
        subs: &HashMap<String, PhpType>,
        called: Option<&PhpType>,
    ) -> PhpType {
        let none = AtomMap::default();
        let bounds = match self {
            Self::Function(fi) => &fi.template_param_bounds,
            Self::Method(cls, name) => cls
                .get_method_ci(name)
                .map_or(&none, |m| m.template_param_bounds()),
        };
        let bound = super::substitute_call_return(out, subs, self.template_params(), bounds);
        match called {
            Some(called) if bound.contains_self_ref() => bound.replace_self_fixed(called),
            _ => bound,
        }
    }

    /// Whether the callee is declared by the embedded stubs rather than by
    /// project or library code.
    ///
    /// A built-in's by-reference parameter type is often looser than what
    /// it actually writes (`array_shift(array &$array)` keeps the element
    /// type), while a user callee is held to its declaration.
    ///
    /// A function is judged by its name alone: PHP cannot redeclare a
    /// built-in, so a declaration of one found in the project is a stub
    /// package (`phpstan/php-8-stubs`) or a polyfill describing it.
    pub(crate) fn is_builtin(&self, backend: &Backend) -> bool {
        match self {
            Self::Function(fi) => {
                let fqn = match fi.namespace {
                    Some(ref ns) => format!("{ns}\\{}", fi.name),
                    None => fi.name.to_string(),
                };
                backend
                    .stub_function_index
                    .read()
                    .contains_key(fqn.as_str())
            }
            Self::Method(cls, name) => {
                let loader = |n: Fqn<'_>| backend.find_or_load_class(&n);
                let declaring = crate::hover::find_declaring_class(
                    cls,
                    name,
                    &crate::hover::MemberKindForOrigin::Method,
                    &loader,
                );
                crate::stubs::is_builtin_class(backend, &declaring.fqn())
            }
        }
    }

    /// The receiver's FQN, for resolving `self`/`static` inside a
    /// `@param-out` conditional's own text. `None` for a plain function,
    /// which has no such receiver.
    fn declaring_fqn(&self) -> Option<Atom> {
        match self {
            Self::Function(_) => None,
            Self::Method(cls, _) => Some(cls.fqn()),
        }
    }

    /// The namespace the callee's parameter defaults were written in.
    fn default_namespace(&self) -> Option<&str> {
        match self {
            Self::Function(fi) => fi.namespace.as_deref(),
            Self::Method(cls, name) => cls.get_method_ci(name)?.default_namespace(),
        }
    }

    /// The memo key identifying one parameter of this callee.
    ///
    /// Built from interned names the symbol tables already hold, so it
    /// adds nothing to the global interner. `param_index` disambiguates
    /// two parameters of the same callee; the empty owner marks a plain
    /// function.
    fn key(&self, param_index: usize) -> OutTypeKey {
        match self {
            // Two namespaces can each declare a function of the same name.
            Self::Function(fi) => (
                fi.namespace.as_deref().map(atom).unwrap_or_default(),
                fi.name,
                param_index as u16,
            ),
            Self::Method(cls, name) => (atom(cls.fqn().as_ref()), *name, param_index as u16),
        }
    }

    /// The file the callee's body lives in, and the byte offset of its
    /// name token there.
    ///
    /// A method inherited from a trait or a parent is read out of the file
    /// that *declares* it: `name_offset` is relative to that file, so
    /// reading the receiver's own file at the same offset would land
    /// somewhere unrelated.
    fn declaration_site(&self, backend: &Backend) -> Option<(String, u32)> {
        match self {
            Self::Function(fi) => {
                let fqn = match fi.namespace {
                    Some(ref ns) => format!("{ns}\\{}", fi.name),
                    None => fi.name.to_string(),
                };
                let uri = backend
                    .symbols
                    .global_functions
                    .read()
                    .get(fqn.as_str())
                    .map(|(uri, _)| uri.clone())?;
                // An embedded stub has a synthetic URI and no body to read.
                if uri.starts_with(crate::stubs::STUB_FUNCTION_URI_PREFIX) {
                    return None;
                }
                (fi.name_offset != 0).then_some((uri, fi.name_offset))
            }
            Self::Method(cls, name) => {
                let loader = |n: Fqn<'_>| backend.find_or_load_class(&n);
                let declaring = crate::hover::find_declaring_class(
                    cls,
                    name,
                    &crate::hover::MemberKindForOrigin::Method,
                    &loader,
                );
                let method = declaring.get_method(name)?;
                if method.is_virtual || method.name_offset == 0 {
                    return None;
                }
                let uri = backend
                    .symbols
                    .fqn_uri_index
                    .read()
                    .get(&declaring.fqn())
                    .cloned()?;
                Some((uri, method.name_offset))
            }
        }
    }
}

// ─── Request-scoped memo ────────────────────────────────────────────────────

/// `(declaring class FQN or empty, function/method name, parameter index)`.
type OutTypeKey = (Atom, Atom, u16);

/// Memoized out-parameter readings.
type OutTypeMemo = crate::type_engine::BoundedMemo<OutTypeKey, Option<PhpType>>;

thread_local! {
    /// When `Some`, memoizes completed out-parameter readings for the
    /// current request. Every call site that passes a variable to the
    /// same out-parameter would otherwise re-walk the whole callee body,
    /// and a by-reference helper called from fifty places is common.
    static OUT_TYPE_MEMO: RefCell<Option<OutTypeMemo>> = const { RefCell::new(None) };

    /// The out-parameters currently being read. A callee that reaches
    /// itself (directly or through a cycle) re-enters on the same key and
    /// falls back to its declaration rather than recursing.
    static OUT_TYPE_VISITED: RefCell<HashSet<OutTypeKey>> = RefCell::new(HashSet::new());
}

/// Activate the out-parameter memo for the current thread.
/// The guard [`with_out_type_memo`] hands back.
pub(crate) type OutTypeMemoGuard = crate::type_engine::MemoGuard<OutTypeMemo>;

pub(super) fn with_out_type_memo(scope: crate::type_engine::MemoScope) -> OutTypeMemoGuard {
    crate::type_engine::activate_memo(&OUT_TYPE_MEMO, scope)
}

/// How deep a chain of out-parameter readings may go.
///
/// Cycles are broken by [`OUT_TYPE_VISITED`]; this bounds the *cost* of
/// an acyclic chain, since each level runs a full forward walk of a body
/// that may in turn drive return-type inference of its own.
const MAX_OUT_TYPE_DEPTH: u8 = 2;

// ─── Entry point ────────────────────────────────────────────────────────────

/// The type the caller's argument holds after the call returns.
///
/// Starts from [`ParameterInfo::out_type`] — the declaration, with the
/// null an out-parameter's `= null` default implies removed — and
/// sharpens it with what the callee's body actually leaves behind.
pub(crate) fn effective_out_type(
    param: &ParameterInfo,
    param_index: usize,
    callee: &OutParamCallee,
    backend: Option<&Backend>,
) -> Option<PhpType> {
    let declared = param.out_type();
    let Some(backend) = backend else {
        return declared;
    };
    let Some(inferred) = infer_out_type(backend, callee, param, param_index) else {
        return declared;
    };
    match declared {
        // The declaration is the contract; a reading of the body may only
        // narrow it. A body the walk mistyped would otherwise hand the
        // caller a type the signature never promised.
        Some(declared) if inferred.is_subtype_of(&declared) => Some(inferred),
        Some(declared) => Some(declared),
        // Nothing declared, nothing to contradict.
        None => Some(inferred),
    }
}

/// The call site a conditional out type is decided at.
#[derive(Clone, Copy)]
pub(crate) struct OutParamCall<'a, 'b> {
    pub(crate) argument_list: &'a ArgumentList<'b>,
    /// The source text the argument spans point into.
    pub(crate) content: &'a str,
    /// The receiver of a method call, as the call found it, which a
    /// `($this is self::A ? …)` out type is decided by.
    pub(crate) this_type: Option<&'a PhpType>,
}

/// Decide a PHPStan conditional out type against the arguments *this*
/// call actually supplied.
///
/// [`effective_out_type`] answers for the declaration, which is shared by
/// every call site, so a conditional (`@param-out ($arg is null ? A&I :
/// A) $arg`) survives it unevaluated — only the call site knows what was
/// passed, so only the call site can pick a branch. Returns `hint`
/// unchanged when it isn't a conditional, or when the condition can't be
/// decided from this call's arguments.
pub(crate) fn resolve_out_type_for_call(
    hint: PhpType,
    parameters: &[ParameterInfo],
    callee: &OutParamCallee,
    call: OutParamCall<'_, '_>,
    resolution_ctx: &ResolutionCtx<'_>,
    var_resolver: VarClassStringResolver<'_>,
) -> PhpType {
    if !matches!(hint.kind(), TypeKind::Conditional(_)) {
        return hint;
    }
    let OutParamCall {
        argument_list,
        content,
        this_type,
    } = call;
    let text_args = super::super::variable::raw_type_inference::extract_arg_texts_from_ast(
        argument_list,
        content,
    )
    .join(", ");
    let arg_type_resolver = |text: &str| Backend::resolve_arg_text_to_type(text, resolution_ctx);
    let default_type_resolver = |text: &str, namespace: Option<&str>| {
        Backend::resolve_arg_text_to_type(text, &resolution_ctx.written_in(namespace))
    };
    let tpl = TemplateContext {
        defaults: None,
        params: &[],
        bindings: &[],
        arg_type_resolver: Some(&arg_type_resolver),
        default_type_resolver: Some(&default_type_resolver),
        this_type,
        subs: None,
    };
    let declaring_fqn = callee.declaring_fqn();
    resolve_conditional_with_text_args_and_defaults(
        &hint,
        parameters,
        &text_args,
        var_resolver,
        ConditionalClassContext {
            calling: resolution_ctx.current_class.map(|c| c.fqn().as_str()),
            declaring: declaring_fqn.as_deref(),
            written_class: Some(&|name: &str| resolution_ctx.written_names().resolve_class(name)),
            namespace: callee.default_namespace(),
        },
        resolution_ctx.file.class_loader,
        &tpl,
    )
    .unwrap_or(hint)
}

/// Read the callee's body for the type it leaves in `param`, memoized and
/// bounded.
fn infer_out_type(
    backend: &Backend,
    callee: &OutParamCallee,
    param: &ParameterInfo,
    param_index: usize,
) -> Option<PhpType> {
    let key = callee.key(param_index);

    crate::type_engine::memoized_bounded_inference(
        &OUT_TYPE_MEMO,
        &OUT_TYPE_VISITED,
        crate::type_engine::BoundedInference::OutParam,
        MAX_OUT_TYPE_DEPTH,
        key,
        key,
        || {
            callee
                .declaration_site(backend)
                .and_then(|(uri, name_offset)| {
                    read_out_type(backend, &uri, name_offset, &param.name)
                })
                .filter(|ty| !ty.is_untyped() && !ty.is_mixed())
        },
    )
}

/// Resolve `param_name` at every point the body declared at `name_offset`
/// in `uri` can leave through, and join the readings.
///
/// The closing brace is where the fall-through paths have all merged, so
/// a parameter every path assigns reads back as what they assigned and one
/// only some paths touch reads back as the join with its declared type.
/// A `return` leaves the parameter holding whatever it held there, which
/// the closing brace never sees, so each one is read too. One walk of the
/// body collects them all.
fn read_out_type(
    backend: &Backend,
    uri: &str,
    name_offset: u32,
    param_name: &str,
) -> Option<PhpType> {
    crate::type_engine::body_reads::record(uri, name_offset);
    let content = backend.get_file_content_arc(uri)?;
    let file_ctx = backend.file_context_in(uri, &content);
    // A file may declare several `namespace` blocks; the callee's names
    // resolve against the namespace and imports of the one its declaration
    // sits in.
    let namespace = file_ctx.namespace_at(name_offset);
    let use_map = file_ctx.use_map_at(name_offset);
    let class_loader = backend.class_loader_with(&file_ctx.classes, use_map, namespace);
    let resolved_class_loader = backend.resolved_class_loader_with(&file_ctx.classes);
    let function_loader = backend.function_loader_with(
        file_ctx.resolved_names.as_deref(),
        use_map,
        &file_ctx.symbol_imports_at(name_offset).functions,
        namespace,
    );

    // The scope cache and the chain cache both key on offsets alone, and
    // the offsets below belong to another file. Neither may answer, nor
    // record, anything while this walk runs.
    let _isolated = (
        crate::type_engine::variable::forward_walk::suspend_diagnostic_scope(),
        crate::type_engine::resolver::with_isolated_chain_cache(),
    );

    // Every resolution while the walk below reads the body parses the
    // declaring file, so share one parse of it with the rest of the pass.
    let _parse_guard = crate::parser::with_parse_cache_arc(std::sync::Arc::clone(&content));
    let types = with_parsed_program(&content, "out_param_body", |program, content| {
        let Some(body) = declared_body(program, name_offset) else {
            return Vec::new();
        };
        let body_end = body.block.right_brace.start.offset;
        let enclosing_class = file_ctx.classes.iter().find(|c| {
            !c.name.starts_with("__anonymous@")
                && body_end >= c.start_offset
                && body_end <= c.end_offset
        });
        let placeholder;
        let current_class = match enclosing_class {
            Some(cls) => cls.as_ref(),
            None => {
                placeholder = crate::class_lookup::class_context_placeholder(content, body_end);
                &placeholder
            }
        };
        crate::type_engine::variable::resolution::resolve_variable_at_body_exits(
            program,
            VarQuery {
                loaders: Loaders::with_function(Some(&function_loader)),
                ..VarQuery::new(
                    param_name,
                    FileCtx::new(
                        content,
                        &file_ctx.classes,
                        &resolved_class_loader,
                        &class_loader,
                    )
                    .with_imports(Some(use_map))
                    .with_backend(Some(backend)),
                    Some(current_class),
                    body_end,
                )
            },
            body,
        )
    });
    (!types.is_empty()).then(|| crate::types::ResolvedType::types_joined(&types))
}

/// The body of the function or method whose name token starts at
/// `name_offset`.
///
/// `None` for a declaration with no body (abstract, interface) and for an
/// offset that names nothing in this file, which is what a stale index
/// entry looks like.
fn declared_body<'a>(program: &'a Program<'a>, name_offset: u32) -> Option<FunctionLikeBody<'a>> {
    fn in_statements<'a>(
        statements: impl Iterator<Item = &'a Statement<'a>>,
        name_offset: u32,
    ) -> Option<FunctionLikeBody<'a>> {
        for stmt in statements {
            let found = match stmt {
                Statement::Function(func) if func.name.span.start.offset == name_offset => {
                    Some(FunctionLikeBody {
                        parameters: &func.parameter_list,
                        block: &func.body,
                        span_start: func.span().start.offset,
                        owner: BodyOwner::function(func),
                    })
                }
                _ if let Some(body) = crate::parser::class_like_body(stmt) => {
                    in_members(body.members.iter(), name_offset)
                }
                Statement::Namespace(ns) => in_statements(ns.statements().iter(), name_offset),
                Statement::Block(block) => in_statements(block.statements.iter(), name_offset),
                _ => None,
            };
            if found.is_some() {
                return found;
            }
        }
        None
    }

    fn in_members<'a>(
        members: impl Iterator<Item = &'a ClassLikeMember<'a>>,
        name_offset: u32,
    ) -> Option<FunctionLikeBody<'a>> {
        for member in members {
            if let ClassLikeMember::Method(method) = member
                && method.name.span.start.offset == name_offset
                && let MethodBody::Concrete(block) = &method.body
            {
                return Some(FunctionLikeBody {
                    parameters: &method.parameter_list,
                    block,
                    span_start: method.span().start.offset,
                    owner: BodyOwner::method(method),
                });
            }
        }
        None
    }

    in_statements(program.statements.iter(), name_offset)
}

#[cfg(test)]
#[path = "out_param_tests.rs"]
mod tests;
