//! Which classes a member reference search is about.
//!
//! A member search is scoped to the class hierarchy that declares the
//! member, so an access on an unrelated class that merely shares the name
//! is excluded.  This module works that hierarchy out: from a receiver or
//! a declaration, through ancestors and descendants, Laravel macros, and
//! the Model/Builder bridging that Eloquent's magic requires.

use super::*;

use std::collections::HashMap;

use crate::atom::Atom;
use crate::class_lookup::{Fqn, ResolvedClassLoader, find_class_at_offset};
use crate::inheritance::AccessedMember;
use crate::inheritance::ancestry::{ancestors, find_declaring_ancestor, find_declaring_trait};
use crate::laravel::{contract_concrete_mixin, custom_builder_fqn};
use crate::names::resolve_to_fqn;
use crate::symbol_map::{DocblockMemberRef, SymbolKind, SymbolSpan};
use crate::types::{ClassInfo, ClassLikeKind, MethodInfo, Visibility};

/// The class a member declared at `offset` belongs to.
///
/// The offset of a declaration in a class body is inside the class; the
/// offset of one a class docblock documents (`@method`, `@property`) is
/// before the class's opening brace, so the nearest class whose body
/// starts past the offset is the one whose docblock holds it.
pub(crate) fn enclosing_class_for_member(
    classes: &[Arc<ClassInfo>],
    offset: u32,
) -> Option<&ClassInfo> {
    find_class_at_offset(classes, offset).or_else(|| {
        classes
            .iter()
            .map(|c| c.as_ref())
            .filter(|c| c.keyword_offset > 0 && offset < c.start_offset)
            .min_by_key(|c| c.start_offset)
    })
}

/// The classes a member search counts as carrying the member it searches for.
///
/// A scope built from the classes that *declare* the member also has to cover
/// everything that inherits the declaration, and the reverse-inheritance
/// index answers that in one pass.  What the index cannot answer is a class
/// nothing has parsed yet: a package class is parsed the first time something
/// needs it, so an implementor sitting in a dependency has no edge in the
/// index until then, and every access on it would be judged to be on an
/// unrelated class.  A receiver the index did not account for is therefore
/// settled by walking up from the receiver's own class instead, which loads
/// what that walk needs.  Without it the same search answers differently
/// depending on what the session parsed before it.
#[derive(Clone)]
pub(crate) struct MemberScope(Arc<MemberScopeInner>);

struct MemberScopeInner {
    /// The declaring classes plus every descendant the reverse-inheritance
    /// index knew about when the scope was built.
    indexed: HashSet<String>,
    /// The declaring classes, empty for a scope that is exactly `indexed`.
    roots: HashSet<String>,
    /// The traits that declare the member privately, which only the classes
    /// using them carry on.
    private_traits: Option<PrivateTraits>,
    /// The searched member, `None` for a scope built without one.
    member: Option<SearchedMember>,
    /// What the upward walk has already settled, so a receiver that recurs
    /// across the thousands of files a search scans is walked once.
    walked: parking_lot::RwLock<HashMap<String, bool>>,
}

/// The name and kind of the member a scope is about.
#[derive(Clone, Copy)]
struct SearchedMember {
    name: Atom,
    kind: MemberRefKind,
}

impl SearchedMember {
    fn declared_by(&self, class: &ClassInfo) -> bool {
        declared_visibility(class, &self.name, self.kind).is_some()
    }
}

/// Traits that declare the searched member as private.
///
/// PHP copies a trait's private member into the class using the trait, so
/// that class has it as its own.  A subclass that declares the name, or gets
/// it from a trait of its own, has a different member.
struct PrivateTraits {
    traits: HashSet<String>,
    member: SearchedMember,
}

impl PrivateTraits {
    /// Whether `fqn` is one of the traits, or takes the member from one.
    fn reach(&self, backend: &Backend, fqn: &str) -> bool {
        let class_loader = |name: Fqn<'_>| -> Option<Arc<ClassInfo>> {
            backend.find_or_load_receiver_class(&name)
        };
        let Some(class) = class_loader(Fqn::new(fqn)) else {
            return false;
        };
        let is_source = |c: &ClassInfo| self.traits.contains(&normalize_fqn(&c.fqn()));
        let declares = |c: &ClassInfo| self.member.declared_by(c);
        // The nearest class with the member decides: `Some(true)` when it is
        // the one from these traits.
        let settles = |c: &ClassInfo| {
            let holds = |test: &dyn Fn(&ClassInfo) -> bool| {
                test(c) || find_declaring_trait(&c.used_traits, &class_loader, test).is_some()
            };
            if holds(&is_source) {
                Some(true)
            } else {
                holds(&declares).then_some(false)
            }
        };
        settles(&class)
            .or_else(|| ancestors(&class, &class_loader).find_map(|(_, parent)| settles(&parent)))
            .unwrap_or(false)
    }
}

/// The visibility `class` itself declares the member with, `None` when it
/// does not declare it.
///
/// Where several members answer to the name (a tag documenting a private
/// property that `__get()` hands out, or a search that does not know the
/// kind), it is private only when all of them are.
fn declared_visibility(class: &ClassInfo, name: &str, kind: MemberRefKind) -> Option<Visibility> {
    let name = name.strip_prefix('$').unwrap_or(name);
    let methods = class
        .methods
        .iter()
        .filter(|m| kind.admits(MemberRefKind::Method) && m.name.eq_ignore_ascii_case(name))
        .map(|m| m.visibility);
    let properties = class
        .properties
        .iter()
        .filter(|p| {
            kind.admits(MemberRefKind::Property)
                && p.name.strip_prefix('$').unwrap_or(&p.name) == name
        })
        .map(|p| p.visibility);
    let constants = class
        .constants
        .iter()
        .filter(|c| kind.admits(MemberRefKind::Constant) && c.name == name)
        .map(|c| c.visibility);
    let documented = documents_member(class, name, kind).then_some(Visibility::Public);
    methods
        .chain(properties)
        .chain(constants)
        .chain(documented)
        .reduce(|found, next| {
            if found == Visibility::Private {
                next
            } else {
                found
            }
        })
}

