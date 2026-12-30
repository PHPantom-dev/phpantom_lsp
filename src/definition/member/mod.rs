//! Member-access definition resolution.
//!
//! This module handles go-to-definition for member references — methods,
//! properties, and constants accessed via `->`, `?->`, or `::` operators.
//!
//! Supported patterns:
//!   - `$this->method()`, `$this->property`
//!   - `$var->method()`, `$var->property`
//!   - `self::method()`, `self::CONST`, `self::$staticProp`
//!   - `static::method()`, `parent::method()`
//!   - `ClassName::method()`, `ClassName::CONST`, `ClassName::$staticProp`
//!   - Chained access: `$this->prop->method()`, `app()->method()`
//!
//! Resolution walks the class hierarchy (parent classes, traits, mixins)
//! to find the declaring class and locates the member position in its
//! source file.
//!
//! Helper functions are split into submodules by responsibility:
//!   - [`declaring`] — inheritance chain walking (`find_declaring_class`,
//!     `find_aliased_trait_method`, `find_declaring_in_mixins`,
//!     `resolve_trait_alias`)
//!   - [`shape_keys`] — object shape property and Eloquent array entry
//!     position lookup
//!   - [`file_lookup`] — file loading (`find_class_file_content`,
//!     `reload_raw_class`) and member position lookup
//!     (`find_member_position`)
//!   - [`laravel`] — Eloquent attribute entries, scopes, timestamp
//!     constants, Builder and facade forwarding, and macro sites

mod declaring;
mod file_lookup;
mod shape_keys;

#[cfg(test)]
mod column_tests;

use std::sync::Arc;

use tower_lsp_server::gen_lsp_types::*;

use super::point_location;
use crate::Backend;
use crate::atom::atom;
use crate::class_lookup::{Fqn, ResolvedClassLoader};
use crate::laravel::{
    extends_eloquent_model, is_accessor_or_mutator_method, where_property_method_to_column,
};
use crate::text_position::position_to_offset;
use crate::type_engine::resolver::ResolutionCtx;
use crate::type_engine::variable::closure_resolution::{
    VirtualMember, virtual_member_for_hidden_at,
};
use crate::types::ResolvedType;
use crate::types::*;
use crate::virtual_members::ResolvedClassCache;

/// Pre-extracted context for a member definition lookup.
///
/// Bundles the four values that the caller assembles from the cursor
/// context so that [`Backend::resolve_member_definition_with`] does not
/// need seven separate parameters (plus `&self`).
pub(super) struct MemberDefinitionCtx<'a> {
    /// The member name under the cursor (e.g. `"method"`, `"prop"`).
    pub member_name: &'a str,
    /// The subject expression to the left of the access operator
    /// (e.g. `"$this"`, `"$var->prop"`, `"ClassName"`).
    pub subject: &'a str,
    /// Whether the access uses `::` or `->` / `?->`.
    pub access_kind: AccessKind,
    /// Hint about whether the site looks like a method call or property access.
    pub access_hint: MemberAccessHint,
    /// What kind of name the member is when it is not written as an
    /// access.  The method a mock expectation names is looked up on the
    /// mocked class (see [`crate::mock_methods`]), and a field a
    /// repository call names on the repository's entity (see
    /// [`crate::doctrine`]), rather than on the subject itself.
    pub docblock_ref: crate::symbol_map::DocblockMemberRef,
}

/// The kind of class member being resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MemberKind {
    Method,
    Property,
    Constant,
}

impl MemberKind {
    /// Return the string key used by [`ClassInfo::member_name_offset`].
    pub(crate) fn as_str(&self) -> &'static str {
        match self {
            MemberKind::Method => "method",
            MemberKind::Property => "property",
            MemberKind::Constant => "constant",
        }
    }
}

