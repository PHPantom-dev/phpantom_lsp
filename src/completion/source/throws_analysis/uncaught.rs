//! Which exceptions a function or method lets escape: everything a `throw`
//! in its body throws, everything a callee it calls declares with
//! `@throws`, and every inline `/** @throws */` annotation, less what an
//! enclosing `try` catches.
//!
//! The body is read from the AST (see [`walk_throw_sites`]), so a string, a
//! comment or a nested closure is never mistaken for code, and receivers
//! and thrown values are typed by the forward walker: `$this->repo->find()`,
//! a variable assigned from a factory, and `throw $e` inside a `catch` all
//! resolve the way hover and diagnostics see them.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

use mago_span::HasSpan;
use mago_syntax::cst::*;
use mago_syntax::walker::Walker;
use tower_lsp_server::gen_lsp_types::Position;

use crate::atom::{atom, bytes_to_str};
use crate::class_lookup::{Fqn, ResolvedClassLoader, SourceClassLoader};
use crate::completion::source::comment_position::{docblock_start_at, position_to_byte_offset};
use crate::php_type::PhpType;
use crate::type_engine::resolver::{FileCtx, Loaders, VarResolutionCtx};
use crate::type_engine::variable::forward_walk::{self, ThrowSiteSink, walk_throw_sites};
use crate::types::{ClassInfo, FunctionLoader, PerBlock};

/// What the analysis resolves the names and calls in a body with.
pub(crate) struct ThrowsContext<'a> {
    /// Resolves a class name as written in the file to its [`ClassInfo`].
    pub class_loader: &'a SourceClassLoader<'a>,
    /// Loads a class by its already-resolved name.
    pub resolved_class_loader: &'a ResolvedClassLoader<'a>,
    /// Resolves a function name to its [`FunctionInfo`](crate::types::FunctionInfo).
    pub function_loader: FunctionLoader<'a>,
    /// Use-statement map for the current file (short name → FQN).
    pub use_map: &'a HashMap<String, String>,
    /// The classes the file declares, which `$this` and `self` name.
    pub local_classes: &'a [Arc<ClassInfo>],
    /// The backend whose caches the type engine reads through.
    pub backend: Option<&'a crate::Backend>,
}

/// [`find_uncaught_throw_types_with_context`] with nothing to resolve
/// names or calls with: only what the body itself spells out.
pub(crate) fn find_uncaught_throw_types(content: &str, position: Position) -> Vec<PhpType> {
    find_uncaught_throw_types_with_context(content, position, None)
}

/// The exception types the function or method documented at `position`
/// throws without catching, as fully-qualified names in the order the body
/// first throws them.
///
/// `position` is in the docblock above the declaration or at its start, or
/// just after a `/**` being typed there.
pub(crate) fn find_uncaught_throw_types_with_context(
    content: &str,
    position: Position,
    ctx: Option<&ThrowsContext<'_>>,
) -> Vec<PhpType> {
    let no_imports = HashMap::new();
    let no_class = |_: &str| None;
    let no_resolved_class = |_: Fqn<'_>| None;
    let fallback;
    let ctx = match ctx {
        Some(ctx) => ctx,
        None => {
            fallback = ThrowsContext {
                class_loader: &no_class,
                resolved_class_loader: &no_resolved_class,
                function_loader: None,
                use_map: &no_imports,
                local_classes: &[],
                backend: None,
            };
            &fallback
        }
    };
    with_documented_function_body(content, position, |body, content, trivia| {
        // Every receiver is typed from one walk of the body (see
        // `record_body_scopes`), and a callee's inferred return type is
        // worked out once however often the body calls it.
        let _engine_caches = crate::type_engine::call_resolution::activate_type_engine_caches();
        let _scope_cache = forward_walk::with_diagnostic_scope_cache();
        record_body_scopes(content, ctx, None, &[body.span().start.offset]);
        let mut uncaught: Vec<PhpType> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for site in uncaught_throw_sites(body, content, trivia, ctx) {
            if seen.insert(site.exception.to_ascii_lowercase()) {
                uncaught.push(PhpType::named(atom(&site.exception)));
            }
        }
        uncaught
    })
    .unwrap_or_default()
}

/// One place a body lets an exception escape.
pub(crate) struct UncaughtThrow {
    /// The byte range of the code that throws: the `throw`, the call
    /// whose callee declares the exception, or the inline `@throws`
    /// annotation.
    pub start: u32,
    pub end: u32,
    /// The exception class, fully qualified and spelled the way its
    /// declaration spells it when it can be loaded.
    pub exception: String,
}

