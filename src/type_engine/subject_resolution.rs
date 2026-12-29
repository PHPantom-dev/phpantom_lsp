//! The type of a subject a feature already holds as text.
//!
//! The last step after [`subject_extraction`](super::subject_extraction)
//! finds a subject's text and [`subject_expr`](super::subject_expr) parses
//! it.  The class keywords (`self`, `static`, `parent`, `$this`) and a bare
//! class name on static access are answered here from the enclosing class
//! and the imports; a variable goes to the forward walker and anything else
//! to the shared chain resolver, so this adds no resolution of its own.
//!
//! Consumers: deprecated diagnostics, find-references, code actions.

use std::collections::HashMap;
use std::sync::Arc;

use crate::atom::{Atom, atom};
use crate::class_lookup::{Fqn, ResolvedClassLoader, find_class_at_offset};
use crate::names::resolve_to_fqn;
use crate::php_type::PhpType;
use crate::type_engine::resolver::{FileCtx, Loaders};
use crate::type_engine::subject_expr::SubjectExpr;
use crate::type_engine::variable::closure_resolution::{
    find_closure_scope_types, find_closure_this_types,
};
use crate::type_engine::variable::resolution::VarQuery;
use crate::types::{ANONYMOUS_CLASS_PREFIX, AccessKind, ClassInfo, ResolvedType};

/// Context for resolving a subject expression to its type.
pub(crate) struct SubjectResolutionCtx<'a> {
    /// All classes defined in the current file.
    pub local_classes: &'a [Arc<ClassInfo>],
    /// Use-statement map (short name → FQN).
    pub use_map: &'a HashMap<String, String>,
    /// File namespace (if any).
    pub namespace: &'a Option<String>,
    /// File content.
    pub content: &'a str,
    /// Class loader for already-resolved names.
    pub class_loader: &'a ResolvedClassLoader<'a>,
    /// See [`FileCtx::source_class_loader`](crate::type_engine::resolver::FileCtx::source_class_loader).
    pub source_class_loader: &'a dyn Fn(&str) -> Option<Arc<ClassInfo>>,
    /// Server state for project-wide answers.  See
    /// [`FileCtx::backend`](crate::type_engine::resolver::FileCtx::backend).
    pub backend: Option<&'a crate::Backend>,
    /// Function loader (for variable resolution via the forward walker).
    pub function_loader: &'a dyn Fn(&str, u32) -> Option<crate::types::FunctionInfo>,
}

impl<'a> SubjectResolutionCtx<'a> {
    /// The file the subject is read in, as the type engine takes it.
    fn file(&self) -> FileCtx<'a> {
        FileCtx::new(
            self.content,
            self.local_classes,
            self.class_loader,
            self.source_class_loader,
        )
        .with_imports(Some(self.use_map))
        .with_backend(self.backend)
    }
}

