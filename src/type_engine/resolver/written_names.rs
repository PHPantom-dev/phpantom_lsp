//! How a class name written in a file reads where a resolution stands.

use std::sync::Arc;

use mago_syntax::cst::Expression;

use crate::atom::{atom, bytes_to_str};
use crate::class_lookup::{Fqn, ResolvedClassLoader, SourceClassLoader};
use crate::php_type::PhpType;
use crate::types::ClassInfo;

use super::SourceImports;

/// What a class name written in a file is read against: the class the code
/// is in, the namespace and `use` imports in force, the file's own classes,
/// and the loaders for names as written and for the names they resolve to.
///
/// Every resolution context carries these and hands out a copy through
/// its `written_names()`, so the rule lives here once.
///
/// The narrowing extractors resolve the class an `instanceof`, `is_a()` or
/// `::class` comparison names as they read it, through
/// [`Self::class_type`], so everything that carries a check onward (the
/// narrowing itself, the exclusions a branch records, a boolean standing
/// for the check) holds the class rather than its spelling, and never sends
/// a resolved name through the imports a second time.
#[derive(Clone, Copy)]
pub(in crate::type_engine) struct WrittenNames<'a> {
    current_class: Option<&'a ClassInfo>,
    /// The server state, which knows the classes using a trait that
    /// `self`, `static` and `parent` in its body name.
    backend: Option<&'a crate::Backend>,
    /// The namespace a relative name is read in: the current class's, or
    /// outside a class the one in force at the cursor.
    namespace: Option<&'a str>,
    imports: SourceImports<'a>,
    all_classes: &'a [Arc<ClassInfo>],
    content: &'a str,
    cursor_offset: u32,
    source_class_loader: &'a SourceClassLoader<'a>,
    class_loader: &'a ResolvedClassLoader<'a>,
}

impl<'a> WrittenNames<'a> {
    /// Names written at `cursor_offset` of `file`, inside `current_class`
    /// when there is one.
    pub(in crate::type_engine) fn new(
        file: &super::FileCtx<'a>,
        current_class: Option<&'a ClassInfo>,
        cursor_offset: u32,
    ) -> Self {
        let namespace = match current_class {
            Some(cls) => cls.file_namespace.as_deref(),
            None => crate::parser::namespace_at_offset(file.content, cursor_offset as usize),
        };
        Self {
            current_class,
            backend: file.backend,
            namespace,
            imports: file.source_imports,
            all_classes: file.all_classes,
            content: file.content,
            cursor_offset,
            source_class_loader: file.source_class_loader,
            class_loader: file.class_loader,
        }
    }