/// Walk the bodies starting at `body_offsets` once for the scope each of
/// their statements runs in, so typing a receiver reads the scope there
/// instead of walking the body up to it.  Only takes effect while a
/// diagnostic scope cache is active.
pub(crate) fn record_body_scopes(
    content: &str,
    ctx: &ThrowsContext<'_>,
    uri: Option<&str>,
    body_offsets: &[u32],
) {
    forward_walk::build_diagnostic_scopes_for_offsets(
        content,
        ctx.local_classes,
        &PerBlock::single(ctx.resolved_class_loader),
        &PerBlock::single(ctx.class_loader),
        &PerBlock::single(ctx.use_map),
        ctx.backend,
        uri,
        Loaders::with_function(ctx.function_loader),
        ctx.backend.map(|backend| &backend.resolved_class_cache),
        body_offsets,
    );
}

/// Every place in `body` that throws an exception no enclosing `try`
/// catches, in source order.  An exception thrown in several places is
/// listed at each of them.
///
/// The scopes the receivers are typed with are read from the active
/// diagnostic scope cache when [`record_body_scopes`] filled it for the
/// body, and worked out on demand otherwise.
pub(crate) fn uncaught_throw_sites(
    body: &Block<'_>,
    content: &str,
    trivia: &[Trivia<'_>],
    ctx: &ThrowsContext<'_>,
) -> Vec<UncaughtThrow> {
    let mut analysis = Analysis {
        content,
        ctx,
        resolved_class_loader: ctx.resolved_class_loader,
        placeholder: crate::class_lookup::class_context_placeholder(
            content,
            body.span().start.offset,
        ),
        sites: Vec::new(),
        tries: Vec::new(),
    };
    for statement in body.statements.iter() {
        walk_throw_sites(statement, &mut analysis);
    }
    analysis.inline_annotations(body.span(), trivia);
    analysis.uncaught()
}

/// Run `with` on the body of the function or method documented at
/// `position`: the one whose docblock holds it, or the one a `/**` being
/// typed at it is about to document.  `None` for an abstract method, or
/// when no declaration follows.
pub(crate) fn with_documented_function_body<T>(
    content: &str,
    position: Position,
    with: impl FnOnce(&Block<'_>, &str, &[Trivia<'_>]) -> T,
) -> Option<T> {
    let offset = position_to_byte_offset(content, position).min(content.len());
    let content = with_open_docblock_blanked(content, offset);
    // The body's receivers are typed by walks of the same text, which then
    // share this parse.
    let _parse_guard = crate::parser::with_parse_cache(&content);
    crate::parser::with_parsed_program(&content, "throws_analysis", |program, content| {
        let mut found = DocumentedFunction {
            offset: offset as u32,
            content,
            trivia: program.trivia.as_slice(),
            body: None,
        };
        for statement in program.statements.iter() {
            FindDocumented.walk_statement(statement, &mut found);
        }
        let body = found.body.flatten()?;
        Some(with(body, content, program.trivia.as_slice()))
    })
}

/// `content` with the docblock `offset` sits in blanked out when it has not
/// been closed yet, so the declaration after it parses: completion on `/**`
/// fires before the editor has closed the comment.
pub(crate) fn with_open_docblock_blanked(content: &str, offset: usize) -> Cow<'_, str> {
    let Some(open) = docblock_start_at(content, offset) else {
        return Cow::Borrowed(content);
    };
    // The comment runs on to the first `*/`.  A line before that which a
    // docblock does not hold, one that does not start with `*`, is code the
    // comment swallowed: the docblock being typed ends where that code
    // starts.
    let after = &content[offset..];
    let comment = after.find("*/").map_or(after, |close| &after[..close]);
    let mut lines = comment.split_inclusive('\n');
    let mut end = offset + lines.next().map_or(0, str::len);
    let mut swallowed = false;
    for line in lines {
        let text = line.trim_start();
        if !text.is_empty() && !text.starts_with('*') {
            swallowed = true;
            break;
        }
        end += line.len();
    }
    if !swallowed && comment.len() < after.len() {
        return Cow::Borrowed(content);
    }
    let blank: String = content[open..end]
        .bytes()
        .map(|byte| if byte == b'\n' { '\n' } else { ' ' })
        .collect();
    let mut blanked = content.to_string();
    blanked.replace_range(open..end, &blank);
    Cow::Owned(blanked)
}

struct DocumentedFunction<'a, 'ast, 'arena> {
    offset: u32,
    content: &'a str,
    trivia: &'a [Trivia<'arena>],
    /// The declaration found: its body, or `None` for one without.
    body: Option<Option<&'ast Block<'arena>>>,
}