/// Resolve a subject string to a [`PhpType`].
///
/// Handles `$this`, `self`, `static`, `parent`, bare class names (for
/// static access), and `$variable` (delegates to the forward walker).
pub(crate) fn resolve_subject_type(
    subject_text: &str,
    is_static: bool,
    access_offset: u32,
    ctx: &SubjectResolutionCtx<'_>,
) -> Option<PhpType> {
    let trimmed = subject_text.trim();

    // A call can bind the closure around the access to another object and
    // class, which the keywords then name.
    if matches!(trimmed, "$this" | "self" | "static" | "parent")
        && let Some(bound) = bound_keyword_type(trimmed, access_offset, ctx)
    {
        return Some(bound);
    }

    match trimmed {
        "self" => {
            let fqn = find_enclosing_class_fqn(ctx.local_classes, access_offset)?;
            Some(PhpType::named(fqn))
        }
        "static" => {
            let fqn = find_enclosing_class_fqn(ctx.local_classes, access_offset)?;
            Some(PhpType::static_type(fqn))
        }
        // Unlike the class keywords, `$this` outside a class does not fall
        // back to some class the file declares: a template types it with a
        // `@var` tag and a bound closure through its binding, both of which
        // the forward walker reads like any other variable's.
        "$this" => match find_class_at_offset(ctx.local_classes, access_offset) {
            Some(cls) => Some(PhpType::this_type(cls.fqn())),
            None => crate::type_engine::variable::resolution::resolve_variable_php_type(VarQuery {
                loaders: Loaders::with_function(Some(ctx.function_loader)),
                ..VarQuery::new(trimmed, ctx.file(), None, access_offset)
            }),
        },
        "parent" => {
            let cls = find_class_at_offset(ctx.local_classes, access_offset)?;
            let parent = cls.parent_class.as_ref()?;
            Some(PhpType::named(*parent))
        }
        _ if is_static && !trimmed.starts_with(['$', '(']) => {
            let fqn = resolve_to_fqn(trimmed, ctx.use_map, ctx.namespace);
            // PHP class names are case-insensitive, so `WIDGET::$x` may be
            // spelled differently from the `Widget` it names.  The type
            // carries the declared spelling, which is what every consumer
            // compares against; the written one only stands in when the
            // class does not load.
            let name = match (ctx.class_loader)(Fqn::new(&fqn)) {
                Some(class) => class.fqn(),
                None => atom(&fqn),
            };
            Some(PhpType::named(name))
        }
        _ => {
            let expr = SubjectExpr::parse(trimmed);
            if matches!(expr, SubjectExpr::Variable(_)) {
                // A bare variable resolves through the forward walker,
                // which is position-accurate (reassignment, narrowing).
                let current_class = find_class_at_offset(ctx.local_classes, access_offset);
                return crate::type_engine::variable::resolution::resolve_variable_php_type(
                    VarQuery {
                        loaders: Loaders::with_function(Some(ctx.function_loader)),
                        ..VarQuery::new(trimmed, ctx.file(), current_class, access_offset)
                    },
                );
            }

            // Everything else — property chains (`$this->context`), method
            // calls, static accesses, and combinations thereof — goes
            // through the shared chain resolver, the same path completion
            // and hover use.
            let current_class = find_class_at_offset(ctx.local_classes, access_offset);
            let rctx = crate::type_engine::resolver::ResolutionCtx {
                resolved_class_cache: ctx.backend.map(|b| &b.resolved_class_cache),
                function_loader: Some(ctx.function_loader),
                ..crate::type_engine::resolver::ResolutionCtx::new(
                    ctx.file(),
                    current_class,
                    access_offset,
                )
            };
            let access_kind = AccessKind::of_member_access(is_static);
            let resolved = crate::type_engine::resolver::resolve_target_classes_expr(
                &expr,
                access_kind,
                &rctx,
            );
            if resolved.is_empty() {
                return None;
            }
            Some(ResolvedType::types_joined(&resolved))
        }
    }
}

/// What the class keyword `keyword` names in the closure around
/// `access_offset`, when a call binds that closure.
fn bound_keyword_type(
    keyword: &str,
    access_offset: u32,
    ctx: &SubjectResolutionCtx<'_>,
) -> Option<PhpType> {
    let rctx = crate::type_engine::resolver::ResolutionCtx {
        resolved_class_cache: ctx.backend.map(|b| &b.resolved_class_cache),
        function_loader: Some(ctx.function_loader),
        ..crate::type_engine::resolver::ResolutionCtx::new(
            ctx.file(),
            find_class_at_offset(ctx.local_classes, access_offset),
            access_offset,
        )
    };
    let bound = if keyword == "$this" {
        find_closure_this_types(&rctx)
    } else {
        find_closure_scope_types(&rctx)
    }?;
    if keyword == "parent" {
        let parents: Vec<PhpType> = bound
            .iter()
            .filter_map(|rt| rt.class_info.as_ref()?.parent_class)
            .map(PhpType::named)
            .collect();
        return (!parents.is_empty()).then(|| PhpType::union(parents));
    }
    (!bound.is_empty()).then(|| ResolvedType::types_joined(&bound))
}

/// Find the FQN of the innermost class enclosing `offset`, anonymous ones
/// included, else the file's first named class.
fn find_enclosing_class_fqn(local_classes: &[Arc<ClassInfo>], offset: u32) -> Option<Atom> {
    let cls = find_class_at_offset(local_classes, offset).or_else(|| {
        local_classes
            .iter()
            .map(Arc::as_ref)
            .find(|c| !c.name.starts_with(ANONYMOUS_CLASS_PREFIX))
    })?;

    Some(cls.fqn())
}