/// Hint about whether the member access looks like a method call or a property
/// access.  Used to disambiguate when a class has both a method and a property
/// with the same name (e.g. `id()` method vs `$id` property).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MemberAccessHint {
    /// Followed by `(` — looks like a method call.
    MethodCall,
    /// No `(` after the name — looks like a property / constant access.
    PropertyAccess,
    /// `Foo::BAR` with no `$` — can only read a constant or enum case.
    ConstantAccess,
    /// Cannot determine (fallback to original order).
    Unknown,
}

/// The request-wide inputs every phase of a member definition lookup
/// shares.
pub(crate) struct MemberLookup<'a> {
    pub(crate) uri: &'a str,
    pub(crate) content: &'a str,
    cursor_offset: u32,
    member_name: &'a str,
    access_hint: MemberAccessHint,
    pub(crate) class_loader: &'a ResolvedClassLoader<'a>,
}

impl Backend {
    // ─── Member Definition Resolution ───────────────────────────────────────

    /// Resolve a column named in framework metadata through the normal
    /// property lookup, including accessors and inherited model array entries.
    #[cfg(feature = "laravel")]
    pub(crate) fn model_column_declaration_location(
        &self,
        model: &ClassInfo,
        column: &str,
    ) -> Option<Location> {
        let class_loader = |name: Fqn<'_>| self.find_or_load_class(&name);
        let lookup = MemberLookup {
            uri: "",
            content: "",
            cursor_offset: 0,
            member_name: column,
            access_hint: MemberAccessHint::PropertyAccess,
            class_loader: &class_loader,
        };
        let raw = Self::reload_raw_class(model, &[], &class_loader);
        let raw = raw.as_ref().unwrap_or(model);
        if let Some(location) = self
            .member_definition_on_candidate(&lookup, model, raw)
            .or_else(|| self.member_definition_fallback(&lookup, model, raw))
        {
            return Some(location);
        }
        // Model metadata is inherited without turning a fillable key into
        // a declared PHP property. Find the source array in the same order
        // PHP resolves traits and parents, using each declaration's FQN.
        let mut pending = Vec::new();
        pending.extend(raw.parent_class);
        pending.extend(raw.used_traits.iter().rev().copied());
        let mut visited = std::collections::HashSet::new();
        while let Some(name) = pending.pop() {
            if !visited.insert(name) || visited.len() > crate::types::MAX_INHERITANCE_DEPTH as usize
            {
                continue;
            }
            let Some(class) = class_loader(Fqn::new(&name)) else {
                continue;
            };
            let raw_class = Self::reload_raw_class(&class, &[], &class_loader);
            let class = raw_class.as_ref().unwrap_or(&class);
            if let Some(location) =
                self.eloquent_array_entry_location(&lookup, &class.fqn(), column, class)
            {
                return Some(location);
            }
            pending.extend(class.parent_class);
            pending.extend(class.used_traits.iter().rev().copied());
        }
        None
    }

    /// Resolve a member named by external project metadata, where the class
    /// is already a fully-qualified name and there is no PHP source context
    /// to extract a subject expression from.  `is_property` prefers a
    /// property over a method of the same name, as a validation mapping or
    /// a form field means one.
    pub(crate) fn class_member_declaration_location(
        &self,
        class_fqn: &str,
        member_name: &str,
        is_property: bool,
    ) -> Option<Location> {
        let target_class = self.find_or_load_class(class_fqn)?;
        let class_loader = |name: Fqn<'_>| self.find_or_load_class(&name);
        let (declaring_class, declaring_fqn) =
            Self::find_declaring_class(&target_class, member_name, &class_loader)?;
        let hint = if is_property {
            MemberAccessHint::PropertyAccess
        } else {
            MemberAccessHint::Unknown
        };
        let member_kind = Self::classify_member(&declaring_class, member_name, hint)?;
        self.member_position_location(
            &declaring_fqn,
            "",
            "",
            &declaring_class,
            member_name,
            member_kind,
        )
    }