/// The name of the class `written` names in an inheritance clause: its own
/// where the clause names it by an alias, and `written` otherwise.
fn declared_fqn(written: &str, class_loader: &ResolvedClassLoader<'_>) -> String {
    let written = normalize_fqn(written);
    match class_loader(Fqn::new(&written)) {
        Some(class) if !class.fqn().eq_ignore_ascii_case(&written) => normalize_fqn(&class.fqn()),
        _ => written,
    }
}

/// Whether a `@property` or `@method` tag of `class` names the member.
fn documents_member(class: &ClassInfo, name: &str, kind: MemberRefKind) -> bool {
    let name = name.strip_prefix('$').unwrap_or(name);
    class.doc_members.as_ref().is_some_and(|tags| {
        (kind.admits(MemberRefKind::Property)
            && tags
                .properties
                .iter()
                .any(|p| p.name.strip_prefix('$').unwrap_or(&p.name) == name))
            || (kind.admits(MemberRefKind::Method)
                && tags
                    .methods
                    .iter()
                    .any(|m| m.name.eq_ignore_ascii_case(name)))
    })
}

impl MemberScope {
    #[cfg(any(test, feature = "laravel", feature = "magento"))]
    /// A scope that is exactly `fqns`, with no walk behind it.
    pub(crate) fn exact(fqns: HashSet<String>) -> Self {
        Self(Arc::new(MemberScopeInner {
            indexed: fqns,
            roots: HashSet::new(),
            private_traits: None,
            member: None,
            walked: parking_lot::RwLock::new(HashMap::new()),
        }))
    }

    /// The classes that inherit the member from `roots`, with the walk that
    /// reaches the ones the index has no edge for.
    pub(crate) fn descendants_of(roots: HashSet<String>, indexed: HashSet<String>) -> Self {
        Self(Arc::new(MemberScopeInner {
            indexed,
            roots,
            private_traits: None,
            member: None,
            walked: parking_lot::RwLock::new(HashMap::new()),
        }))
    }

    /// The classes the scope holds without walking: what a caller that needs
    /// to enumerate the scope rather than test one class against it gets.
    pub(crate) fn indexed(&self) -> &HashSet<String> {
        &self.0.indexed
    }

    /// Whether a receiver resolved to `fqn` carries the searched member.
    pub(crate) fn contains(&self, backend: &Backend, fqn: &str) -> bool {
        let fqn = strip_fqn_prefix(fqn);
        if self.0.indexed.contains(fqn) {
            return true;
        }
        if self.0.roots.is_empty() && self.0.private_traits.is_none() {
            return false;
        }
        if let Some(&walked) = self.0.walked.read().get(fqn) {
            return walked;
        }
        let inherits = (!self.0.roots.is_empty() && backend.inherits_from_any(fqn, &self.0.roots))
            || self
                .0
                .private_traits
                .as_ref()
                .is_some_and(|private| private.reach(backend, fqn))
            || self.reaches_through_concrete(backend, fqn);
        self.0.walked.write().insert(fqn.to_string(), inherits);
        inherits
    }

    /// Whether `fqn` is a Laravel contract that has the member only through
    /// the framework's concrete class (see [`contract_concrete_mixin`]).
    ///
    /// Asked of the receiver itself and never of its ancestors, since a class
    /// implementing the contract does not get the concrete's members.
    fn reaches_through_concrete(&self, backend: &Backend, fqn: &str) -> bool {
        let Some(concrete) = contract_concrete_mixin(fqn) else {
            return false;
        };
        // A member the contract declares is the contract's own.
        if let Some(member) = &self.0.member {
            let class_loader = |name: Fqn<'_>| -> Option<Arc<ClassInfo>> {
                backend.find_or_load_receiver_class(&name)
            };
            let declares = |c: &ClassInfo| member.declared_by(c);
            if class_loader(Fqn::new(fqn)).is_some_and(|contract| {
                declares(&contract)
                    || find_declaring_ancestor(&contract, &class_loader, &declares).is_some()
            }) {
                return false;
            }
        }
        self.contains(backend, concrete)
    }
}

/// What [`Backend::method_rename_contract_conflict`] found the rename
/// would break.
pub(crate) struct ContractConflict {
    /// The class that would no longer implement the method.
    pub(crate) class: String,
    /// The declaration that requires it, as `Type::method()`.
    pub(crate) contract: String,
    /// Whether that declaration is in the project, where renaming it
    /// instead renames every implementation along with it.
    pub(crate) contract_renameable: bool,
}

/// The member a rename renames, as [`Backend::member_rename_target`]
/// finds it.
pub(crate) struct MemberRenameTarget {
    /// The member's current name, without a property's `$`.
    pub(crate) name: String,
    pub(crate) kind: MemberRefKind,
    /// The classes the rename reaches: the ones that declare the member
    /// and every class that inherits it from them.
    pub(crate) classes: Vec<String>,
}

/// The receiver of a `MemberAccess` span, as a member search resolves it.
pub(crate) struct AccessReceiver<'a> {
    pub(crate) subject_text: &'a str,
    pub(crate) is_static: bool,
    pub(crate) docblock_ref: DocblockMemberRef,
    /// The member the access names.
    pub(crate) member: AccessedMember<'a>,
}

/// The member a `MemberAccess` span names, as
/// [`Backend::resolve_member_access_scopes`] resolves it.
pub(super) struct AccessedMemberScopes {
    pub(super) kind: MemberRefKind,
    /// The hierarchy and the declaration scope, `None` when the subject
    /// cannot be resolved to at least one class.
    pub(super) scopes: Option<(MemberScope, MemberScope)>,
}

