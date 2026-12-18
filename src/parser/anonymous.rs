//! Extraction of anonymous classes (`new class { ... }`).
//!
//! Anonymous classes are given synthetic names of the form
//! `__anonymous@<offset>` so that
//! [`find_class_at_offset`](crate::class_lookup::find_class_at_offset) can resolve
//! `$this` inside their bodies. This module walks statement and expression
//! trees looking for `Expression::AnonymousClass` nodes, recursing into
//! method bodies (including nested anonymous classes) along the way.

use mago_syntax::cst::*;
use mago_syntax::walker::Walker;

use crate::Backend;
use crate::types::ClassInfo;

use super::DocblockCtx;

/// Walker that appends a [`ClassInfo`] for every `new class { … }`
/// expression it encounters. The generated traversal reaches anonymous
/// classes at any depth (control flow, closures, arguments, array
/// elements, property defaults, string interpolations); nested anonymous
/// classes are found because the default `walk_anonymous_class` continues
/// into the class body after the hook fires.
struct AnonymousClassWalker<'a, 'd> {
    doc_ctx: Option<&'d DocblockCtx<'a>>,
}

impl<'a, 'd> Walker<'a, 'a, Vec<ClassInfo>> for AnonymousClassWalker<'a, 'd> {
    crate::ast_walk::iterative_binary_walk!('a, 'a, Vec<ClassInfo>);

    fn walk_in_anonymous_class(&self, node: &'a AnonymousClass<'a>, classes: &mut Vec<ClassInfo>) {
        classes.push(super::classes::extract_anonymous_class(node, self.doc_ctx));
    }
}

impl Backend {
    /// Walk a statement subtree, appending a [`ClassInfo`] for every
    /// anonymous class found anywhere within it.
    pub(crate) fn find_anonymous_classes_in_statement<'a>(
        statement: &'a Statement<'a>,
        classes: &mut Vec<ClassInfo>,
        doc_ctx: Option<&DocblockCtx<'a>>,
    ) {
        AnonymousClassWalker { doc_ctx }.walk_statement(statement, classes);
    }

    /// Walk class-like members, appending a [`ClassInfo`] for every
    /// anonymous class found in method bodies, property defaults, constant
    /// values, and property hook bodies.
    pub(super) fn find_anonymous_classes_in_members<'a>(
        members: impl Iterator<Item = &'a ClassLikeMember<'a>>,
        classes: &mut Vec<ClassInfo>,
        doc_ctx: Option<&DocblockCtx<'a>>,
    ) {
        let walker = AnonymousClassWalker { doc_ctx };
        for member in members {
            walker.walk_class_like_member(member, classes);
        }
    }
}