    /// Resolve a member access to its definition using pre-extracted context.
    ///
    /// The caller provides a [`MemberDefinitionCtx`] bundling the subject
    /// text, access kind, and access hint so that the symbol-map path can
    /// drive resolution without re-extracting context from the source text.
    pub(super) fn resolve_member_definition_with(
        &self,
        uri: &str,
        content: &str,
        position: Position,
        mctx: &MemberDefinitionCtx<'_>,
    ) -> Option<Vec<Location>> {
        let cursor_offset = position_to_offset(content, position);
        let ctx = self.file_context_at(uri, cursor_offset);
        let loaders = self.file_loaders(&ctx);
        let class_loader = loaders.resolved_class_loader();
        let rctx = loaders.resolution_ctx_at(content, cursor_offset);

        // When a variable is assigned different types in conditional
        // branches (e.g. if/else), the subject has several candidates.
        let mut candidates =
            ResolvedType::into_arced_classes(crate::type_engine::resolver::resolve_target_classes(
                mctx.subject,
                mctx.access_kind,
                &rctx,
            ));
        match mctx.docblock_ref {
            crate::symbol_map::DocblockMemberRef::MockedMethod => {
                candidates = crate::mock_methods::mocked_classes(
                    candidates,
                    mctx.access_kind == AccessKind::DoubleColon,
                    class_loader,
                );
            }
            crate::symbol_map::DocblockMemberRef::EntityField => {
                candidates = crate::doctrine::managed_entity_classes(
                    candidates,
                    class_loader,
                    &self.resolved_class_cache,
                );
            }
            crate::symbol_map::DocblockMemberRef::YiiAttribute => {
                candidates
                    .retain(|class| crate::yii::active_record::is_record(class, class_loader));
                // A record that declares no properties names a column of
                // its table, which a migration creates.
                if let Some(location) = candidates.iter().find_map(|record| {
                    self.yii_column_location(record, mctx.member_name, class_loader)
                }) {
                    return Some(vec![location]);
                }
            }
            crate::symbol_map::DocblockMemberRef::YiiProperty { form_model: true } => {
                candidates = crate::yii::forms::form_model_classes(candidates, class_loader);
            }
            crate::symbol_map::DocblockMemberRef::FormCallback => {
                candidates = crate::drupal::forms::form_callback_classes(candidates, class_loader);
            }
            _ => {}
        }
        if matches!(
            mctx.access_hint,
            MemberAccessHint::MethodCall | MemberAccessHint::Unknown
        ) && mctx.access_kind == AccessKind::Arrow
        {
            candidates = self.with_magento_preferred_method_owners(
                candidates,
                mctx.member_name,
                class_loader,
                Some(&self.resolved_class_cache),
            );
        }
        // A constant is never reached this way, and an access that may be
        // either a method or a property is looked up as each in turn.
        let is_method = match mctx.access_hint {
            MemberAccessHint::MethodCall | MemberAccessHint::Unknown => Some(true),
            MemberAccessHint::PropertyAccess => Some(false),
            MemberAccessHint::ConstantAccess => None,
        };
        if let Some(is_method) = is_method {
            candidates =
                crate::type_engine::variable::closure_resolution::with_private_member_owners_at(
                    candidates,
                    crate::inheritance::AccessedMember::of(
                        mctx.member_name,
                        is_method,
                        mctx.access_kind == AccessKind::DoubleColon,
                    ),
                    &rctx,
                );
        }
        let first = candidates.first()?;

        let lookup = MemberLookup {
            uri,
            content,
            cursor_offset,
            member_name: mctx.member_name,
            access_hint: mctx.access_hint,
            class_loader,
        };

        // Pick the first candidate where the member actually exists
        // (directly or via inheritance).
        for target_class in &candidates {
            // Candidates from resolve_target_classes may be fully-resolved
            // (merged) classes that include virtual/mixin members directly
            // in their methods list (e.g. when generic args triggered
            // resolve_class_fully inside type_hint_to_classes_typed).
            // find_declaring_class needs the raw (unmerged) class so it
            // can trace the member to the actual declaring class through
            // the real inheritance/mixin chain.
            let raw_class = Self::reload_raw_class(target_class, &ctx.classes, class_loader);
            let lookup_class = raw_class.as_ref().unwrap_or(target_class);
            // A Drupal entity field goes to every place its entity types
            // declare it.
            if lookup.access_hint == MemberAccessHint::PropertyAccess {
                let fields =
                    self.drupal_field_locations(lookup_class, lookup.member_name, class_loader);
                if !fields.is_empty() {
                    return Some(fields);
                }
            }
            if let Some(is_method) = is_method
                && let Some(location) = self.virtual_member_location(
                    &lookup,
                    target_class,
                    lookup_class,
                    is_method,
                    mctx,
                    &rctx,
                )
            {
                return Some(vec![location]);
            }
            if let Some(location) =
                self.member_definition_on_candidate(&lookup, target_class, lookup_class)
            {
                return Some(vec![location]);
            }
            // An accessor Magento generates for an extension attribute goes
            // to every module that declares the attribute.
            if matches!(
                lookup.access_hint,
                MemberAccessHint::MethodCall | MemberAccessHint::Unknown
            ) {
                let attributes = self.magento_extension_attribute_locations(
                    lookup_class.fqn().as_str(),
                    lookup.member_name,
                );
                if !attributes.is_empty() {
                    return Some(attributes);
                }
            }
        }

        // No candidate had the member: fall back to the first candidate
        // so we at least get partial results when possible.
        let raw_fallback = Self::reload_raw_class(first, &ctx.classes, class_loader);
        self.member_definition_fallback(&lookup, first, raw_fallback.as_ref().unwrap_or(first))
            .map(|location| vec![location])
    }