impl Backend {
    /// The classes the receiver of the `MemberAccess` `span` resolves to,
    /// and the kind of member the access names on them.  `None` when the
    /// span is no member access of `content`.
    pub(crate) fn resolve_access_receiver(
        &self,
        uri: &str,
        content: &str,
        span: &SymbolSpan,
    ) -> Option<(MemberRefKind, Vec<String>)> {
        let SymbolKind::MemberAccess {
            subject_text,
            member_name,
            is_static,
            is_method_call,
            docblock_ref,
            ..
        } = &span.kind
        else {
            return None;
        };
        let receiver = AccessReceiver {
            subject_text: subject_text.as_str(self.symbol_map_source(uri, content)?),
            is_static: *is_static,
            docblock_ref: *docblock_ref,
            member: AccessedMember::of(member_name, *is_method_call, *is_static),
        };
        let fqns =
            self.member_receiver_fqns(receiver, &self.file_context(uri), span.start, content);
        Some((self.access_kind_on_any(span, &fqns)?, fqns))
    }

    /// Resolve the class hierarchy for a `MemberAccess` subject.
    ///
    /// The scopes are `(hierarchy, declaration_scope)`.  `hierarchy` scopes
    /// member *access* sites (the seed FQNs' full ancestor/descendant/
    /// Laravel-builder closure); `declaration_scope` additionally narrows
    /// *declaration* sites to the classes that actually declare the member.
    /// The two coincide except for Laravel macros, where the macro's
    /// registered target is narrower than the full class hierarchy.
    ///
    /// `None` when the span is no member access of `content`.
    pub(super) fn resolve_member_access_scopes(
        &self,
        uri: &str,
        content: &str,
        span: &SymbolSpan,
        mode: ReferenceSearchMode,
    ) -> Option<AccessedMemberScopes> {
        let (kind, fqns) = self.resolve_access_receiver(uri, content, span)?;
        let SymbolKind::MemberAccess {
            member_name,
            is_static,
            docblock_ref,
            ..
        } = &span.kind
        else {
            return None;
        };
        // The `::` of `@see Order::total()` does not say that the member is
        // static.
        let static_ness: &[bool] = if docblock_ref.is_reference() {
            &[*is_static, !*is_static]
        } else {
            &[*is_static]
        };
        let scopes = (!fqns.is_empty())
            .then(|| self.accessed_member_scopes(&fqns, member_name, static_ness, kind, mode));
        Some(AccessedMemberScopes { kind, scopes })
    }

    /// The hierarchy and the declaration scope of the member of `kind` the
    /// classes `fqns` have under `member_name`, looked for with each
    /// static-ness in turn.
    fn accessed_member_scopes(
        &self,
        fqns: &[String],
        member_name: &str,
        static_ness: &[bool],
        kind: MemberRefKind,
        mode: ReferenceSearchMode,
    ) -> (MemberScope, MemberScope) {
        if let Some(macro_targets) = self.collect_macro_declaring_targets(fqns, member_name) {
            return (
                self.collect_hierarchy_for_fqns(&macro_targets),
                self.descendant_scope(macro_targets.iter().map(|fqn| normalize_fqn(fqn)).collect()),
            );
        }
        let member_scope = static_ness
            .iter()
            .find_map(|&is_static| {
                self.collect_member_receiver_scope(
                    fqns,
                    member_name,
                    is_static,
                    kind,
                    mode.include_declaring_interfaces(),
                )
            })
            .unwrap_or_else(|| self.undeclared_member_scope(fqns, member_name, kind));
        (member_scope.clone(), member_scope)
    }

    /// Resolve the class hierarchies for a `MemberDeclaration` at a given
    /// offset.
    ///
    /// Finds the enclosing class and builds the scopes from it.  Returns
    /// `(hierarchy, declaration_scope)`, as
    /// [`resolve_member_access_scopes`](Self::resolve_member_access_scopes)
    /// does: the hierarchy scopes access sites, and is the class's whole
    /// hierarchy when nothing in it is found to declare the member; the
    /// declaration scope is only the classes that do declare it, so it is
    /// `None` in that case.  `None` altogether when no class encloses the
    /// offset.
    pub(super) fn resolve_member_declaration_scopes(
        &self,
        uri: &str,
        offset: u32,
        member_name: &str,
        is_static: bool,
        kind: MemberRefKind,
        mode: ReferenceSearchMode,
    ) -> Option<(MemberScope, Option<MemberScope>)> {
        let classes: Vec<Arc<ClassInfo>> = self
            .symbols
            .uri_classes_index
            .read()
            .get(uri)
            .cloned()
            .unwrap_or_default();
        let fqn = enclosing_class_for_member(&classes, offset)?
            .fqn()
            .to_string();
        let declaration_scope = self.collect_member_receiver_scope(
            std::slice::from_ref(&fqn),
            member_name,
            is_static,
            kind,
            mode.include_declaring_interfaces(),
        );
        let hierarchy = declaration_scope
            .clone()
            .unwrap_or_else(|| self.undeclared_member_scope(&[fqn], member_name, kind));
        Some((hierarchy, declaration_scope))
    }