impl<'ast, 'arena> DocumentedFunction<'_, 'ast, 'arena> {
    /// Take `node` when the code at `offset` documents it: `offset` is in
    /// the docblock right above it, or only whitespace lies between them.
    fn consider(&mut self, node: &impl HasSpan, body: Option<&'ast Block<'arena>>) {
        if self.body.is_some() {
            return;
        }
        let start = node.span().start.offset;
        if start < self.offset {
            return;
        }
        let documents = match crate::symbol_map::docblock::get_docblock_text_with_offset(
            self.trivia,
            self.content,
            node,
        ) {
            Some((_, docblock_start)) => docblock_start <= self.offset,
            None => self.content[self.offset as usize..start as usize]
                .trim()
                .is_empty(),
        };
        if documents {
            self.body = Some(body);
        }
    }
}

struct FindDocumented;

impl<'ast, 'arena> Walker<'ast, 'arena, DocumentedFunction<'_, 'ast, 'arena>> for FindDocumented {
    crate::ast_walk::iterative_binary_walk!(DocumentedFunction<'_, 'ast, 'arena>);

    fn walk_in_function(
        &self,
        function: &'ast Function<'arena>,
        found: &mut DocumentedFunction<'_, 'ast, 'arena>,
    ) {
        found.consider(function, Some(&function.body));
    }

    fn walk_in_method(
        &self,
        method: &'ast Method<'arena>,
        found: &mut DocumentedFunction<'_, 'ast, 'arena>,
    ) {
        let body = match &method.body {
            MethodBody::Concrete(block) => Some(block),
            MethodBody::Abstract(_) => None,
        };
        found.consider(method, body);
    }
}

/// A `try` statement's protected block and what its `catch` clauses take.
struct TryRegion {
    block: (u32, u32),
    /// The caught classes, resolved.
    catches: Vec<String>,
}

/// The throw sites of one body, as they are collected.
struct Analysis<'a, 'c> {
    content: &'a str,
    ctx: &'a ThrowsContext<'c>,
    /// Loads a class by the name the analysis resolved it to.
    resolved_class_loader: &'a ResolvedClassLoader<'a>,
    /// What `$this` and `self` are read as outside a class.
    placeholder: ClassInfo,
    /// Each exception class a site can throw, with the site's range.
    sites: Vec<UncaughtThrow>,
    tries: Vec<TryRegion>,
}

impl Analysis<'_, '_> {
    /// The class the code at `offset` is written in, or the placeholder
    /// for its namespace outside one.
    fn current_class(&self, offset: u32) -> &ClassInfo {
        crate::class_lookup::find_class_at_offset(self.ctx.local_classes, offset)
            .unwrap_or(&self.placeholder)
    }