    /// Where the virtual member that describes the access is declared, when
    /// the class declares a member of that name the code at the cursor
    /// cannot see (see [`virtual_member_for_hidden_at`]).
    fn virtual_member_location(
        &self,
        lookup: &MemberLookup<'_>,
        target_class: &Arc<ClassInfo>,
        lookup_class: &ClassInfo,
        is_method: bool,
        mctx: &MemberDefinitionCtx<'_>,
        rctx: &ResolutionCtx<'_>,
    ) -> Option<Location> {
        let merged = crate::virtual_members::resolve_class_fully_cached(
            target_class,
            lookup.class_loader,
            &self.resolved_class_cache,
        );
        let described = virtual_member_for_hidden_at(
            &merged,
            lookup.member_name,
            is_method,
            mctx.access_kind == AccessKind::DoubleColon,
            mctx.subject,
            rctx,
        )?;
        let (name, kind) = match described {
            VirtualMember::Method(method) => (method.name, MemberKind::Method),
            VirtualMember::Property(property) => {
                // An Eloquent relation is read through the method declaring it.
                if let Some(PropertySource::Relationship { method, .. }) = &property.source {
                    let (declaring, fqn) =
                        Self::find_declaring_class(lookup_class, method, lookup.class_loader)?;
                    return self.declared_member_location(
                        lookup,
                        &fqn,
                        &declaring,
                        method,
                        MemberKind::Method,
                    );
                }
                (property.name, MemberKind::Property)
            }
        };
        if let Some((declaring, fqn)) =
            Self::find_virtual_member_declarer(lookup_class, &name, is_method, lookup.class_loader)
        {
            if let Some(offset) = declaring.doc_tag_offset(&name, kind.as_str()) {
                return self.location_in_class_file(&fqn, lookup.uri, lookup.content, |source| {
                    Self::member_offset_position(source, offset, kind)
                });
            }
            return self.declared_member_location(lookup, &fqn, &declaring, &name, kind);
        }
        let (search_name, declaring, fqn) = Self::resolve_laravel_search_name(
            target_class,
            lookup_class,
            &name,
            lookup.class_loader,
            Some(&self.resolved_class_cache),
        )?;
        let kind = Self::classify_member(&declaring, &search_name, lookup.access_hint)?;
        self.declared_member_location(lookup, &fqn, &declaring, &search_name, kind)
    }

