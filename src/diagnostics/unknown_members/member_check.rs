//! Judging a member access whose subject resolved to classes: whether the
//! member exists on any of them, is reachable from the calling scope, or
//! is handled by a magic method.

use std::sync::Arc;

use tower_lsp_server::gen_lsp_types::{Diagnostic, DiagnosticSeverity};

use crate::inheritance::{AccessedMember, CallingScope};
use crate::php_type::{PhpType, TypeKind};
use crate::type_engine::resolver::{SubjectOutcome, UnionBranch, UnionBranches};
use crate::types::ClassInfo;
use crate::virtual_members::resolve_class_fully_cached;

use super::super::helpers::make_diagnostic;
use super::super::member_lookup::{
    display_owner_name, has_magic_method_for_access, has_unloadable_ancestor, member_exists,
    member_exists_relaxed, member_is_public, restricts_writes,
};
use super::super::member_visibility::{
    AccessScope, INVALID_MEMBER_ACCESS_CODE, inaccessible_member_message,
};
use super::access::MemberAccessSite;
use super::{
    MemberCheckResult, PARTIAL_UNION_MEMBER_CODE, SUBTYPE_MEMBER_CODE, UNKNOWN_MEMBER_CODE,
    UnknownMemberPass,
};
use crate::type_engine::variable::closure_resolution::{
    closure_scope_classes, private_member_owner_at,
};