    /// The forward walker's context for an expression at `offset`.
    fn var_ctx(&self, offset: u32) -> VarResolutionCtx<'_> {
        let current_class = self.current_class(offset);
        VarResolutionCtx {
            loaders: Loaders::with_function(self.ctx.function_loader),
            resolved_class_cache: self
                .ctx
                .backend
                .map(|backend| &backend.resolved_class_cache),
            ..VarResolutionCtx::new(
                "",
                FileCtx::new(
                    self.content,
                    self.ctx.local_classes,
                    self.resolved_class_loader,
                    self.ctx.class_loader,
                )
                .with_imports(Some(self.ctx.use_map))
                .with_backend(self.ctx.backend),
                current_class,
                offset,
            )
        }
    }

    /// The FQN of a class `name` written in the file names, spelled the way
    /// its declaration spells it when it can be loaded.
    fn written_class(&self, name: &str, offset: u32) -> String {
        let resolved = crate::names::resolve_code_class_name(
            name,
            self.current_class(offset).file_namespace.as_deref(),
            Some(self.ctx.use_map),
            self.ctx.local_classes,
            self.ctx.class_loader,
        );
        self.canonical(&resolved)
    }

    fn canonical(&self, fqn: &str) -> String {
        (self.resolved_class_loader)(Fqn::new(fqn))
            .map(|cls| cls.fqn().to_string())
            .unwrap_or_else(|| fqn.trim_start_matches('\\').to_string())
    }

    /// The class `expr` names in `new X` or `X::m()`.
    fn class_named(&self, expr: &Expression<'_>, offset: u32) -> Option<String> {
        let var_ctx = self.var_ctx(offset);
        crate::class_lookup::class_expression_name(
            expr,
            var_ctx.current_class,
            self.ctx.local_classes,
            self.ctx.class_loader,
            Some(self.ctx.use_map),
        )
        .map(|name| self.canonical(&name))
    }

    /// The classes `expr` holds where it is written.
    fn classes_of(&self, expr: &Expression<'_>) -> Vec<String> {
        let offset = expr.span().start.offset;
        let Some(ty) = crate::type_engine::variable::iterable_elements::resolve_expression_type(
            expr,
            &self.var_ctx(offset),
        ) else {
            return Vec::new();
        };
        let mut classes = Vec::new();
        for member in ty.union_members() {
            let member = member.non_null_type().unwrap_or_else(|| member.clone());
            // `Foo&Throwable`, a caught class not known to be `Throwable`,
            // throws a `Foo`; the `Throwable` only restates what any thrown
            // value is.
            let parts = match member.kind() {
                crate::php_type::TypeKind::Intersection(parts) => parts
                    .iter()
                    .filter(|part| {
                        !part.base_name().is_some_and(|name| {
                            name.trim_start_matches('\\')
                                .eq_ignore_ascii_case("Throwable")
                        })
                    })
                    .cloned()
                    .collect(),
                _ => vec![member],
            };
            for part in parts {
                if let Some(name) = part.base_name()
                    && !crate::php_type::is_primitive_scalar_name(name)
                {
                    classes.push(self.canonical(name));
                }
            }
        }
        classes
    }

    fn merged(&self, class_name: &str) -> Option<Arc<ClassInfo>> {
        let cls = (self.resolved_class_loader)(Fqn::new(class_name))?;
        Some(crate::virtual_members::resolve_class_fully_maybe_cached(
            &cls,
            self.resolved_class_loader,
            self.ctx
                .backend
                .map(|backend| &backend.resolved_class_cache),
        ))
    }

    /// Add the exceptions a callee declares with `@throws`.
    fn add_declared(&mut self, (start, end): (u32, u32), throws: &[PhpType]) {
        for ty in throws {
            for member in ty.union_members() {
                if let Some(name) = member.base_name() {
                    let exception = self.canonical(name);
                    self.sites.push(UncaughtThrow {
                        start,
                        end,
                        exception,
                    });
                }
            }
        }
    }

    fn add_method(
        &mut self,
        range: (u32, u32),
        classes: Vec<String>,
        method: &ClassLikeMemberSelector<'_>,
        through_class: bool,
    ) {
        let ClassLikeMemberSelector::Identifier(ident) = method else {
            return;
        };
        let method_name = bytes_to_str(ident.value);
        for class_name in classes {
            let Some(class) = (self.resolved_class_loader)(Fqn::new(&class_name)) else {
                continue;
            };
            let private_owner = crate::inheritance::private_member_owner(
                &class,
                crate::inheritance::AccessedMember::method(method_name, through_class),
                Some(self.current_class(range.0)),
                self.resolved_class_loader,
                self.ctx
                    .backend
                    .map(|backend| &backend.resolved_class_cache),
            )
            .and_then(|owner| owner.class_info);
            let owner = private_owner.or_else(|| self.merged(&class_name));
            if let Some(method) = owner
                .as_ref()
                .and_then(|owner| owner.get_method(method_name))
            {
                let throws = method.throws().to_vec();
                self.add_declared(range, &throws);
            }
        }
    }

    /// Add the exceptions the `/** @throws X */` annotations written inside
    /// the body name, at the annotation.
    fn inline_annotations(&mut self, body: mago_span::Span, trivia: &[Trivia<'_>]) {
        for comment in trivia {
            if comment.kind != TriviaKind::DocBlockComment
                || comment.span.start.offset <= body.start.offset
                || comment.span.end.offset >= body.end.offset
            {
                continue;
            }
            let Some(info) =
                crate::docblock::parser::parse_docblock_for_tags(bytes_to_str(comment.value))
            else {
                continue;
            };
            let offset = comment.span.start.offset;
            let end = comment.span.end.offset;
            for tag in info.tags_by_kind(crate::docblock::TagKind::Throws) {
                let Some(name) = tag.description.split_whitespace().next() else {
                    continue;
                };
                if name.starts_with('$') {
                    continue;
                }
                let exception = self.written_class(name, offset);
                self.sites.push(UncaughtThrow {
                    start: offset,
                    end,
                    exception,
                });
            }
        }
    }

    /// Whether a `catch` of `catch_fqn` takes `thrown`.
    fn catches(&self, catch_fqn: &str, thrown: &str) -> bool {
        if catch_fqn.eq_ignore_ascii_case(thrown) || catch_fqn.eq_ignore_ascii_case("Throwable") {
            return true;
        }
        match (self.resolved_class_loader)(Fqn::new(thrown)) {
            Some(thrown_class) => crate::class_lookup::is_subtype_of(
                &thrown_class,
                catch_fqn,
                self.resolved_class_loader,
            ),
            // Nothing is known about an exception class that cannot be
            // loaded, so a catch of the broadest classes is taken to cover
            // it.
            None => catch_fqn.eq_ignore_ascii_case("Exception"),
        }
    }

    /// The throw sites no enclosing `try` catches, in source order.
    fn uncaught(mut self) -> Vec<UncaughtThrow> {
        self.sites.sort_by_key(|site| site.start);
        let sites = std::mem::take(&mut self.sites);
        sites
            .into_iter()
            .filter(|site| {
                !self.tries.iter().any(|region| {
                    region.block.0 < site.start
                        && site.start < region.block.1
                        && region
                            .catches
                            .iter()
                            .any(|caught| self.catches(caught, &site.exception))
                })
            })
            .collect()
    }
}