    /// Look the member up on one candidate class of the subject.
    ///
    /// `target_class` is the candidate as resolved (possibly merged with
    /// its virtual members); `lookup_class` is the same class as declared.
    fn member_definition_on_candidate(
        &self,
        lookup: &MemberLookup<'_>,
        target_class: &ClassInfo,
        lookup_class: &ClassInfo,
    ) -> Option<Location> {
        let (uri, content) = (lookup.uri, lookup.content);

        // A trait `as` alias resolves to the original method name and
        // (optionally) the source trait.  Jump straight to the trait method:
        // the class may also declare a method with the original name
        // (`use Foo { foo as __foo; }` beside its own `foo()`), which
        // `find_declaring_class` would find instead.
        let (effective_name, alias_trait) =
            Self::resolve_trait_alias(target_class, lookup.member_name);
        if effective_name != lookup.member_name
            && let Some(location) =
                self.trait_alias_location(lookup, target_class, &effective_name, alias_trait)
        {
            return Some(location);
        }

        let is_model = extends_eloquent_model(lookup_class, lookup.class_loader);
        if is_model
            && let Some(location) =
                self.timestamp_constant_location(lookup, lookup_class, &effective_name)
        {
            return Some(location);
        }

        let (search_name, declaring_class, declaring_fqn) = Self::resolve_search_name(
            target_class,
            lookup_class,
            &effective_name,
            lookup.class_loader,
            Some(&self.resolved_class_cache),
        )
        .unwrap_or_else(|| {
            (
                effective_name.clone(),
                ClassInfo::clone(target_class),
                target_class.fqn().to_string(),
            )
        });

        if lookup.access_hint == MemberAccessHint::PropertyAccess
            && is_accessor_or_mutator_method(&declaring_class, &search_name)
            && let Some(location) = self.member_position_location(
                &declaring_fqn,
                uri,
                content,
                &declaring_class,
                &search_name,
                MemberKind::Method,
            )
        {
            return Some(location);
        }

        let member_kind = Self::classify_member(&declaring_class, &search_name, lookup.access_hint);

        if is_model {
            // Virtual attributes synthesised from $casts, $dates,
            // $attributes, $fillable, $guarded, $hidden, $visible and
            // $appends have no declaration; jump to the string literal in
            // the array instead.  An attribute is never called, so a
            // method call of the same name goes to the method or scope.
            if lookup.access_hint != MemberAccessHint::MethodCall
                && let Some(location) = self.eloquent_array_entry_location(
                    lookup,
                    &declaring_fqn,
                    &effective_name,
                    &declaring_class,
                )
            {
                return Some(location);
            }
            // `whereFlour()`, `whereKitchenId()` etc. are synthesised from
            // column names; jump to the column's entry.  A real method of
            // that name, such as a `scopeWhereEmail` scope, is what Laravel
            // calls instead, so it wins.
            if member_kind.is_none()
                && let Some(column) = where_property_method_to_column(&effective_name)
                && let Some(location) = self.eloquent_array_entry_location(
                    lookup,
                    &declaring_fqn,
                    &column,
                    lookup_class,
                )
            {
                return Some(location);
            }
        }

        self.declared_member_location(
            lookup,
            &declaring_fqn,
            &declaring_class,
            &search_name,
            member_kind?,
        )
    }