    /// A class that renaming the method under the cursor would leave
    /// without a method something outside the rename requires of it.
    ///
    /// A method rename reaches the declaring class and what inherits from
    /// it, but not the interfaces and abstract methods it fulfils, so that
    /// renaming one implementation leaves its siblings alone.  The edit is
    /// only valid PHP when every class it reaches still has the method
    /// under its old name wherever a contract outside the rename demands
    /// it, which a concrete parent or trait outside the rename can provide.
    pub(crate) fn method_rename_contract_conflict(
        &self,
        uri: &str,
        content: &str,
        span: &SymbolSpan,
    ) -> Option<ContractConflict> {
        let span_start = span.start;
        let (name, scope) = match &span.kind {
            SymbolKind::MemberDeclaration {
                name,
                is_static,
                is_method: true,
            } => {
                let is_method = self
                    .symbols
                    .uri_classes_index
                    .read()
                    .get(uri)?
                    .iter()
                    .flat_map(|c| c.methods.iter())
                    .any(|m| m.name_offset != 0 && m.name_offset == span_start);
                if !is_method {
                    return None;
                }
                let (_, scope) = self.resolve_member_declaration_scopes(
                    uri,
                    span_start,
                    name,
                    *is_static,
                    MemberRefKind::Method,
                    ReferenceSearchMode::Rename,
                )?;
                (name, scope?)
            }
            SymbolKind::MemberAccess { member_name, .. }
                if MemberRefKind::Method.admits_access(span) =>
            {
                let accessed = self.resolve_member_access_scopes(
                    uri,
                    content,
                    span,
                    ReferenceSearchMode::Rename,
                )?;
                if accessed.kind != MemberRefKind::Method {
                    return None;
                }
                (member_name, accessed.scopes?.1)
            }
            _ => return None,
        };

        let class_loader =
            |name: Fqn<'_>| -> Option<Arc<ClassInfo>> { self.find_or_load_receiver_class(&name) };
        let outside_method = |c: &ClassInfo, keep: &dyn Fn(&MethodInfo) -> bool| {
            !scope.indexed().contains(c.fqn().as_str())
                && c.methods
                    .iter()
                    .any(|m| m.name.eq_ignore_ascii_case(name) && keep(m))
        };
        // A private parent method is not inherited, so it fulfils nothing.
        let provided_outside = |c: &ClassInfo| {
            c.kind != ClassLikeKind::Interface
                && outside_method(c, &|m| {
                    !m.is_abstract && m.visibility != Visibility::Private
                })
        };
        let required_outside = |c: &ClassInfo| {
            outside_method(c, &|m| c.kind == ClassLikeKind::Interface || m.is_abstract)
        };

        // Only a class that can be instantiated has to implement anything.
        // An abstract class, interface or trait the rename reaches may keep
        // the requirement open, and the concrete classes below it are
        // checked on their own.  Sorted so that the class a refusal names
        // does not depend on hash order.
        let mut renamed: Vec<&String> = scope.indexed().iter().collect();
        renamed.sort();
        renamed.into_iter().find_map(|fqn| {
            let class = class_loader(Fqn::new(fqn))?;
            let concrete = match class.kind {
                ClassLikeKind::Class => !class.is_abstract,
                ClassLikeKind::Enum => true,
                ClassLikeKind::Interface | ClassLikeKind::Trait => false,
            };
            if !concrete {
                return None;
            }
            if find_declaring_ancestor(&class, &class_loader, &provided_outside).is_some() {
                return None;
            }
            let (_, contract) = find_declaring_ancestor(&class, &class_loader, &required_outside)?;
            let method = contract
                .methods
                .iter()
                .find(|m| m.name.eq_ignore_ascii_case(name))?;
            // A contract only the stubs or a dependency declare cannot be
            // renamed in its place.
            let contract_fqn = contract.fqn();
            let in_project = self
                .symbols
                .fqn_uri_index
                .read()
                .get(contract_fqn.as_str())
                .is_some_and(|contract_uri| {
                    contract_uri.starts_with("file://") && !self.is_library_uri(contract_uri)
                });
            Some(ContractConflict {
                class: class.fqn().to_string(),
                contract: format!("{contract_fqn}::{}()", method.name),
                contract_renameable: in_project,
            })
        })
    }

    /// The member a rename started on `span` renames, with
    /// the classes the rename reaches, or `None` when the span names no
    /// class member or its class cannot be found.
    ///
    /// A property declaration is a `Variable` span, and so is a promoted
    /// constructor parameter, which declares a property as well.
    pub(crate) fn member_rename_target(
        &self,
        uri: &str,
        content: &str,
        span: &SymbolSpan,
    ) -> Option<MemberRenameTarget> {
        let span_start = span.start;
        let (name, ref_kind, scope) = match &span.kind {
            SymbolKind::MemberDeclaration {
                name,
                is_static,
                is_method,
            } => {
                let ref_kind = MemberRefKind::of_declaration(*is_static, *is_method);
                (
                    name.to_string(),
                    ref_kind,
                    self.member_declaration_rename_scope(
                        uri, span_start, name, *is_static, ref_kind,
                    )?,
                )
            }
            SymbolKind::Variable { name } => {
                let classes = self.shared_classes_for_uri(uri)?;
                let property = classes
                    .iter()
                    .flat_map(|c| c.properties.iter())
                    .find(|p| p.name_offset != 0 && p.name_offset == span_start)?;
                (
                    name.to_string(),
                    MemberRefKind::Property,
                    self.member_declaration_rename_scope(
                        uri,
                        span_start,
                        name,
                        property.is_static,
                        MemberRefKind::Property,
                    )?,
                )
            }
            SymbolKind::MemberAccess { member_name, .. } => {
                let accessed = self.resolve_member_access_scopes(
                    uri,
                    content,
                    span,
                    ReferenceSearchMode::Rename,
                )?;
                (member_name.to_string(), accessed.kind, accessed.scopes?.1)
            }
            _ => return None,
        };
        let mut classes: Vec<String> = scope.indexed().iter().cloned().collect();
        classes.sort();
        Some(MemberRenameTarget {
            name,
            kind: ref_kind,
            classes,
        })
    }