impl<'ast, 'arena> ThrowSiteSink<'ast, 'arena> for Analysis<'_, '_> {
    fn function_call(&mut self, call: &'ast FunctionCall<'arena>) {
        let Expression::Identifier(ident) = call.function else {
            return;
        };
        let span = call.span();
        if let Some(function_loader) = self.ctx.function_loader
            && let Some(function) = function_loader(bytes_to_str(ident.value()), span.start.offset)
        {
            let range = (span.start.offset, span.end.offset);
            self.add_declared(range, &function.throws);
            if !crate::type_engine::type_ops::call_site_returns::has_call_site_throws(&function) {
                return;
            }
            let var_ctx = self.var_ctx(span.start.offset);
            let rctx = var_ctx.as_resolution_ctx();
            let resolve = |text: &str| crate::Backend::resolve_arg_text_to_type(text, &rctx);
            if let Some(thrown) = crate::type_engine::type_ops::call_site_returns::call_site_throws(
                &function,
                &call.argument_list,
                self.content,
                Some(&resolve),
            ) {
                self.add_declared(range, &[thrown]);
            }
        }
    }

    fn method_call(
        &mut self,
        object: &'ast Expression<'arena>,
        method: &'ast ClassLikeMemberSelector<'arena>,
    ) {
        let classes = self.classes_of(object);
        let range = (object.span().start.offset, method.span().end.offset);
        self.add_method(range, classes, method, false);
    }

    fn static_method_call(&mut self, call: &'ast StaticMethodCall<'arena>) {
        let span = call.span();
        let offset = span.start.offset;
        let classes = match self.class_named(call.class, offset) {
            Some(class) => vec![class],
            None => self.classes_of(call.class),
        };
        self.add_method((offset, span.end.offset), classes, &call.method, true);
    }

    fn instantiation(&mut self, new: &'ast Instantiation<'arena>) {
        let span = new.span();
        let offset = span.start.offset;
        if let Some(class) = self.class_named(new.class, offset)
            && let Some(merged) = self.merged(&class)
            && let Some(constructor) = merged.get_method("__construct")
        {
            let throws = constructor.throws().to_vec();
            self.add_declared((offset, span.end.offset), &throws);
        }
    }

    fn throw(&mut self, throw: &'ast Throw<'arena>) {
        let span = throw.span();
        let offset = span.start.offset;
        let classes = match throw.exception {
            Expression::Instantiation(new) => {
                self.class_named(new.class, offset).into_iter().collect()
            }
            thrown => self.classes_of(thrown),
        };
        for exception in classes {
            self.sites.push(UncaughtThrow {
                start: offset,
                end: span.end.offset,
                exception,
            });
        }
    }

    // Anything at all is not something a `@throws` tag can name.
    fn any_exception(&mut self) {}

    fn try_statement(&mut self, try_statement: &'ast Try<'arena>) {
        let block = try_statement.block.span();
        let catches = try_statement
            .catch_clauses
            .iter()
            .flat_map(|clause| {
                let offset = clause.span().start.offset;
                crate::parser::extract_hint_type(&clause.hint)
                    .union_members()
                    .into_iter()
                    .filter_map(|member| match member.kind() {
                        crate::php_type::TypeKind::Named(name) => {
                            Some(self.written_class(name, offset))
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        self.tries.push(TryRegion {
            block: (block.start.offset, block.end.offset),
            catches,
        });
    }
}