    /// The fallback when no candidate declares the member: retry on the
    /// first candidate without requiring the member to classify up front.
    fn member_definition_fallback(
        &self,
        lookup: &MemberLookup<'_>,
        target_class: &ClassInfo,
        fallback_class: &ClassInfo,
    ) -> Option<Location> {
        let (effective_name, alias_trait) =
            Self::resolve_trait_alias(target_class, lookup.member_name);

        if let Some(ref trait_name) = alias_trait
            && let Some(ref trait_info) = (lookup.class_loader)(Fqn::new(trait_name))
            && let Some(location) = self.member_position_location(
                trait_name,
                lookup.uri,
                lookup.content,
                trait_info,
                &effective_name,
                MemberKind::Method,
            )
        {
            return Some(location);
        }

        let Some((search_name, declaring_class, declaring_fqn)) = Self::resolve_search_name(
            target_class,
            fallback_class,
            &effective_name,
            lookup.class_loader,
            Some(&self.resolved_class_cache),
        ) else {
            // Last resort: an Eloquent attribute's array entry, for the
            // attribute itself or for a where{Property} method.
            if !extends_eloquent_model(fallback_class, lookup.class_loader) {
                return None;
            }
            let fqn = fallback_class.fqn();
            return where_property_method_to_column(&effective_name)
                .and_then(|column| {
                    self.eloquent_array_entry_location(lookup, &fqn, &column, fallback_class)
                })
                .or_else(|| {
                    if lookup.access_hint == MemberAccessHint::MethodCall {
                        return None;
                    }
                    self.eloquent_array_entry_location(
                        lookup,
                        &fqn,
                        &effective_name,
                        fallback_class,
                    )
                });
        };

        let member_kind =
            Self::classify_member(&declaring_class, &search_name, lookup.access_hint)?;
        self.declared_member_location(
            lookup,
            &declaring_fqn,
            &declaring_class,
            &search_name,
            member_kind,
        )
    }

    /// Locate a member once its declaring class and kind are known: a
    /// macro's registration site, the declaration in the class's file, or
    /// a synthetic object shape's docblock key.
    fn declared_member_location(
        &self,
        lookup: &MemberLookup<'_>,
        declaring_fqn: &str,
        declaring_class: &ClassInfo,
        search_name: &str,
        member_kind: MemberKind,
    ) -> Option<Location> {
        // A macro method has no declaration in the declaring class's own
        // file; jump to its `::macro('name', ...)` registration instead.
        if member_kind == MemberKind::Method
            && let Some(location) =
                self.macro_definition_location(declaring_class.fqn().as_str(), search_name)
        {
            return Some(location);
        }

        if let Some(location) = self.member_position_location(
            declaring_fqn,
            lookup.uri,
            lookup.content,
            declaring_class,
            search_name,
            member_kind,
        ) {
            return Some(location);
        }

        // Synthetic `__object_shape` classes have no backing file.  Search
        // the current file's docblocks for an `object{…}` annotation that
        // contains the property key.
        if declaring_fqn == "__object_shape" {
            return self.object_shape_property_location(
                lookup.uri,
                lookup.content,
                search_name,
                lookup.cursor_offset,
            );
        }
        None
    }

    /// Jump to the trait method an `as` alias names, through the trait the
    /// alias qualifies (`TraitA::method as alias`) or else the used trait
    /// that declares the original method.
    fn trait_alias_location(
        &self,
        lookup: &MemberLookup<'_>,
        target_class: &ClassInfo,
        effective_name: &str,
        alias_trait: Option<String>,
    ) -> Option<Location> {
        let alias_trait = alias_trait.map(|name| atom(&name));
        let trait_names = alias_trait
            .as_ref()
            .map_or(target_class.used_traits.as_slice(), std::slice::from_ref);
        let (trait_info, trait_name, method_name) =
            Self::find_aliased_trait_method(trait_names, effective_name, lookup.class_loader, 0)?;
        Self::classify_member(&trait_info, &method_name, lookup.access_hint)?;
        self.member_position_location(
            &trait_name,
            lookup.uri,
            lookup.content,
            &trait_info,
            &method_name,
            MemberKind::Method,
        )
    }

    /// Look up a member's declaration position given its declaring class
    /// and FQN, bundling the `find_class_file_content` → `find_member_position`
    /// → `point_location` sequence shared by every member-position lookup
    /// in this module.
    pub(crate) fn member_position_location(
        &self,
        declaring_fqn: &str,
        uri: &str,
        content: &str,
        declaring_class: &ClassInfo,
        search_name: &str,
        member_kind: MemberKind,
    ) -> Option<Location> {
        self.location_in_class_file(declaring_fqn, uri, content, |source| {
            Self::find_member_position(source, search_name, member_kind, declaring_class)
        })
    }