    /// The classes a rename of the member declared at `offset` reaches.
    ///
    /// A constant that is not private has no declaring-class scope of its own
    /// (member scopes are built from methods and properties), so its rename
    /// reaches the declaring class and what inherits from it.
    fn member_declaration_rename_scope(
        &self,
        uri: &str,
        offset: u32,
        name: &str,
        is_static: bool,
        kind: MemberRefKind,
    ) -> Option<MemberScope> {
        let classes: Vec<Arc<ClassInfo>> = self
            .symbols
            .uri_classes_index
            .read()
            .get(uri)
            .cloned()
            .unwrap_or_default();
        let fqn = normalize_fqn(enclosing_class_for_member(&classes, offset)?.fqn().as_str());
        let declaration_scope = self.collect_member_receiver_scope(
            std::slice::from_ref(&fqn),
            name,
            is_static,
            kind,
            ReferenceSearchMode::Rename.include_declaring_interfaces(),
        );
        Some(declaration_scope.unwrap_or_else(|| self.descendant_scope(HashSet::from([fqn]))))
    }

    /// Resolve a member-access subject to the FQN(s) of its type(s), using
    /// the shared subject-resolution utility.  Falls back to a Laravel
    /// static-builder-entrypoint heuristic (e.g. `Model::where(...)`) when
    /// the general resolver returns nothing.
    pub(crate) fn resolve_subject_to_fqns(
        &self,
        subject_text: &str,
        is_static: bool,
        ctx: &crate::types::FileContext,
        access_offset: u32,
        content: &str,
    ) -> Vec<String> {
        match self.resolve_subject_type_at(subject_text, is_static, ctx, access_offset, content) {
            Some(php_type) => Self::class_names_to_fqns(php_type.top_level_class_names()),
            None => self.resolve_static_laravel_builder_subject_to_fqns(
                subject_text,
                ctx.use_map_at(access_offset),
                ctx.namespace_at(access_offset),
                &self.resolved_class_loader_with(&ctx.classes),
            ),
        }
    }

    /// The type a member-access subject resolves to, through the shared
    /// subject-resolution utility.
    pub(crate) fn resolve_subject_type_at(
        &self,
        subject_text: &str,
        is_static: bool,
        ctx: &crate::types::FileContext,
        access_offset: u32,
        content: &str,
    ) -> Option<crate::php_type::PhpType> {
        let use_map = ctx.use_map_at(access_offset);
        let namespace = ctx.namespace_at(access_offset);
        let class_loader = self.class_loader_with(&ctx.classes, use_map, namespace);
        let resolved_class_loader = self.resolved_class_loader_with(&ctx.classes);
        let function_loader = self.function_loader_with(
            ctx.resolved_names.as_deref(),
            use_map,
            &ctx.symbol_imports_at(access_offset).functions,
            namespace,
        );
        let resolution_ctx = crate::type_engine::subject_resolution::SubjectResolutionCtx {
            local_classes: &ctx.classes,
            use_map,
            namespace,
            content,
            class_loader: &resolved_class_loader,
            source_class_loader: &class_loader,
            backend: Some(self),
            function_loader: &function_loader,
        };
        crate::type_engine::subject_resolution::resolve_subject_type(
            subject_text,
            is_static,
            access_offset,
            &resolution_ctx,
        )
    }

    /// Normalize the class names a resolved type carries.  They are
    /// already FQNs, a bare one included (a global class), so they are
    /// not read through the file's imports again.
    pub(crate) fn class_names_to_fqns(names: Vec<String>) -> Vec<String> {
        names.iter().map(|n| normalize_fqn(n)).collect()
    }

    fn resolve_static_laravel_builder_subject_to_fqns(
        &self,
        subject_text: &str,
        use_map: &HashMap<String, String>,
        namespace: &Option<String>,
        class_loader: &ResolvedClassLoader<'_>,
    ) -> Vec<String> {
        let expr = crate::type_engine::subject_expr::SubjectExpr::parse(subject_text);
        let Some((class_name, method_name)) = static_call_root(&expr) else {
            return Vec::new();
        };
        if !is_laravel_builder_static_entrypoint(method_name) {
            return Vec::new();
        }

        let class_fqn = normalize_fqn(&resolve_to_fqn(class_name, use_map, namespace));
        let Some(class_info) = class_loader(Fqn::new(&class_fqn)) else {
            return Vec::new();
        };
        if class_info.laravel().is_none() {
            return Vec::new();
        }

        let mut fqns = vec![class_fqn];
        if let Some(builder_fqn) = custom_builder_fqn(&class_info, class_loader) {
            fqns.push(normalize_fqn(&builder_fqn));
        }
        fqns.sort();
        fqns.dedup();
        fqns
    }

    /// Collect the full class hierarchy (ancestors and descendants) for
    /// a set of starting FQNs.
    ///
    /// The result includes:
    /// - The starting FQNs themselves
    /// - All ancestor FQNs (parent chain, interfaces, traits)
    /// - All descendant FQNs (classes that extend/implement any class in
    ///   the hierarchy)
    pub(crate) fn collect_hierarchy_for_fqns(&self, seed_fqns: &[String]) -> MemberScope {
        let (roots, hierarchy) = self.hierarchy_closure(seed_fqns);
        MemberScope::descendants_of(roots, hierarchy)
    }

    /// The scope of a member none of `seed_fqns` is found to declare or
    /// inherit: their whole hierarchy, without the parents whose member of
    /// that name is private and so is not the one the seeds have.
    fn undeclared_member_scope(
        &self,
        seed_fqns: &[String],
        member_name: &str,
        kind: MemberRefKind,
    ) -> MemberScope {
        let class_loader =
            |name: Fqn<'_>| -> Option<Arc<ClassInfo>> { self.find_or_load_receiver_class(&name) };
        let (roots, mut hierarchy) = self.hierarchy_closure(seed_fqns);
        let mut parents = HashSet::new();
        for fqn in seed_fqns {
            self.collect_ancestors(&normalize_fqn(fqn), &class_loader, &mut parents);
        }
        for parent in parents.difference(&roots) {
            if self.keeps_member_private(parent, member_name, kind) {
                hierarchy.remove(parent);
            }
        }
        MemberScope::descendants_of(roots, hierarchy)
    }