impl UnknownMemberPass<'_> {
    /// Check the member on the classes the subject resolved to, and push
    /// what the check reports.
    pub(super) fn report_on_resolved(
        &self,
        access: &MemberAccessSite,
        base_classes: &[Arc<ClassInfo>],
        branches: &UnionBranches,
        types: &[PhpType],
        out: &mut Vec<Diagnostic>,
    ) -> MemberCheckResult {
        let (result, coarse_diags) =
            self.check_member_on_resolved_classes(access, base_classes, types);
        if result == MemberCheckResult::Ok && coarse_diags.is_empty() {
            self.report_partial_union(access, base_classes, branches, types, out);
            return result;
        }

        // ── Narrowing re-resolution fallback ────────────
        // When the member was not found on the coarsely-cached
        // type AND the subject is a bare variable, re-resolve
        // at the exact cursor position.  Expression-level
        // narrowing (ternary instanceof, inline && chains)
        // may refine the type so the member becomes visible.
        //
        // This is the rare path — most accesses find the
        // member on the coarse type and never reach here.
        let (result, diags) = if result != MemberCheckResult::Ok && access.is_narrowable_subject() {
            match self.resolve_subject(access) {
                // Use the fresh diagnostics instead of the coarse ones.
                SubjectOutcome::Resolved {
                    classes: fresh_classes,
                    types: fresh_types,
                    ..
                } => self.check_member_on_resolved_classes(access, &fresh_classes, &fresh_types),
                // Re-resolution changed the outcome category (e.g.
                // became Untyped).  Keep the original diagnostic from
                // the coarse check.
                _ => (result, coarse_diags),
            }
        } else {
            (result, coarse_diags)
        };
        out.extend(diags);
        result
    }

    /// Check the method a mock expectation names on the class the
    /// receiver mocks, and push what the check reports.
    ///
    /// The receiver's own type also includes the mocking framework's
    /// interfaces, whose methods (`expects()`, `shouldReceive()`) are not
    /// methods of the mocked class, so neither the union report nor the
    /// narrowing re-resolution of [`Self::report_on_resolved`], which both
    /// look at the whole type, applies.  The expectation ends no chain.
    pub(super) fn report_on_mocked(
        &self,
        access: &MemberAccessSite,
        classes: &[Arc<ClassInfo>],
        types: &[PhpType],
        out: &mut Vec<Diagnostic>,
    ) -> MemberCheckResult {
        let mocked = crate::mock_methods::mocked_classes(
            classes.to_vec(),
            access.is_static,
            self.class_loader(),
        );
        if mocked.is_empty() {
            return MemberCheckResult::Ok;
        }
        let mocked_types: Vec<PhpType> = classes
            .iter()
            .zip(types)
            .filter(|(class, _)| mocked.iter().any(|m| Arc::ptr_eq(m, class)))
            .map(|(_, ty)| ty.clone())
            .collect();
        let (_, diagnostics) =
            self.check_member_on_resolved_classes(access, &mocked, &mocked_types);
        out.extend(diagnostics);
        MemberCheckResult::Ok
    }

    /// Report the alternatives of a union that lack a member another
    /// alternative declares (the opt-in `partial-union-members`
    /// diagnostic).
    fn report_partial_union(
        &self,
        access: &MemberAccessSite,
        classes: &[Arc<ClassInfo>],
        branches: &UnionBranches,
        types: &[PhpType],
        out: &mut Vec<Diagnostic>,
    ) {
        if !self.report_partial_union || classes.len() < 2 || access.is_docblock_ref {
            return;
        }
        let mut message = self.partial_union_message(access, classes, branches, types);
        // The cached outcome ignores expression-level narrowing (a
        // ternary `instanceof`, an `&&` chain), which may have ruled the
        // lacking alternatives out at this exact position.
        if message.is_some() && access.is_narrowable_subject() {
            let SubjectOutcome::Resolved {
                classes,
                branches,
                types,
            } = self.resolve_subject(access)
            else {
                return;
            };
            message = self.partial_union_message(access, &classes, &branches, &types);
        }
        let (Some(message), Some(range)) = (message, self.range(access)) else {
            return;
        };
        out.push(make_diagnostic(
            range,
            DiagnosticSeverity::Warning,
            PARTIAL_UNION_MEMBER_CODE,
            message,
        ));
    }

    /// What to report when some alternatives of the subject's type
    /// answer for the member and others do not, or `None` when they all
    /// answer or none does.
    ///
    /// An alternative answers when one of its classes declares the member
    /// or has a magic method that takes it.  An intersection one of whose
    /// parts could not be loaded, or a class with an ancestor that could
    /// not be loaded, is taken to answer, since the missing class may be
    /// the one declaring it.
    fn partial_union_message(
        &self,
        access: &MemberAccessSite,
        classes: &[Arc<ClassInfo>],
        branches: &UnionBranches,
        types: &[PhpType],
    ) -> Option<String> {
        let answers = |c: &ClassInfo| {
            member_exists(
                c,
                access.member_name,
                access.is_static,
                access.is_method_call,
            ) || has_magic_method_for_access(
                c,
                access.is_static,
                access.is_method_call,
                self.report_magic,
            ) || (!access.is_method_call && c.name == "stdClass")
                || (!access.is_method_call && !access.is_static && c.allows_dynamic_properties)
        };
        let class_answers = |c: &Arc<ClassInfo>| {
            if answers(c)
                || self.reaches_own_private_member(access, c)
                || has_unloadable_ancestor(c, self.class_loader())
            {
                return true;
            }
            // Synthetic shapes carry all their members already and share
            // one name, so they must not go through the cache.
            c.name != "__object_shape"
                && answers(&resolve_class_fully_cached(
                    c,
                    self.class_loader(),
                    &self.backend.resolved_class_cache,
                ))
        };
        let (declaring, lacking): (Vec<_>, Vec<_>) = branches
            .split(classes)
            .into_iter()
            .filter(|b| !b.classes.is_empty())
            .partition(|b| !b.complete || b.classes.iter().any(|c| class_answers(c)));
        if declaring.is_empty() || lacking.is_empty() {
            return None;
        }
        let names = |branches: &[UnionBranch<'_>]| {
            branches
                .iter()
                .map(|b| {
                    b.classes
                        .iter()
                        .map(|c| {
                            let ty = classes
                                .iter()
                                .position(|other| Arc::ptr_eq(other, c))
                                .and_then(|i| types.get(i));
                            display_owner_name(c, ty)
                        })
                        .collect::<Vec<_>>()
                        .join("&")
                })
                .collect::<Vec<_>>()
                .join(", ")
        };
        Some(format!(
            "{} {} exists on {} but not on {}",
            access.kind_title(),
            access.spelled(None),
            names(&declaring),
            names(&lacking),
        ))
    }

    /// Whether the access runs in the scope of a parent of `class` and
    /// reaches a private member that parent declares.
    fn reaches_own_private_member(&self, access: &MemberAccessSite, class: &ClassInfo) -> bool {
        // Drupal calls a callback from outside every class.
        if access.drupal_callback {
            return false;
        }
        let member =
            AccessedMember::of(access.member_name, access.is_method_call, access.is_static);
        let rctx = self.loaders.resolution_ctx_at(self.content, access.start);
        private_member_owner_at(class, member, &rctx).is_some()
    }

    /// Emit an access diagnostic when the member exists but the calling
    /// scope may not reach it.  Returns whether one was emitted.
    ///
    /// Called wherever the member check has settled what the classes
    /// hold: at the two points that declare the member found, and once
    /// more before reporting it missing, since a parent's private member
    /// is unreachable rather than absent.
    ///
    /// A docblock reference is exempt — `@see Foo::$secret` documents a
    /// member, it does not read one.
    fn push_inaccessible_member(
        &self,
        access: &MemberAccessSite,
        classes: &[Arc<ClassInfo>],
        diagnostics: &mut Vec<Diagnostic>,
    ) -> bool {
        if access.is_docblock_ref {
            return false;
        }
        let find_bound = || {
            let rctx = self.loaders.resolution_ctx_at(self.content, access.start);
            closure_scope_classes(&rctx)
        };
        // Drupal calls a callback from outside every class.
        let scope = if access.drupal_callback {
            AccessScope {
                calling: CallingScope::unbound(None),
                subject_binds_scope: false,
            }
        } else {
            AccessScope {
                calling: CallingScope::new(access.current_class, &find_bound),
                subject_binds_scope: access.subject_binds_scope(),
            }
        };
        let Some(message) = inaccessible_member_message(
            classes,
            access.member_name,
            access.is_static,
            access.is_method_call,
            access.usage,
            &scope,
            self.class_loader(),
        ) else {
            return false;
        };
        let Some(range) = self.range(access) else {
            return false;
        };
        diagnostics.push(make_diagnostic(
            range,
            DiagnosticSeverity::Error,
            INVALID_MEMBER_ACCESS_CODE,
            message,
        ));
        true
    }

    /// Check whether a member exists on the resolved classes and emit
    /// a diagnostic if it does not.
    ///
    /// Returns the check result (whether the access is fine, breaks the
    /// type chain, or is recoverable via a magic-method fallback) along
    /// with any diagnostics to emit.
    fn check_member_on_resolved_classes(
        &self,
        access: &MemberAccessSite,
        base_classes: &[Arc<ClassInfo>],
        types: &[PhpType],
    ) -> (MemberCheckResult, Vec<Diagnostic>) {
        let mut diagnostics = Vec::new();
        let report_magic = self.report_magic;
        let member_name = access.member_name;
        let is_static = access.is_static;
        let is_method_call = access.is_method_call;
        let is_docblock_ref = access.is_docblock_ref;

        // ── Quick check on pre-resolved base classes ────────────────
        // `resolve_target_classes` already returns fully-resolved
        // classes in many code paths (e.g. `type_hint_to_classes_typed`
        // calls `resolve_class_fully` and injects model-specific
        // scope methods onto Eloquent Builders).  Check the member
        // on these classes FIRST, before re-resolving through the
        // cache.  The cache is keyed by bare FQN and may hold a
        // stale entry that lacks context-specific virtual members
        // (e.g. Builder scope methods that depend on the concrete
        // model type).  Checking here avoids false positives when
        // the cache and the resolver disagree.

        // ── Suppress property access on __get classes ───────────────
        // `__get` handles arbitrary property names.  Unlike __call,
        // we suppress the diagnostic entirely because there is no
        // meaningful return-type recovery to perform.
        //
        // An Eloquent model's `__get` throws for a missing attribute when
        // the app turns that on, which makes the model's declared and
        // virtual properties the whole set, as `report_magic` does.
        let get_accepts = |c: &ClassInfo| {
            has_magic_method_for_access(c, is_static, false, report_magic)
                && (report_magic
                    || !self.eloquent_rejects_missing_attributes(c)
                    || has_magic_method_for_access(c, is_static, false, true))
        };
        // `__get` says nothing about a write to a property the class declares,
        // which needs the merged class to judge.
        let is_write = access.usage.is_write();
        if !is_method_call && !is_write && base_classes.iter().any(|c| get_accepts(c)) {
            return (MemberCheckResult::Ok, diagnostics);
        }
        if base_classes.iter().any(|c| c.name == "stdClass") {
            return (MemberCheckResult::Ok, diagnostics);
        }
        // `#[\AllowDynamicProperties]` lets an instance take any property.
        let takes_dynamic_property =
            |c: &Arc<ClassInfo>| !is_method_call && !is_static && c.allows_dynamic_properties;
        if base_classes.iter().any(takes_dynamic_property) {
            return (MemberCheckResult::Ok, diagnostics);
        }
        // This shortcut may be looking at a class that has not been
        // merged yet, which is enough to confirm a member is reachable
        // but not enough to judge one that is not: a magic handler or
        // the declaration's real owner can both live further up.  So it
        // settles only the public case and lets everything else fall
        // through to the merged classes below.
        if base_classes.iter().any(|c| {
            (member_is_public(c, member_name, is_static, is_method_call)
                && !(is_write && restricts_writes(c, member_name, is_static)))
                || (access.relaxed_lookup && member_exists_relaxed(c, member_name))
        }) {
            return (MemberCheckResult::Ok, diagnostics);
        }

        // ── Fully resolve each class (inheritance + virtual members) ─
        // Synthetic classes like `__object_shape` already carry all
        // their members and must NOT go through the cache (every
        // object shape shares the same name, so the cache would
        // return the wrong entry).
        let resolved_classes: Vec<Arc<ClassInfo>> = base_classes
            .iter()
            .map(|c| {
                if c.name == "__object_shape" {
                    Arc::clone(c)
                } else {
                    resolve_class_fully_cached(
                        c,
                        self.class_loader(),
                        &self.backend.resolved_class_cache,
                    )
                }
            })
            .collect();

        // ── The calling class's own private member ──────────────────
        // Code of a parent class sees its private members on an instance
        // of a subclass, whatever the subclass declares or answers for.
        if resolved_classes
            .iter()
            .any(|c| self.reaches_own_private_member(access, c))
        {
            return (MemberCheckResult::Ok, diagnostics);
        }

        // ── A write PHP rejects whatever `__get` answers for ────────
        if is_write && self.push_inaccessible_member(access, &resolved_classes, &mut diagnostics) {
            return (MemberCheckResult::Ok, diagnostics);
        }

        // ── Suppress property access on __get classes (resolved) ────
        if !is_method_call && resolved_classes.iter().any(|c| get_accepts(c)) {
            return (MemberCheckResult::Ok, diagnostics);
        }

        // ── Skip stdClass (universal object container) ──────────────
        if resolved_classes.iter().any(|c| c.name == "stdClass") {
            return (MemberCheckResult::Ok, diagnostics);
        }
        if resolved_classes.iter().any(takes_dynamic_property) {
            return (MemberCheckResult::Ok, diagnostics);
        }

        // ── Check whether the member exists on ANY branch ───────────
        if resolved_classes.iter().any(|c| {
            member_exists(c, member_name, is_static, is_method_call)
                || (access.relaxed_lookup && member_exists_relaxed(c, member_name))
        }) {
            self.push_inaccessible_member(access, &resolved_classes, &mut diagnostics);
            return (MemberCheckResult::Ok, diagnostics);
        }

        // ── Suppress method calls dispatched through __call / __callStatic ──
        // When any branch has a magic call handler, the method is
        // dispatched to it at runtime, so the call is valid PHP — there
        // is no fatal error and no undefined member.  This is how
        // proxies (SoapClient), mock/fluent APIs (Mockery's higher-order
        // messages), and dynamic query builders work.  We suppress the
        // diagnostic entirely (mirroring how `__get` suppresses
        // property-access diagnostics above) and return `MagicFallback`
        // so the chain keeps resolving through the magic method's return
        // type.  A speculative "we can't verify this" warning here is a
        // false positive: the receiver has explicitly opted into handling
        // arbitrary method names.
        //
        // Eloquent's, Doctrine's repository, and Magento's data object
        // handlers are the exception: they accept a closed set of names
        // and throw for the rest, so a call they reject is reported like
        // any other unknown method.
        let has_magic_call_at = |i: usize| {
            has_magic_method_for_access(&base_classes[i], is_static, true, report_magic)
                || has_magic_method_for_access(&resolved_classes[i], is_static, true, report_magic)
        };
        // PHPUnit looks a coverage target up by reflection, which no magic
        // method answers.
        let has_magic_call = is_method_call
            && !access.coverage_target
            && (0..base_classes.len()).any(has_magic_call_at);
        if has_magic_call
            && (is_docblock_ref
                || !(self.eloquent_rejects_call(
                    access,
                    &resolved_classes,
                    types,
                    has_magic_call_at,
                ) || self.doctrine_rejects_call(
                    base_classes,
                    &resolved_classes,
                    has_magic_call_at,
                ) || self.magento_rejects_call(
                    access.member_name,
                    &resolved_classes,
                    has_magic_call_at,
                )))
        {
            return (MemberCheckResult::MagicFallback, diagnostics);
        }

        // ── A parent's private member is unreachable, not missing ──
        // The inheritance merge drops it, so without this the access
        // would be reported as an unknown member and the real reason
        // — that PHP does not inherit private members — would be lost.
        if self.push_inaccessible_member(access, &resolved_classes, &mut diagnostics) {
            // The member is real, so its type still carries the chain.
            return (MemberCheckResult::Ok, diagnostics);
        }

        // ── An ancestor that did not load may declare the member ────
        // The missing class is reported on its own; reporting every
        // member it would have supplied as well only repeats that.
        if base_classes
            .iter()
            .any(|c| has_unloadable_ancestor(c, self.class_loader()))
        {
            return (MemberCheckResult::Ok, diagnostics);
        }

        // ── Member is unresolved on ALL branches — emit diagnostic ──
        let Some(range) = self.range(access) else {
            return (MemberCheckResult::Ok, diagnostics);
        };

        // ── An intersection part that did not load may declare it ──
        // `Missing&Throwable` (a caught class that does not exist) resolves
        // through `Throwable` alone, and the member may well be `Missing`'s.
        if let Some(unloaded) = types
            .iter()
            .find_map(|ty| unloaded_intersection_part(ty, self.class_loader()))
        {
            diagnostics.push(make_diagnostic(
                range,
                DiagnosticSeverity::Warning,
                crate::diagnostics::unknown_classes::UNKNOWN_CLASS_CODE,
                format!(
                    "Cannot check {} {}, because type {} could not be resolved",
                    access.kind_label(),
                    access.spelled(None),
                    crate::diagnostics::helpers::shown_type(&unloaded),
                ),
            ));
            return (MemberCheckResult::Break, diagnostics);
        }

        // ── The class `di.xml` prefers for an interface declares it ─
        // That class is what Magento injects for the interface, so the
        // method types the chain, but it is not one the interface promises.
        if access.is_method_call
            && !access.is_static
            && let Some((owner, preferred)) = resolved_classes.iter().find_map(|class| {
                let preferred = self.backend.magento_preferred_method_owner(
                    class,
                    access.member_name,
                    self.class_loader(),
                    Some(&self.backend.resolved_class_cache),
                )?;
                Some((class.fqn(), preferred.fqn()))
            })
        {
            if self.report_subtype_members {
                diagnostics.push(make_diagnostic(
                    range,
                    DiagnosticSeverity::Hint,
                    SUBTYPE_MEMBER_CODE,
                    format!(
                        "{} {} not found, but {}, which di.xml prefers for it, declares it",
                        access.kind_title(),
                        access.spelled(Some(&owner)),
                        preferred,
                    ),
                ));
            }
            return (MemberCheckResult::Ok, diagnostics);
        }

        // ── A subtype declares it ───────────────────────────────────
        // The object may well be that subtype, so the access is not known
        // to fail.  It stays a broken chain: the subject's type is right,
        // and the member is not one it promises.
        if let Some((owner, subtype)) = self.subtype_declaring(access, &resolved_classes) {
            if self.report_subtype_members {
                diagnostics.push(make_diagnostic(
                    range,
                    DiagnosticSeverity::Hint,
                    SUBTYPE_MEMBER_CODE,
                    format!(
                        "{} {} not found, but subtype {} declares it",
                        access.kind_title(),
                        access.spelled(Some(&owner)),
                        subtype,
                    ),
                ));
            }
            return (MemberCheckResult::Break, diagnostics);
        }

        let message = match &resolved_classes[..] {
            [class] if class.name.starts_with("__anonymous@") => format!(
                "{} {} not found on anonymous class",
                access.kind_title(),
                access.spelled(None),
            ),
            [class] => format!(
                "{} {} not found",
                access.kind_title(),
                access.spelled(Some(&display_owner_name(class, types.first()))),
            ),
            classes => format!(
                "{} {} not found on any of {}",
                access.kind_title(),
                access.spelled(None),
                classes
                    .iter()
                    .enumerate()
                    .map(|(i, c)| display_owner_name(c, types.get(i)))
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
        };

        diagnostics.push(make_diagnostic(
            range,
            DiagnosticSeverity::Warning,
            UNKNOWN_MEMBER_CODE,
            message,
        ));

        // The member exists on no branch and no branch has a magic call
        // handler, so the type cannot be recovered — break the chain.
        (MemberCheckResult::Break, diagnostics)
    }

    /// The first of `classes` with a subtype that declares the accessed
    /// member, and the nearest such subtype (the first in FQN order among
    /// those equally near), when the object may be one.
    ///
    /// A subtype has the member when it declares it, in code or by
    /// `@method` / `@property`, or inherits it from its own ancestors.  A
    /// magic method on a subtype does not count: it would answer for any
    /// name, and the access is no more likely to be meant for it than for
    /// the subject's own.
    fn subtype_declaring(
        &self,
        access: &MemberAccessSite,
        classes: &[Arc<ClassInfo>],
    ) -> Option<(String, String)> {
        if !access.reaches_subtypes()
            || (access.is_method_call && !self.backend.may_declare_method(access.member_name))
        {
            return None;
        }
        classes.iter().find_map(|class| {
            if class.is_final
                || class.kind == crate::types::ClassLikeKind::Enum
                || class.name.starts_with("__")
            {
                return None;
            }
            let owner = class.fqn().to_string();
            let nearest = || {
                self.backend.subtype_with_member(
                    &owner,
                    (access.member_name, access.is_static, access.is_method_call),
                    self.class_loader(),
                    |sub| {
                        resolve_class_fully_cached(
                            sub,
                            self.class_loader(),
                            &self.backend.resolved_class_cache,
                        )
                    },
                )
            };
            let mut subtype = nearest()?;
            // A deleted file takes its classes with it without changing a
            // signature, so the answer may name a class that is gone.
            if self.class_loader()(crate::class_lookup::Fqn::new(&subtype)).is_none() {
                self.backend.symbols.note_subtype_change();
                subtype = nearest()?;
            }
            Some((owner, subtype))
        })
    }
}

/// A part of an intersection among `ty`'s alternatives that names a class
/// the loader cannot find.
fn unloaded_intersection_part(
    ty: &PhpType,
    class_loader: &crate::class_lookup::ResolvedClassLoader<'_>,
) -> Option<PhpType> {
    ty.union_members().into_iter().find_map(|member| {
        let TypeKind::Intersection(parts) = member.kind() else {
            return None;
        };
        parts
            .iter()
            .find(|part| {
                part.base_name().is_some_and(|name| {
                    !crate::php_type::is_primitive_scalar_name(name)
                        && class_loader(crate::class_lookup::Fqn::new(name)).is_none()
                })
            })
            .cloned()
    })
}