    /// The location `find` picks in the source of the file that declares
    /// `declaring_fqn`, unless that is an embedded stub.
    fn location_in_class_file(
        &self,
        declaring_fqn: &str,
        uri: &str,
        content: &str,
        find: impl FnOnce(&str) -> Option<Position>,
    ) -> Option<Location> {
        let (class_uri, class_content) =
            self.find_class_file_content(declaring_fqn, uri, content)?;
        if crate::stubs::is_embedded_stub_uri(&class_uri) {
            return None;
        }
        let member_position = find(&class_content)?;
        let parsed_uri = crate::util::parse_url(&class_uri)?;
        Some(point_location(parsed_uri, member_position))
    }

    /// Look up a synthetic `__object_shape` property's position in the
    /// current file's docblocks.
    fn object_shape_property_location(
        &self,
        uri: &str,
        content: &str,
        search_name: &str,
        cursor_offset: u32,
    ) -> Option<Location> {
        let position = Self::find_object_shape_property_position(
            content,
            search_name,
            Some(cursor_offset as usize),
        )?;
        let parsed_uri = crate::util::parse_url(uri)?;
        Some(point_location(parsed_uri, position))
    }

    /// Resolve `effective_name` on `lookup_class` through the shared
    /// virtual-member fallback cascade: the member itself, the `scopeXxx`
    /// convention, a scope method injected onto an Eloquent Builder, an
    /// accessor/mutator method, a `*_count` relationship method, and a
    /// Laravel Builder-forwarded method. `target_class` is the original
    /// (possibly merged) candidate class, used by the Builder/relationship
    /// checks that need generic args or virtual methods not present on the
    /// raw `lookup_class`.
    ///
    /// Returns `None` when none of these resolve, leaving the caller to
    /// decide its own fallback.
    fn resolve_search_name(
        target_class: &ClassInfo,
        lookup_class: &ClassInfo,
        effective_name: &str,
        class_loader: &ResolvedClassLoader<'_>,
        cache: Option<&ResolvedClassCache>,
    ) -> Option<(String, ClassInfo, String)> {
        if let Some((cls, fqn)) =
            Self::find_declaring_class(lookup_class, effective_name, class_loader)
        {
            return Some((effective_name.to_string(), cls, fqn));
        }

        if let Some(found) = Self::resolve_laravel_search_name(
            target_class,
            lookup_class,
            effective_name,
            class_loader,
            cache,
        ) {
            return Some(found);
        }

        // A call on a Prophecy `ObjectProphecy<Foo>` names `Foo`'s method.
        crate::prophecy::revealed_classes(target_class, class_loader)
            .iter()
            .find_map(|mocked| Self::find_declaring_class(mocked, effective_name, class_loader))
            .map(|(cls, fqn)| (effective_name.to_string(), cls, fqn))
    }

    // ─── Member Access Context Extraction ───────────────────────────────────

    /// Extract the subject and access kind for the member access under
    /// the cursor.
    ///
    /// Consults the precomputed symbol map (O(log n) lookup).
    ///
    /// Returns `(subject, AccessKind)` or `None` if the cursor is not on
    /// the RHS of a member access operator.
    pub(crate) fn lookup_member_access_context(
        &self,
        uri: &str,
        content: &str,
        position: Position,
    ) -> Option<(String, AccessKind)> {
        let offset = position_to_offset(content, position);

        if let Some(result) = self.member_access_from_symbol_map(uri, content, offset) {
            return Some(result);
        }
        // Retry with offset − 1 for the end-of-token edge case (cursor
        // right after the last character of the member name).
        if offset > 0
            && let Some(result) = self.member_access_from_symbol_map(uri, content, offset - 1)
        {
            return Some(result);
        }

        None
    }