    /// Whether `fqn` declares the member as private and is not a trait, whose
    /// private members the classes using it have as their own.
    fn keeps_member_private(&self, fqn: &str, member_name: &str, kind: MemberRefKind) -> bool {
        self.find_or_load_receiver_class(fqn).is_some_and(|class| {
            class.kind != ClassLikeKind::Trait
                && declared_visibility(&class, member_name, kind) == Some(Visibility::Private)
        })
    }

    /// The classes [`collect_hierarchy_for_fqns`](Self::collect_hierarchy_for_fqns)
    /// scopes to, after the ones among them whose descendants belong as well.
    fn hierarchy_closure(&self, seed_fqns: &[String]) -> (HashSet<String>, HashSet<String>) {
        self.read_extended_aliases();
        let mut hierarchy = HashSet::new();
        let class_loader =
            |name: Fqn<'_>| -> Option<Arc<ClassInfo>> { self.find_or_load_receiver_class(&name) };

        for fqn in seed_fqns {
            hierarchy.insert(normalize_fqn(fqn).to_string());
        }

        // Walk up: collect all ancestors for each seed.
        let seeds: Vec<String> = hierarchy.iter().cloned().collect();
        for fqn in seeds {
            self.collect_ancestors(&fqn, &class_loader, &mut hierarchy);
        }

        // Bridge Laravel Models and their Custom Builders.
        // If a class in the hierarchy is a Model with a custom builder,
        // add that builder to the hierarchy.
        let mut extensions = Vec::new();
        for fqn in &hierarchy {
            if let Some(cls) = class_loader(Fqn::new(fqn))
                && cls.laravel().is_some()
                && let Some(builder_fqn) = custom_builder_fqn(&cls, &class_loader)
            {
                extensions.push(normalize_fqn(&builder_fqn));
            }
        }
        for ext_fqn in &extensions {
            if hierarchy.insert(ext_fqn.clone()) {
                self.collect_ancestors(ext_fqn, &class_loader, &mut hierarchy);
            }
        }

        // Bridge Laravel Builders back to their Models.
        // Only builder roots that are actually part of the original lookup
        // should contribute models. A custom builder's ancestors include the
        // base Eloquent builder, but that must not fan out into every model.
        let builder_roots: HashSet<String> = seed_fqns
            .iter()
            .map(|fqn| normalize_fqn(fqn).to_string())
            .chain(extensions.iter().cloned())
            .collect();
        let model_seeds: Vec<String> = self
            .models_built_by(&builder_roots)
            .into_iter()
            .map(|(model, _)| model)
            .collect();
        for model_fqn in &model_seeds {
            if hierarchy.insert(model_fqn.clone()) {
                self.collect_ancestors(model_fqn, &class_loader, &mut hierarchy);
            }
        }

        // Walk down: collect descendants from the original target classes,
        // not every ancestor. This keeps a concrete class rename from
        // fanning out through an implemented interface into sibling classes.
        let descendant_roots: HashSet<String> = seed_fqns
            .iter()
            .map(|fqn| normalize_fqn(fqn))
            .chain(extensions)
            .chain(model_seeds)
            .collect();
        hierarchy.extend(self.descendants_closure(descendant_roots.iter().cloned()));

        (descendant_roots, hierarchy)
    }

    /// The scope of the classes that inherit the member from `roots`.
    pub(crate) fn descendant_scope(&self, roots: HashSet<String>) -> MemberScope {
        self.read_extended_aliases();
        let indexed = self.descendants_closure(roots.iter().cloned());
        MemberScope::descendants_of(roots, indexed)
    }

    /// Whether `fqn` inherits from any of `roots`, walking up from the class
    /// itself.
    ///
    /// The walk loads the ancestors it needs, so it answers for a class the
    /// reverse-inheritance index has no edge for — which is every class in a
    /// package nothing has parsed yet.
    fn inherits_from_any(&self, fqn: &str, roots: &HashSet<String>) -> bool {
        let class_loader =
            |name: Fqn<'_>| -> Option<Arc<ClassInfo>> { self.find_or_load_receiver_class(&name) };
        let mut ancestors = HashSet::new();
        self.collect_ancestors(fqn, &class_loader, &mut ancestors);
        ancestors.iter().any(|ancestor| roots.contains(ancestor))
    }

    /// The models whose query builder is one of `builders`, each with the
    /// builder it uses.
    ///
    /// A model with no custom builder uses the base Eloquent builder.
    fn models_built_by(&self, builders: &HashSet<String>) -> Vec<(String, String)> {
        let base_builder = crate::laravel::ELOQUENT_BUILDER_FQN;
        // Finding a model's builder loads its parents and traits, so the
        // index lock is released before that starts.
        let models: Vec<Arc<ClassInfo>> = self
            .symbols
            .fqn_class_index
            .read()
            .values()
            .filter(|class_info| {
                class_info.kind == ClassLikeKind::Class && class_info.laravel().is_some()
            })
            .cloned()
            .collect();
        let class_loader =
            |name: Fqn<'_>| -> Option<Arc<ClassInfo>> { self.find_or_load_receiver_class(&name) };
        models
            .iter()
            .filter_map(|class_info| {
                let builder = custom_builder_fqn(class_info, &class_loader).map_or_else(
                    || base_builder.to_string(),
                    |builder| normalize_fqn(&builder),
                );
                builders
                    .contains(&builder)
                    .then(|| (normalize_fqn(&class_info.fqn()), builder))
            })
            .collect()
    }