    /// Names left as written, for a caller with no file to read them in.
    #[cfg(test)]
    pub(in crate::type_engine) fn verbatim() -> WrittenNames<'static> {
        fn no_class(_: &str) -> Option<Arc<ClassInfo>> {
            None
        }
        fn no_resolved_class(_: Fqn<'_>) -> Option<Arc<ClassInfo>> {
            None
        }
        WrittenNames {
            current_class: None,
            backend: None,
            namespace: None,
            imports: None,
            all_classes: &[],
            content: "",
            cursor_offset: 0,
            source_class_loader: &no_class,
            class_loader: &no_resolved_class,
        }
    }

    /// Qualify the class names of a type written in this file (a docblock
    /// read inside a body); see
    /// [`resolve_source_php_type_names`](crate::names::resolve_source_php_type_names).
    pub(in crate::type_engine) fn resolve_type(&self, ty: &PhpType) -> PhpType {
        let resolved = crate::names::resolve_source_php_type_names(
            ty,
            self.namespace,
            self.imports,
            self.content,
            crate::names::written_name_region(self.content, self.current_class, self.cursor_offset),
            self.all_classes,
            self.source_class_loader,
        );
        self.finish_type(resolved)
    }

    /// [`Self::resolve_type`] for a type that may name the type aliases of
    /// `owning_class_name` (a `@var` or `@param` tag inside its body), with
    /// those aliases expanded.
    ///
    /// The names are qualified before the aliases are expanded, and the
    /// alias names are left as written for the expansion to find. An alias
    /// body is already qualified where its class declares it, so reading it
    /// again here would put this namespace in front of it a second time.
    pub(in crate::type_engine) fn resolve_type_expanding_aliases(
        &self,
        ty: &PhpType,
        owning_class_name: &str,
    ) -> PhpType {
        use crate::type_engine::type_ops::aliases;
        let region =
            crate::names::written_name_region(self.content, self.current_class, self.cursor_offset);
        let qualified = ty.resolve_names(&|name| {
            if aliases::names_type_alias(name, owning_class_name, self.all_classes) {
                return name.to_string();
            }
            crate::names::resolve_source_type_name(
                name,
                self.namespace,
                self.imports,
                self.content,
                region,
                self.all_classes,
                self.source_class_loader,
            )
        });
        let expanded = aliases::expand_nested_type_aliases(
            &qualified,
            owning_class_name,
            self.all_classes,
            self.class_loader,
        )
        .unwrap_or(qualified);
        self.finish_type(expanded)
    }

    fn finish_type(&self, resolved: PhpType) -> PhpType {
        let resolved = self.read_in_trait_host(&resolved).unwrap_or(resolved);
        crate::names::fill_generic_type_defaults(&resolved, self.class_loader)
    }

    /// Qualify the class names of a native type hint written in this file;
    /// see [`resolve_code_php_type_names`](crate::names::resolve_code_php_type_names).
    pub(in crate::type_engine) fn resolve_hint(&self, ty: &PhpType) -> PhpType {
        let resolved = crate::names::resolve_code_php_type_names(
            ty,
            self.namespace,
            self.imports,
            self.all_classes,
            self.source_class_loader,
        );
        let resolved = self.read_in_trait_host(&resolved).unwrap_or(resolved);
        crate::names::fill_generic_type_defaults(&resolved, self.class_loader)
    }

    /// Resolve a class name written in this file to its FQN; see
    /// [`resolve_code_class_name`](crate::names::resolve_code_class_name).
    /// `self`, `static` and `parent` name the class the code is in, or
    /// inside a trait the class using it.
    pub(in crate::type_engine) fn resolve_class(&self, name: &str) -> String {
        if let Some(fqn) = self.resolve_keyword(name) {
            return fqn;
        }
        crate::names::resolve_code_class_name(
            name,
            self.namespace,
            self.imports,
            self.all_classes,
            self.source_class_loader,
        )
    }

    /// `ty`, already qualified, as the class using the trait the code is in
    /// reads it: the `self`, `static`, `$this` and `parent` it spells name
    /// that class and its parent, and the trait's `@template` parameters
    /// are what the class's `@use` binds them to.  `None` when there is
    /// nothing to replace: outside a trait, or with no single class for a
    /// keyword to name, in which case the trait itself answers for its
    /// users.
    pub(in crate::type_engine) fn read_in_trait_host(&self, ty: &PhpType) -> Option<PhpType> {
        let cc = self
            .current_class
            .filter(|cc| cc.kind == crate::types::ClassLikeKind::Trait)?;
        let has_self = ty.contains_self_ref();
        let has_parent = ty.contains_bare_parent();
        if !has_self && !has_parent && cc.template_params.is_empty() {
            return None;
        }
        let host = (has_self || !cc.template_params.is_empty())
            .then(|| {
                crate::type_engine::trait_context::trait_sole_host(
                    cc,
                    self.all_classes,
                    self.class_loader,
                    self.backend,
                )
            })
            .flatten();
        let mut replaced: Option<PhpType> = None;
        if let Some(host) = &host
            && !cc.template_params.is_empty()
        {
            let subs =
                crate::inheritance::traits::build_trait_substitution_map(cc, &host.use_generics);
            if !subs.is_empty() {
                replaced = Some(ty.substitute(&subs));
            }
        }
        let current = replaced.as_ref().unwrap_or(ty);
        let parent = has_parent.then(|| self.resolve_keyword("parent")).flatten();
        match (host.filter(|_| has_self), parent) {
            (Some(host), parent) => {
                Some(current.resolve_self_refs_bounded(&host.fqn(), parent.as_deref()))
            }
            (None, Some(parent)) => Some(current.replace_bare_parent(&parent)),
            (None, None) => replaced,
        }
    }

    fn resolve_keyword(&self, name: &str) -> Option<String> {
        crate::type_engine::trait_context::resolve_class_keyword_in(
            name,
            self.current_class,
            self.all_classes,
            self.class_loader,
            self.backend,
        )
    }

    /// The class a narrowing check names, or `name` itself when it is
    /// `self`/`static`/`parent` (which the enclosing class answers).
    ///
    /// A class named in code (`instanceof Foo`, `Foo::class`) never falls
    /// back to a global class: an unimported `Foo` inside `namespace App`
    /// is `App\Foo` even when only a global `Foo` exists.
    pub(in crate::type_engine) fn class_type(&self, name: &str) -> PhpType {
        if crate::class_lookup::is_class_keyword(name) {
            return PhpType::named(atom(name));
        }
        PhpType::named(atom(&self.resolve_class(name)))
    }

    /// The FQN of the class a static receiver expression (`self`,
    /// `static`, `parent`, or a class identifier, as in `X::foo()`,
    /// `X::class` or `instanceof X`) names, reading `self`, `static` and
    /// `parent` against the enclosing class.
    pub(in crate::type_engine) fn static_receiver_class_name(
        &self,
        class_expr: &Expression<'_>,
    ) -> Option<String> {
        match class_expr {
            Expression::Self_(_) | Expression::Static(_) => self.resolve_keyword("self"),
            Expression::Identifier(ident) => Some(self.resolve_class(bytes_to_str(ident.value()))),
            Expression::Parent(_) => self.resolve_keyword("parent"),
            Expression::Parenthesized(inner) => self.static_receiver_class_name(inner.expression),
            _ => None,
        }
    }

    /// The class [`Self::static_receiver_class_name`] names, loaded by
    /// its FQN.
    pub(in crate::type_engine) fn static_receiver_class(
        &self,
        class_expr: &Expression<'_>,
    ) -> Option<Arc<ClassInfo>> {
        (self.class_loader)(Fqn::new(&self.static_receiver_class_name(class_expr)?))
    }
}