    /// Look up a `MemberAccess` symbol at `offset` in the symbol map and
    /// convert it to the `(subject, AccessKind)` pair expected by callers.
    fn member_access_from_symbol_map(
        &self,
        uri: &str,
        content: &str,
        offset: u32,
    ) -> Option<(String, AccessKind)> {
        let map = self.symbol_map_for(uri)?;
        let source = map.source(content)?;
        let span = map.lookup(offset)?;
        match &span.kind {
            crate::symbol_map::SymbolKind::MemberAccess {
                subject_text,
                is_static,
                ..
            } => {
                let access_kind = AccessKind::of_member_access(*is_static);
                Some((subject_text.as_str(source).to_string(), access_kind))
            }
            _ => None,
        }
    }

    // ─── Member Classification ──────────────────────────────────────────────

    /// The kind of member `member_name` names on `class` when nothing says
    /// which (`@see Foo::bar`): the kind of the one member go-to-definition
    /// goes to.
    ///
    /// Returns `None` when no class in the hierarchy declares the name.
    pub(crate) fn bare_member_kind(
        class: &ClassInfo,
        member_name: &str,
        class_loader: &ResolvedClassLoader<'_>,
    ) -> Option<MemberKind> {
        if Self::resolve_trait_alias(class, member_name).0 != member_name {
            return Some(MemberKind::Method);
        }
        let (declaring, _) = Self::find_declaring_class(class, member_name, class_loader)?;
        if is_accessor_or_mutator_method(&declaring, member_name) {
            return Some(MemberKind::Method);
        }
        Self::classify_member(&declaring, member_name, MemberAccessHint::PropertyAccess)
    }

    /// Determine the kind of member (method, property, or constant) by
    /// checking the class's parsed information.
    ///
    /// Also checks `@method` and `@property` tags in the class's deferred
    /// docblock, since those are no longer parsed eagerly into
    /// `ClassInfo.methods` / `ClassInfo.properties`.
    ///
    /// Returns `None` if the member is not found in the class.
    fn classify_member(
        class: &ClassInfo,
        member_name: &str,
        hint: MemberAccessHint,
    ) -> Option<MemberKind> {
        let has_method = class.has_method(member_name);
        let has_property = class.properties.iter().any(|p| p.name == member_name);
        let has_constant = class.constants.iter().any(|c| c.name == member_name);

        // Also check the deferred class docblock for @method / @property
        // tags that are no longer in the parsed members.
        let (has_virtual_method, has_virtual_property) =
            Self::has_docblock_virtual_member(class, member_name);

        match hint {
            MemberAccessHint::PropertyAccess => {
                // Prefer property/constant over method when there's no `()`.
                if has_property || has_virtual_property {
                    return Some(MemberKind::Property);
                }
                if has_constant {
                    return Some(MemberKind::Constant);
                }
                if has_method || has_virtual_method {
                    return Some(MemberKind::Method);
                }
            }
            MemberAccessHint::ConstantAccess => {
                if has_constant {
                    return Some(MemberKind::Constant);
                }
                if has_property || has_virtual_property {
                    return Some(MemberKind::Property);
                }
                if has_method || has_virtual_method {
                    return Some(MemberKind::Method);
                }
            }
            MemberAccessHint::MethodCall => {
                // Prefer method when followed by `()`.
                if has_method || has_virtual_method {
                    return Some(MemberKind::Method);
                }
                if has_property || has_virtual_property {
                    return Some(MemberKind::Property);
                }
                if has_constant {
                    return Some(MemberKind::Constant);
                }
            }
            MemberAccessHint::Unknown => {
                // Default order: method, property, constant.
                if has_method || has_virtual_method {
                    return Some(MemberKind::Method);
                }
                if has_property || has_virtual_property {
                    return Some(MemberKind::Property);
                }
                if has_constant {
                    return Some(MemberKind::Constant);
                }
            }
        }
        None
    }

    /// Check if a class's docblock declares `@method` or `@property` tags
    /// for the given member name.
    ///
    /// Returns `(has_method, has_property)`.
    fn has_docblock_virtual_member(class: &ClassInfo, member_name: &str) -> (bool, bool) {
        let has_method = class.doc_methods().iter().any(|m| m.name == member_name);
        let has_property = class
            .doc_properties()
            .iter()
            .any(|prop| prop.name == member_name);

        (has_method, has_property)
    }
}