    /// `seeds` and every class that extends or implements one of them,
    /// transitively.
    pub(crate) fn descendants_closure(
        &self,
        seeds: impl IntoIterator<Item = String>,
    ) -> HashSet<String> {
        let mut closure: HashSet<String> = HashSet::new();
        let mut queue: std::collections::VecDeque<String> = std::collections::VecDeque::new();
        for seed in seeds {
            if closure.insert(seed.clone()) {
                queue.push_back(seed);
            }
        }
        while let Some(fqn) = queue.pop_front() {
            self.for_each_indexed_child(&fqn, |child| {
                let normalized = normalize_fqn(child);
                if closure.insert(normalized.clone()) {
                    queue.push_back(normalized);
                }
            });
        }
        closure
    }

    /// The classes that have the member `seed_fqns` have under this name:
    /// the ones declaring it and what inherits it from them, or `None` when
    /// no declaration is found.
    ///
    /// A private member is not inherited, so a class declaring one is in the
    /// scope alone.  Code of that class reaching it on a subclass needs no
    /// entry for the subclass, since
    /// [`member_receiver_fqns`](Self::member_receiver_fqns) names the
    /// declaring class as the receiver.
    fn collect_member_receiver_scope(
        &self,
        seed_fqns: &[String],
        member_name: &str,
        is_static: bool,
        kind: MemberRefKind,
        include_declaring_interfaces: bool,
    ) -> Option<MemberScope> {
        self.read_extended_aliases();
        let class_loader =
            |name: Fqn<'_>| -> Option<Arc<ClassInfo>> { self.find_or_load_receiver_class(&name) };
        let mut roots = HashSet::new();
        let mut seen = HashSet::new();
        let mut private_classes = HashSet::new();

        // A contract that does not have the member itself has the one of the
        // framework's concrete class.
        let concretes: Vec<String> = seed_fqns
            .iter()
            .filter_map(|fqn| {
                let contract = normalize_fqn(fqn);
                let concrete = contract_concrete_mixin(&contract)?;
                if self.defines_member(&contract, member_name, is_static, &class_loader) {
                    return None;
                }
                let mut inherited = HashSet::new();
                self.collect_declaring_member_ancestors(
                    &contract,
                    member_name,
                    is_static,
                    &class_loader,
                    &mut inherited,
                    &mut HashSet::new(),
                );
                inherited.is_empty().then(|| concrete.to_string())
            })
            .collect();

        for fqn in seed_fqns.iter().chain(&concretes) {
            let normalized = normalize_fqn(fqn).to_string();
            if self.keeps_member_private(&normalized, member_name, kind) {
                private_classes.insert(normalized);
            } else if self.defines_member(&normalized, member_name, is_static, &class_loader) {
                roots.insert(normalized.clone());
                if include_declaring_interfaces {
                    self.collect_declaring_member_interfaces(
                        &normalized,
                        member_name,
                        is_static,
                        &class_loader,
                        &mut roots,
                        &mut seen,
                    );
                }
            } else {
                self.collect_declaring_member_ancestors(
                    &normalized,
                    member_name,
                    is_static,
                    &class_loader,
                    &mut roots,
                    &mut seen,
                );
            }
        }

        // A parent's private member is not the one a subclass has, so it
        // only counts when the name leads nowhere else, a tag that documents
        // a magic member included.
        let (hidden, mut roots): (HashSet<String>, HashSet<String>) = roots
            .into_iter()
            .partition(|root| self.keeps_member_private(root, member_name, kind));
        if roots.is_empty() && private_classes.is_empty() && !hidden.is_empty() {
            let mut lineage: HashSet<String> =
                seed_fqns.iter().map(|fqn| normalize_fqn(fqn)).collect();
            for fqn in seed_fqns {
                self.collect_ancestors(&normalize_fqn(fqn), &class_loader, &mut lineage);
            }
            let documented = lineage.iter().any(|fqn| {
                self.find_or_load_receiver_class(fqn)
                    .is_some_and(|class| documents_member(&class, member_name, kind))
            });
            if !documented {
                private_classes = hidden;
            }
        }
        if roots.is_empty() && private_classes.is_empty() {
            return None;
        }

        let private_traits: HashSet<String> = roots
            .extract_if(|root| {
                self.find_or_load_receiver_class(root).is_some_and(|class| {
                    declared_visibility(&class, member_name, kind) == Some(Visibility::Private)
                })
            })
            .collect();

        if !roots.is_empty() {
            self.extend_laravel_member_roots(&mut roots);
        }
        let mut indexed = self.descendants_closure(roots.iter().cloned());
        indexed.extend(private_classes);
        let member = SearchedMember {
            name: crate::atom::atom(member_name),
            kind,
        };
        let private_traits = (!private_traits.is_empty()).then_some(PrivateTraits {
            traits: private_traits,
            member,
        });
        if let Some(private) = &private_traits {
            indexed.extend(
                self.descendants_closure(private.traits.iter().cloned())
                    .into_iter()
                    .filter(|fqn| private.reach(self, fqn)),
            );
        }
        Some(MemberScope(Arc::new(MemberScopeInner {
            indexed,
            roots,
            private_traits,
            member: Some(member),
            walked: parking_lot::RwLock::new(HashMap::new()),
        })))
    }

    fn collect_declaring_member_interfaces(
        &self,
        fqn: &str,
        member_name: &str,
        is_static: bool,
        class_loader: &ResolvedClassLoader<'_>,
        roots: &mut HashSet<String>,
        seen: &mut HashSet<String>,
    ) {
        let normalized = normalize_fqn(fqn).to_string();
        if !seen.insert(normalized.clone()) {
            return;
        }
        let Some(cls) = class_loader(Fqn::new(&normalized)) else {
            return;
        };

        for iface in &cls.interfaces {
            let iface_fqn = declared_fqn(iface, class_loader);
            if self.defines_member(&iface_fqn, member_name, is_static, class_loader) {
                roots.insert(iface_fqn.clone());
            }
            self.collect_declaring_member_interfaces(
                &iface_fqn,
                member_name,
                is_static,
                class_loader,
                roots,
                seen,
            );
        }
    }

    fn extend_laravel_member_roots(&self, roots: &mut HashSet<String>) {
        if !self.resolved_class_cache.read().is_laravel_enabled() {
            return;
        }
        let class_loader =
            |name: Fqn<'_>| -> Option<Arc<ClassInfo>> { self.find_or_load_receiver_class(&name) };
        let initial_roots: Vec<String> = roots.iter().cloned().collect();
        let mut candidate_roots: HashSet<String> = initial_roots.iter().cloned().collect();
        let mut builder_roots: HashSet<String> = HashSet::new();
        if candidate_roots.contains(crate::laravel::ELOQUENT_BUILDER_FQN) {
            builder_roots.insert(crate::laravel::ELOQUENT_BUILDER_FQN.to_string());
        }

        for fqn in &initial_roots {
            if let Some(cls) = class_loader(Fqn::new(fqn))
                && cls.laravel().is_some()
                && let Some(builder_fqn) = custom_builder_fqn(&cls, &class_loader)
            {
                let builder = normalize_fqn(&builder_fqn);
                roots.insert(builder.clone());
                candidate_roots.insert(builder.clone());
                builder_roots.insert(builder);
            }
        }

        // Only a query builder has models built by it, and finding them
        // means a pass over every class the project knows, so the pass is
        // skipped unless one of the roots is the Eloquent builder or one of
        // its subclasses.
        let eloquent_builder: HashSet<String> =
            HashSet::from([crate::laravel::ELOQUENT_BUILDER_FQN.to_string()]);
        let any_root_is_builder = candidate_roots.iter().any(|root| {
            eloquent_builder.contains(root) || self.inherits_from_any(root, &eloquent_builder)
        });
        if any_root_is_builder {
            for (model, builder) in self.models_built_by(&candidate_roots) {
                roots.insert(model);
                builder_roots.insert(builder);
            }
        }

        for builder in builder_roots {
            self.collect_ancestors(&builder, &class_loader, roots);
        }
    }

    fn collect_declaring_member_ancestors(
        &self,
        fqn: &str,
        member_name: &str,
        is_static: bool,
        class_loader: &ResolvedClassLoader<'_>,
        roots: &mut HashSet<String>,
        seen: &mut HashSet<String>,
    ) {
        let normalized = normalize_fqn(fqn).to_string();
        if !seen.insert(normalized.clone()) {
            return;
        }
        let Some(cls) = class_loader(Fqn::new(&normalized)) else {
            return;
        };

        let ancestors = cls
            .parent_class
            .iter()
            .chain(cls.interfaces.iter())
            .chain(cls.used_traits.iter())
            .chain(cls.mixins.iter())
            .map(|name| declared_fqn(name, class_loader))
            .collect::<Vec<_>>();

        for ancestor in ancestors {
            if self.defines_member(&ancestor, member_name, is_static, class_loader) {
                roots.insert(ancestor);
            } else {
                self.collect_declaring_member_ancestors(
                    &ancestor,
                    member_name,
                    is_static,
                    class_loader,
                    roots,
                    seen,
                );
            }
        }
    }

    fn defines_member(
        &self,
        fqn: &str,
        name: &str,
        is_static: bool,
        class_loader: &ResolvedClassLoader<'_>,
    ) -> bool {
        let Some(cls) = class_loader(Fqn::new(fqn)) else {
            return false;
        };

        if cls
            .methods
            .iter()
            .any(|m| m.name.eq_ignore_ascii_case(name) && m.is_static == is_static)
        {
            return true;
        }

        let property_name = name.strip_prefix('$').unwrap_or(name);
        if cls.properties.iter().any(|p| {
            p.name.as_str().strip_prefix('$').unwrap_or(p.name.as_str()) == property_name
                && p.is_static == is_static
        }) {
            return true;
        }

        if cls.laravel().is_some() {
            if let Some(builder_cls) = custom_builder_fqn(&cls, class_loader)
                .and_then(|name| class_loader(Fqn::new(&name)))
                && builder_cls
                    .methods
                    .iter()
                    .any(|m| m.name.eq_ignore_ascii_case(name) && (!is_static || !m.is_static))
            {
                return true;
            }
            if class_loader(Fqn::new(crate::laravel::ELOQUENT_BUILDER_FQN))
                .filter(|bc| {
                    bc.methods
                        .iter()
                        .any(|m| m.name.eq_ignore_ascii_case(name) && (!is_static || !m.is_static))
                })
                .is_some()
            {
                return true;
            }
        }

        false
    }

    /// Walk up the inheritance chain and collect all ancestor FQNs.
    pub(crate) fn collect_ancestors(
        &self,
        fqn: &str,
        class_loader: &ResolvedClassLoader<'_>,
        hierarchy: &mut HashSet<String>,
    ) {
        let cls = match class_loader(Fqn::new(fqn)) {
            Some(c) => c,
            None => return,
        };

        if let Some(ref parent) = cls.parent_class {
            let parent_fqn = declared_fqn(parent, class_loader);
            if hierarchy.insert(parent_fqn.clone()) {
                self.collect_ancestors(&parent_fqn, class_loader, hierarchy);
            }
        }

        for iface in &cls.interfaces {
            let iface_fqn = declared_fqn(iface, class_loader);
            if hierarchy.insert(iface_fqn.clone()) {
                self.collect_ancestors(&iface_fqn, class_loader, hierarchy);
            }
        }

        for trait_name in &cls.used_traits {
            let trait_fqn = declared_fqn(trait_name, class_loader);
            if hierarchy.insert(trait_fqn.clone()) {
                self.collect_ancestors(&trait_fqn, class_loader, hierarchy);
            }
        }

        for mixin in &cls.mixins {
            let mixin_fqn = declared_fqn(mixin, class_loader);
            if hierarchy.insert(mixin_fqn.clone()) {
                self.collect_ancestors(&mixin_fqn, class_loader, hierarchy);
            }
        }
    }
}
