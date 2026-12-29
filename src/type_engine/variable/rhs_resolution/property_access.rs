//! Property and class-constant access (`$this->prop`, `$obj?->prop`,
//! `Foo::$prop`, `Foo::BAR`) resolution: resolves the member's type, plus the
//! `find_*_this_property_assignment*` scanners that narrow a property's
//! type from its last assignment in the enclosing method when the
//! assigned type is narrower than the declared one (or the property is
//! untyped).

use std::collections::HashSet;
use std::sync::Arc;

use mago_span::HasSpan;
use mago_syntax::cst::*;

use crate::atom::{Atom, atom, bytes_to_str};
use crate::class_lookup::{Fqn, ResolvedClassLoader};
use crate::parser::with_parsed_program;
use crate::php_type::{PhpType, TypeKind};
use crate::types::{ClassInfo, ResolvedType};

use crate::type_engine::resolver::VarResolutionCtx;
use crate::type_engine::variable::closure_resolution::with_calling_scope_of;

use super::nullsafe::ReceiverNullability;
use super::scope_reads::no_this_outside_walk;
use super::{resolve_rhs_expression, resolved_type_with_lookup};

/// A class constant or enum case read, `Foo::BAR`.
///
/// A constant named at runtime rather than spelled out is a member no
/// static lookup can find — see `runtime_named_member_type`.
pub(super) fn resolve_class_constant_read(
    cca: &ClassConstantAccess<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    match &cca.constant {
        ClassLikeConstantSelector::Identifier(ident) => {
            class_constant_access_type(cca, bytes_to_str(ident.value), ctx)
        }
        _ => super::runtime_named_member_type(),
    }
}

/// A static property read, `Foo::$prop`.
///
/// `Cls::$prop` writes its property name as a variable token, so only an
/// indirect one (`Cls::${$name}`) is named at runtime — see
/// `runtime_named_member_type`.
pub(super) fn resolve_static_property_read(
    spa: &StaticPropertyAccess<'_>,
    ctx: &VarResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    match &spa.property {
        Variable::Direct(dv) => {
            let name = bytes_to_str(dv.name);
            static_property_type(spa, name.strip_prefix('$').unwrap_or(name), ctx)
        }
        _ => super::runtime_named_member_type(),
    }
}

/// Resolve a property's type to `Vec<ResolvedType>`, preserving the
/// property's type hint string in each result.
///
/// When the property type is a scalar (e.g. `string`, `int`) and
/// `type_hint_to_classes_typed` returns no `ClassInfo`, a type-string-only
/// `ResolvedType` is produced so that the type information is not lost.
///
/// `templates` stands in for the owner's templates the type names, for a
/// read through `$this` (see [`class_template_markers`]).
///
/// The scope the read runs in decides whether an instance read
/// (`$obj->prop`) reaches a non-public property or goes through `__get`, and
/// which class's private property it reaches.
///
/// [`class_template_markers`]: crate::type_engine::variable::resolution::class_template_markers
fn resolve_property_with_hint(
    prop_name: &str,
    owner: &ClassInfo,
    templates: Option<&std::collections::HashMap<String, PhpType>>,
    is_static: bool,
    ctx: &VarResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    let all_classes = ctx.file.all_classes;
    let class_loader = ctx.file.class_loader;
    let read_type = if is_static {
        crate::inheritance::resolve_static_property_read_type
    } else {
        crate::inheritance::resolve_property_read_type
    };
    let type_hint = with_calling_scope_of(ctx, |scope| {
        read_type(owner, prop_name, scope, class_loader)
    });
    let type_hint = match type_hint {
        Some(read) if !is_static => Some(
            crate::type_engine::variable::forward_walk::join_assigned_to_inferred(
                read,
                ctx.file.backend,
                owner,
                prop_name,
                class_loader,
            ),
        ),
        hint => hint,
    };
    let type_hint = match (type_hint, templates) {
        (Some(hint), Some(templates)) if !templates.is_empty() => Some(hint.substitute(templates)),
        (hint, _) => hint,
    };
    let resolved = match &type_hint {
        Some(hint) => crate::type_engine::type_resolution::type_hint_to_classes_typed(
            hint,
            &owner.fqn(),
            all_classes,
            class_loader,
        ),
        None => Vec::new(),
    };
    if resolved.is_empty() {
        // The property has a type hint but no matching class was
        // found (e.g. `list<Widget>`, `int`, `array{name: string}`).
        // Return a type-string-only entry so the type information
        // is not lost.
        return match type_hint {
            Some(hint) => {
                vec![resolved_type_with_lookup(hint, all_classes, class_loader)]
            }
            _ => vec![],
        };
    }
    match type_hint {
        Some(hint) => ResolvedType::from_classes_with_hint(resolved, hint),
        None => ResolvedType::from_classes(resolved),
    }
}

/// Class constant / enum case access: `Foo::BAR`.  Resolve the class and
/// check whether the constant is an enum case (→ that case of the enum)
/// or a class constant (→ the type it holds).  `Foo::class` is the
/// class's name.
fn class_constant_access_type(
    cca: &ClassConstantAccess<'_>,
    const_name: &str,
    ctx: &VarResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    let current_class_fqn = ctx.current_class.fqn();
    let all_classes = ctx.file.all_classes;
    let class_loader = ctx.file.class_loader;
    let is_class_fetch = crate::parser::is_class_fetch(cca);

    let target_classes = match ctx.written_names().static_receiver_class_name(cca.class) {
        Some(class_name) => {
            let resolved_name = class_name.strip_prefix('\\').unwrap_or(&class_name);
            let resolved_typed = PhpType::named(atom(resolved_name));
            let target_classes = crate::type_engine::type_resolution::type_hint_to_classes_typed(
                &resolved_typed,
                &current_class_fqn,
                all_classes,
                class_loader,
            );

            // The magic `::class` constant yields the fully-qualified name
            // of the class as a `class-string<T>`. Resolving it to a plain
            // `string` would discard the class identity, so downstream
            // consumers (array element inference, `??` fallbacks, and
            // `class-string<object>` parameters) keep the concrete class.
            if is_class_fetch {
                // The identifier is spelled as the source writes it, which
                // for a name reached through a namespace import
                // (`Support\Pen` behind `use App\Support;`) is neither the
                // FQCN nor resolvable on its own once the class-string
                // leaves this file's context.  Prefer the resolved class.
                let name = match target_classes.first() {
                    Some(cls) => cls.fqn(),
                    None => atom(resolved_name),
                };
                // A written name, `self` and `parent` each name one class,
                // so the constant is exactly that class's name. `static`
                // is whichever subclass the call was made on, and a
                // trait's `self` whichever class uses the trait, which is
                // only one when a single class does.
                let names_one_class = match cca.class {
                    Expression::Static(_) => false,
                    Expression::Self_(_) => {
                        ctx.current_class.kind != crate::types::ClassLikeKind::Trait
                            || name != current_class_fqn
                    }
                    _ => true,
                };
                let ty = if names_one_class {
                    PhpType::class_name_literal(name)
                } else if matches!(cca.class, Expression::Static(_)) {
                    PhpType::class_string(Some(PhpType::static_type(name)))
                } else {
                    PhpType::class_string(Some(PhpType::named(name)))
                };
                return vec![ResolvedType::from_type_string(ty)];
            }
            target_classes
        }
        // `$value::class` / `$value::CONST` (PHP 8.0+): the class is
        // whatever the expression holds.
        None => {
            if is_class_fetch && let Some(name) = string_literal_class_fetch(cca.class) {
                return vec![ResolvedType::from_type_string(
                    PhpType::literal_string_value(name),
                )];
            }
            if is_class_fetch {
                return class_fetch_on_value(&resolve_rhs_expression(cca.class, ctx));
            }
            classes_held_by(cca.class, ctx)
        }
    };

    // Search local classes first.  If the constant is not found, resolve
    // via full inheritance merging so that constants from parent classes
    // are visible (e.g. `self::PARENT_CONST` in a subclass).
    let merged_classes: Vec<Arc<ClassInfo>>;
    let all_candidates: &[Arc<ClassInfo>] = if target_classes
        .iter()
        .any(|cls| cls.constants.iter().any(|c| c.name == const_name))
    {
        &target_classes
    } else {
        merged_classes = target_classes
            .iter()
            .map(|cls| {
                crate::virtual_members::resolve_class_fully_maybe_cached(
                    cls,
                    class_loader,
                    ctx.resolved_class_cache,
                )
            })
            .collect();
        &merged_classes
    };

    for cls in all_candidates {
        // An enum case is its own type, which reads as the enum it is
        // one of wherever only the class matters.
        if let Some(c) = cls.constants.iter().find(|c| c.name == const_name) {
            if c.is_enum_case {
                return vec![ResolvedType::from_both_arc(
                    PhpType::enum_case(cls.fqn(), c.name),
                    Arc::clone(cls),
                )];
            }
            if let Some(ts) = crate::type_engine::call_resolution::class_constant_type(
                cls,
                const_name,
                &ctx.as_resolution_ctx(),
            ) {
                let resolved = crate::type_engine::type_resolution::type_hint_to_classes_typed(
                    &ts,
                    &current_class_fqn,
                    all_classes,
                    class_loader,
                );
                if !resolved.is_empty() {
                    return ResolvedType::from_classes_with_hint(resolved, ts);
                }
                return vec![ResolvedType::from_type_string(ts)];
            }
        }
    }
    vec![]
}

/// The classes a value used as a static receiver (`$value::X`) names: the
/// class of an object it holds, else the classes a class-string it holds
/// names.
fn classes_held_by(value: &Expression<'_>, ctx: &VarResolutionCtx<'_>) -> Vec<Arc<ClassInfo>> {
    let held = resolve_rhs_expression(value, ctx);
    let mut classes: Vec<Arc<ClassInfo>> = Vec::new();
    for rt in &held {
        if let Some(cls) = &rt.class_info
            && !classes.iter().any(|c| c.fqn() == cls.fqn())
        {
            classes.push(Arc::clone(cls));
        }
    }
    if classes.is_empty() {
        classes =
            crate::type_engine::variable::class_string_resolution::classes_named_by(&held, ctx);
    }
    classes
}

/// Static property access: `self::$prop`, `static::$prop`, `Foo::$prop`,
/// `$object::$prop`.
fn static_property_type(
    spa: &StaticPropertyAccess<'_>,
    prop_name: &str,
    ctx: &VarResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    let target_classes = match ctx.written_names().static_receiver_class_name(spa.class) {
        Some(class_name) => {
            let resolved_name = class_name.strip_prefix('\\').unwrap_or(&class_name);
            let resolved_typed = PhpType::named(atom(resolved_name));
            crate::type_engine::type_resolution::type_hint_to_classes_typed(
                &resolved_typed,
                &ctx.current_class.fqn(),
                ctx.file.all_classes,
                ctx.file.class_loader,
            )
        }
        // `$object::$prop` / `$className::$prop`: the class is whatever
        // the expression holds.
        None => classes_held_by(spa.class, ctx),
    };
    // `self::`, `static::`, and `parent::` all forward late static
    // binding, so a property typed `static` stays open; an explicit
    // `ClassName::` pins the class, collapsing it just like a fixed
    // method call (see `lsb_class_for_call`).
    let forwards_lsb = matches!(
        spa.class,
        Expression::Self_(_) | Expression::Static(_) | Expression::Parent(_)
    );
    for cls in &target_classes {
        let resolved = resolve_property_with_hint(prop_name, cls, None, true, ctx);
        if !resolved.is_empty() {
            return resolved
                .into_iter()
                .map(|mut rt| {
                    if !forwards_lsb {
                        rt.type_string = rt.type_string.replace_self_bound(&cls.fqn(), None);
                    }
                    // A declaration that reads a constant (`int-mask-of<self::FLAG_*>`,
                    // `key-of<self::TABLE>`) is finished here, as for an instance
                    // property.
                    if let Some(evaluated) =
                        crate::type_engine::call_resolution::evaluate_constant_operands(
                            &rt.type_string,
                            &ctx.as_resolution_ctx(),
                        )
                    {
                        rt.type_string = evaluated;
                    }
                    rt
                })
                .collect();
        }
    }
    vec![]
}

/// Instance property access, `$obj->prop` or `$obj?->prop`: what the read
/// is known to hold here when it is narrower than the declaration, else the
/// declared type on each class the receiver can be.
///
/// The result is what the property holds on a receiver that is set.  It
/// comes with whether the receiver can be `null`, for the caller to fold in
/// what a `?->` makes of that.
///
/// A `Some(receiver)` is what `object` resolved to, which skips resolving
/// it: that is how a member chain is walked outward from its base without
/// recursing into each link (see `resolve_member_chain`).  It is only ever
/// given for an `object` that is itself a link of the chain.
pub(super) fn instance_property_type(
    object: &Expression<'_>,
    prop_name: &str,
    receiver: Option<Vec<ResolvedType>>,
    ctx: &VarResolutionCtx<'_>,
) -> (Vec<ResolvedType>, ReceiverNullability) {
    let receiver = match receiver {
        Some(resolved) => PropertyReceiver::holding(resolved),
        None => {
            if let Some(narrowed) = narrowed_property_read(object, prop_name, ctx) {
                return (narrowed, ReceiverNullability::Never);
            }
            PropertyReceiver::of(object, prop_name, ctx)
        }
    };
    if let Some(literals) = receiver.enum_case_property_literals(prop_name) {
        let resolved = vec![ResolvedType::from_type_string(literals)];
        return (resolved, receiver.nullability);
    }
    let resolved = receiver.declared_property_types(prop_name, ctx);
    (resolved, receiver.nullability)
}

/// What a read of `prop_name` on `object` is known to hold here, more
/// precisely than the property's declaration: the literal an enum case's
/// `->value` or `->name` is, or what `$this->prop` was last assigned in
/// the enclosing method.
fn narrowed_property_read(
    object: &Expression<'_>,
    prop_name: &str,
    ctx: &VarResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    let class_loader = ctx.file.class_loader;

    // ── `Enum::CASE->value` / `Enum::CASE->name` ────────
    if let Expression::Access(Access::ClassConstant(cca)) = object
        && let ClassLikeConstantSelector::Identifier(case) = &cca.constant
        && let Some(enum_name) = ctx.written_names().static_receiver_class_name(cca.class)
        && let Some(enum_cls) = class_loader(Fqn::new(&enum_name))
        && let Some(literal) = crate::type_engine::call_resolution::enum_case_property_literal(
            &enum_cls,
            bytes_to_str(case.value),
            prop_name,
        )
    {
        return Some(vec![ResolvedType::from_type_string(literal)]);
    }

    // ── $this->prop assignment narrowing ────────────────
    // When the object is `$this`, check if there is an assignment to
    // `$this->propName` before the cursor in the current method.  If so,
    // use the assigned value's type — but ONLY when it is narrower (a
    // subtype of) the declared property type.  This handles patterns
    // like:
    //   $this->mock = $this->createMock(Foo::class);
    //   new Bar($this->mock); // mock is MockObject&Foo
    //
    // We reject widening assignments (e.g. narrowed type is `object` but
    // declared type is `Foo`) to avoid losing declared type information.
    //
    // A property that only exists through `__set` / `__get` is excluded:
    // the setter is free to transform, reroute, or drop the value, so the
    // assignment says nothing about what a later read returns.  So is one
    // with hooks, whose `get` hook decides what a read returns.  Where
    // there is no `$this`, what the method around it assigned is not there
    // to read.
    let Expression::Variable(Variable::Direct(dv)) = object else {
        return None;
    };
    if dv.name != b"$this"
        || ctx.without_this
        || crate::virtual_members::property_write_is_magic(
            ctx.current_class,
            prop_name,
            class_loader,
            ctx.resolved_class_cache,
        )
        || ctx
            .current_class
            .properties
            .iter()
            .any(|p| p.name == prop_name && p.has_hooks)
    {
        return None;
    }
    let narrowed = try_resolve_this_property_from_assignment(prop_name, ctx);
    // Outside a walk the code around the read says whether it has a
    // `$this`: a static closure written after the assignment has none.
    if narrowed.is_empty() || no_this_outside_walk(object, ctx) {
        return None;
    }
    // Look up the declared property type so we can verify the narrowed
    // type is actually narrower.  With no declared type (an untyped
    // property, whatever was read off its assignments) the narrowed type is the best we have; one wider than
    // declared falls through to normal property type resolution.
    let declared_type =
        crate::class_lookup::find_class_by_fqn(ctx.file.all_classes, &ctx.current_class.fqn())
            .filter(|cls| {
                !crate::inheritance::property_type_is_inferred(cls, prop_name, class_loader)
            })
            .and_then(|cls| {
                crate::inheritance::resolve_property_type_hint(cls, prop_name, class_loader)
            });
    match declared_type {
        Some(declared)
            if !narrowed
                .iter()
                .all(|rt| fits_declared_type(&rt.type_string, &declared, class_loader)) =>
        {
            None
        }
        Some(declared) => Some(crate::mock_methods::with_declared_mocked_class(
            narrowed,
            &declared,
            ctx.file.all_classes,
            class_loader,
        )),
        None => Some(narrowed),
    }
}

/// Whether a type assigned to a property is a subtype of its declared
/// type.  Structural subtyping first, then the nominal class hierarchy.
fn fits_declared_type(
    assigned: &PhpType,
    declared: &PhpType,
    class_loader: &ResolvedClassLoader<'_>,
) -> bool {
    // Structural check covers scalars, unions, intersections, nullable,
    // generic, etc.
    if assigned.is_subtype_of(declared) {
        return true;
    }
    // Nominal check: if both are class-like, walk the class hierarchy.
    if let Some(assigned_base) = assigned.base_name()
        && let Some(cls) = class_loader(Fqn::new(assigned_base))
        && let Some(declared_base) = declared.base_name()
    {
        return crate::class_lookup::is_subtype_of(&cls, declared_base, class_loader);
    }
    // Intersection types: if any member satisfies the declared type, the
    // intersection does too.
    if let TypeKind::Intersection(members) = assigned.kind() {
        return members
            .iter()
            .any(|m| fits_declared_type(m, declared, class_loader));
    }
    false
}

/// The classes a property read's receiver can be, and what the read
/// needs to know about the receiver beyond them.
struct PropertyReceiver {
    owners: Vec<Arc<ClassInfo>>,
    /// Whether late static binding is still open on the receiver, as for a
    /// method call (see `lsb_class_for_call`): `$this`, or a receiver that
    /// is itself a bound `static(X)`, keeps a property typed `static`
    /// open; any other receiver fixes it to the class it names.
    lsb_open: bool,
    /// Whether the receiver is `$this`.
    is_this: bool,
    nullability: ReceiverNullability,
    /// The enum cases the receiver is, when it is nothing but cases: each
    /// one's enum and the case's name.
    enum_cases: Option<Vec<(Arc<ClassInfo>, Atom)>>,
    /// Whether the owners are the parts of one intersection, every one of
    /// which the receiver is at once, rather than alternatives.
    intersection: bool,
}

impl PropertyReceiver {
    /// A receiver nothing is known about yet.
    fn unknown() -> Self {
        Self {
            owners: Vec::new(),
            lsb_open: false,
            is_this: false,
            nullability: ReceiverNullability::Never,
            enum_cases: None,
            intersection: false,
        }
    }

    /// A receiver that resolved to `resolved`.
    fn holding(resolved: Vec<ResolvedType>) -> Self {
        let mut receiver = Self::unknown();
        receiver.owners = receiver.classes_of(resolved);
        receiver
    }

    /// Resolve the receiver `object` of a read of `prop_name`.
    fn of(object: &Expression<'_>, prop_name: &str, ctx: &VarResolutionCtx<'_>) -> Self {
        let mut receiver = Self::unknown();
        receiver.owners = match object {
            Expression::Variable(Variable::Direct(dv))
                if dv.name == b"$this" && ctx.without_this =>
            {
                Vec::new()
            }
            Expression::Variable(Variable::Direct(dv)) if dv.name == b"$this" => {
                receiver.lsb_open = true;
                receiver.is_this = true;
                // An enum's `$this` narrowed to some of its cases
                // (`if ($this === self::None) { return; }`) reads only
                // those cases' names and values.
                let narrowed = match ctx.match_arm_narrowing.get("$this") {
                    Some(overridden) => overridden.clone(),
                    None => ctx
                        .scope_var_resolver
                        .map(|resolver| resolver("$this"))
                        .unwrap_or_default(),
                };
                receiver.enum_cases = held_enum_cases(&narrowed);
                this_property_owners(prop_name, ctx)
            }
            Expression::Variable(Variable::Direct(dv)) => {
                let var = bytes_to_str(dv.name);
                // Check match-arm narrowing override first.
                if let Some(overridden) = ctx.match_arm_narrowing.get(var).cloned() {
                    receiver.classes_of(overridden)
                } else {
                    // When a scope_var_resolver is available (forward-walker
                    // RHS resolution), try it first so we read from the
                    // in-progress ScopeState instead of the diagnostic
                    // scope cache or backward scanner.
                    let from_scope = match ctx.scope_var_resolver {
                        Some(resolver) if var.starts_with('$') => resolver(var),
                        Some(resolver) => resolver(&format!("${var}")),
                        None => vec![],
                    };
                    let classes = receiver.classes_of(from_scope);
                    if !classes.is_empty() {
                        classes
                    } else {
                        receiver.classes_of(crate::type_engine::resolver::resolve_target_classes(
                            var,
                            crate::types::AccessKind::Arrow,
                            &ctx.as_resolution_ctx(),
                        ))
                    }
                }
            }
            // Handle non-variable object expressions like
            // `(new Canvas())->easel`, `getService()->prop`, or
            // `SomeClass::make()->prop` by recursively resolving the
            // expression type.
            _ => return Self::holding(resolve_rhs_expression(object, ctx)),
        };
        receiver
    }

    /// The classes `resolved` names, noting what it says about the
    /// receiver's nullability and late static binding.
    fn classes_of(&mut self, resolved: Vec<ResolvedType>) -> Vec<Arc<ClassInfo>> {
        if !resolved.is_empty() {
            self.nullability = ReceiverNullability::of(&resolved);
        }
        self.enum_cases = held_enum_cases(&resolved);
        self.intersection = resolved.len() > 1
            && matches!(resolved[0].type_string.kind(), TypeKind::Intersection(_))
            && resolved
                .iter()
                .all(|rt| rt.type_string == resolved[0].type_string);
        self.lsb_open |= resolved.iter().any(|rt| {
            matches!(
                rt.type_string.kind(),
                TypeKind::StaticType(..) | TypeKind::ThisType(..)
            )
        });
        ResolvedType::into_arced_classes(resolved)
    }

    /// What a `->name` or `->value` read gives on a receiver that is only
    /// enum cases: the names or backing values of exactly those cases.
    fn enum_case_property_literals(&self, prop_name: &str) -> Option<PhpType> {
        if !matches!(prop_name, "name" | "value") {
            return None;
        }
        let mut literals: Vec<PhpType> = Vec::new();
        for (enum_cls, case) in self.enum_cases.as_ref()? {
            let literal = crate::type_engine::call_resolution::enum_case_property_literal(
                enum_cls, case, prop_name,
            )?;
            if !literals.contains(&literal) {
                literals.push(literal);
            }
        }
        match literals.len() {
            0 => None,
            1 => literals.pop(),
            _ => Some(PhpType::union(literals)),
        }
    }

    /// The declared type of `prop_name` on each class the receiver can be,
    /// without duplicates.
    fn declared_property_types(
        &self,
        prop_name: &str,
        ctx: &VarResolutionCtx<'_>,
    ) -> Vec<ResolvedType> {
        let mut all_resolved: Vec<ResolvedType> = Vec::new();
        for owner in &self.owners {
            // `$this` holds the templates the instance at hand was created
            // with, as for a method call on it.
            let templates = self
                .is_this
                .then(|| crate::type_engine::variable::resolution::class_template_markers(owner));
            let resolved =
                resolve_property_with_hint(prop_name, owner, templates.as_ref(), false, ctx);
            let resolved = with_assigned_classes(resolved, owner, prop_name, ctx);
            for mut rt in resolved {
                // A synthetic owner (`__object_shape`) leaves `self` to the
                // caller's context, as `replace_self_in_property_type` does.
                if !self.lsb_open && !owner.name.starts_with("__") {
                    rt.type_string = rt.type_string.replace_self_bound(&owner.fqn(), None);
                }
                // The receiver's generic arguments may be what finally lets
                // an operator in the declaration be read (`Data[value-of<T>]`
                // with `T` bound to an enum case).
                if let Some(evaluated) =
                    crate::type_engine::call_resolution::evaluate_constant_operands(
                        &rt.type_string,
                        &ctx.as_resolution_ctx(),
                    )
                {
                    rt.type_string = evaluated;
                }
                // The parts of an intersection share its type and differ
                // in their class.
                if !all_resolved.iter().any(|existing| {
                    existing.type_string == rt.type_string
                        && existing.class_info.as_ref().map(|c| c.fqn())
                            == rt.class_info.as_ref().map(|c| c.fqn())
                }) {
                    all_resolved.push(rt);
                }
            }
        }
        if self.intersection && all_resolved.len() > 1 {
            narrowest_of_intersection_parts(&mut all_resolved, ctx.file.class_loader);
        }
        all_resolved
    }
}

/// `declared`, the type a read of `prop_name` on `owner` has by its
/// declaration, joined by the classes the owner and its ancestors assign
/// to it when the declaration can hold an object but names no class.  A
/// property declared `object|bool` that a method sets to the order it was
/// handed reads as that order everywhere else too.
fn with_assigned_classes(
    mut declared: Vec<ResolvedType>,
    owner: &ClassInfo,
    prop_name: &str,
    ctx: &VarResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    use crate::type_engine::variable::forward_walk::{
        assigned_classes_of_vague_property, declares_no_class,
    };
    let vague = match declared.as_slice() {
        [] => None,
        types
            if types
                .iter()
                .all(|rt| rt.class_info.is_none() && declares_no_class(Some(&rt.type_string))) =>
        {
            Some(ResolvedType::types_joined(types))
        }
        _ => return declared,
    };
    let assigned = assigned_classes_of_vague_property(
        ctx.file.backend,
        owner,
        prop_name,
        vague.as_ref(),
        ctx.file.class_loader,
    );
    if assigned.is_empty() {
        return declared;
    }
    let mut joined = assigned;
    for rt in declared.drain(..) {
        ResolvedType::push_unique(&mut joined, rt);
    }
    joined
}

/// Drop each property type another part of an intersection receiver
/// narrows. The value is every part at once, so its property holds what
/// each part declares together: a model reached through a many-to-many
/// relation is `Podcast&object{pivot: Pivot}`, and the `Subscription` the
/// model's own `$pivot` names is the pivot it has.
fn narrowest_of_intersection_parts(
    resolved: &mut Vec<ResolvedType>,
    class_loader: &ResolvedClassLoader<'_>,
) {
    use crate::class_lookup::is_subtype_of_typed;
    let keep: Vec<bool> = (0..resolved.len())
        .map(|index| {
            let wider = &resolved[index].type_string;
            !resolved.iter().enumerate().any(|(other, rt)| {
                other != index
                    && is_subtype_of_typed(&rt.type_string, wider, class_loader)
                    && !is_subtype_of_typed(wider, &rt.type_string, class_loader)
            })
        })
        .collect();
    crate::util::retain_by_mask(resolved, &keep);
}

/// The enum cases `resolved` holds, when every alternative it has is one,
/// each paired with the enum it belongs to.
fn held_enum_cases(resolved: &[ResolvedType]) -> Option<Vec<(Arc<ClassInfo>, Atom)>> {
    if resolved.is_empty() {
        return None;
    }
    let mut cases = Vec::new();
    for rt in resolved {
        let enum_cls = rt.class_info.as_ref()?;
        for member in rt.type_string.union_members() {
            let (_, case) = member.as_enum_case()?;
            cases.push((Arc::clone(enum_cls), atom(case)));
        }
    }
    Some(cases)
}

/// The classes whose `prop_name` a `$this->prop_name` read reaches: what
/// `$this` is where it is read (the current class, or what a closure
/// binding, a narrowing or an inline `@var` makes it) and, inside a trait,
/// the classes its users are guaranteed to be that declare it.
fn this_property_owners(prop_name: &str, ctx: &VarResolutionCtx<'_>) -> Vec<Arc<ClassInfo>> {
    // Read `$this` the way a member access on it is resolved, so a read
    // in an assignment or a loop sees the same owner as completion does.
    // A trait with a single user is read as that class.
    if ctx.current_class.kind != crate::types::ClassLikeKind::Trait
        || ctx.file.trait_host(ctx.current_class).is_some()
    {
        return ResolvedType::into_arced_classes(
            crate::type_engine::resolver::resolve_target_classes(
                "$this",
                crate::types::AccessKind::Arrow,
                &ctx.as_resolution_ctx(),
            ),
        );
    }
    let mut owners: Vec<Arc<ClassInfo>> =
        crate::class_lookup::find_class_by_fqn(ctx.file.all_classes, &ctx.current_class.fqn())
            .map(Arc::clone)
            .into_iter()
            .collect();
    // Inside a trait `$this` is also whatever the trait's users are
    // guaranteed to be, whose properties the trait's code reads like its
    // own.  A private one stays out of reach: the trait runs as part of a
    // class that only inherits it.  The walker seeds `$this` with those
    // bounds once per body, so read them from its scope rather than
    // searching the trait's users again for every property read.
    let bounds = if let Some(resolver) = ctx.scope_var_resolver {
        let trait_fqn = ctx.current_class.fqn();
        ResolvedType::into_arced_classes(resolver("$this"))
            .into_iter()
            .filter(|cls| cls.fqn() != trait_fqn)
            .collect()
    } else {
        crate::type_engine::trait_context::trait_this_bounds(
            ctx.current_class,
            ctx.file.all_classes,
            ctx.file.class_loader,
            ctx.file.backend,
        )
    };
    for bound in bounds {
        let merged = crate::virtual_members::resolve_class_fully_maybe_cached(
            &bound,
            ctx.file.class_loader,
            ctx.resolved_class_cache,
        );
        if merged
            .get_property(prop_name)
            .is_some_and(|p| p.visibility != crate::types::Visibility::Private)
        {
            owners.push(bound);
        }
    }
    // Neither the trait nor what all its users are declares the property,
    // so it can only be what each user declares on its own.
    let hosts = crate::type_engine::trait_context::trait_hosts_declaring_property(
        ctx.current_class,
        owners.iter().map(Arc::as_ref),
        prop_name,
        ctx.file.all_classes,
        ctx.file.class_loader,
        ctx.file.backend,
    );
    owners.extend(hosts);
    owners
}

/// The type of `$value::class` given the types `$value` holds:
/// `class-string<T>` for each object type `T`, and a bare `class-string`
/// for `object` or an object shape, whose class is unknown.
///
/// A non-object member (`null`, a scalar) throws at runtime rather than
/// producing a class name, so it contributes nothing.
/// `'Foo'::class` gives the string itself, without a leading `\`. PHP
/// accepts this only for a string written in the source: the same string
/// held in a variable throws a `TypeError`.
fn string_literal_class_fetch(mut expr: &Expression<'_>) -> Option<String> {
    while let Expression::Parenthesized(inner) = expr {
        expr = inner.expression;
    }
    let Expression::Literal(Literal::String(string)) = expr else {
        return None;
    };
    let value = bytes_to_str(string.value?);
    Some(value.strip_prefix('\\').unwrap_or(value).to_string())
}

fn class_fetch_on_value(held: &[ResolvedType]) -> Vec<ResolvedType> {
    let mut members: Vec<PhpType> = Vec::new();
    for rt in held {
        for member in rt.type_string.union_members() {
            let member = member.non_null_type().unwrap_or_else(|| member.clone());
            if !member.is_object_like() {
                continue;
            }
            let fetched = if member.is_object() || member.is_object_shape() {
                PhpType::class_string(None)
            } else {
                PhpType::class_string(Some(member))
            };
            if !members.contains(&fetched) {
                members.push(fetched);
            }
        }
    }
    if members.is_empty() {
        return vec![];
    }
    vec![ResolvedType::from_type_string(PhpType::union(members))]
}

/// Try to resolve `$this->propName` from a prior assignment in the
/// current method body.
///
/// Walks the parsed AST to find the enclosing method, then scans its
/// statements for the last unconditional `$this->propName = <expr>`
/// before the cursor.  If found, resolves `<expr>` and returns the
/// result.  Returns an empty vec when no assignment is found (caller
/// should fall back to the declared property type).
pub(super) fn try_resolve_this_property_from_assignment(
    prop_name: &str,
    ctx: &VarResolutionCtx<'_>,
) -> Vec<ResolvedType> {
    // Self-referencing assignments such as
    //   $this->prop = f($this->prop, ...);
    // read the same property on their own RHS.  Resolving that inner
    // read re-enters this function, whose "last assignment before the
    // cursor" search still finds the *same* assignment (the inner read
    // sits textually after the statement's start), producing unbounded
    // recursion.  Guard against re-entry on the same property with a
    // keyed visited-set: when the same `(class, prop)` is already being
    // resolved, return empty so the caller falls back to the declared
    // property type instead of recursing.
    thread_local! {
        static RESOLVING_THIS_PROP: std::cell::RefCell<HashSet<(Atom, Atom)>> =
            std::cell::RefCell::new(HashSet::new());
    }
    // Key on `(class, prop)` as interned atoms rather than a joined
    // `"Class::prop"` string: both halves are already interned, so the
    // tuple key allocates nothing per lookup and adds no new entries to
    // the global interner (the joined string would leak one entry per
    // distinct pair for the process lifetime).
    let key = (ctx.current_class.name, atom(prop_name));
    let newly_inserted = RESOLVING_THIS_PROP.with(|set| set.borrow_mut().insert(key));
    if !newly_inserted {
        // Same property is already mid-resolution: break the cycle.
        return Vec::new();
    }

    let result = with_parsed_program(
        ctx.file.content,
        "try_resolve_this_property_from_assignment",
        |program, _content| {
            // Find the RHS of the last `$this->propName = <expr>` in the
            // enclosing method body, before the cursor.
            let rhs_expr = find_this_property_assignment_in_toplevel(
                program.statements.iter(),
                prop_name,
                ctx.cursor_offset,
            );
            let Some(rhs_expr) = rhs_expr else {
                return Vec::new();
            };

            // Resolve the RHS expression with cursor set to the
            // assignment position so recursive resolution only sees
            // prior assignments.
            let rhs_ctx = ctx.with_cursor_offset(rhs_expr.span().start.offset);
            resolve_rhs_expression(rhs_expr, &rhs_ctx)
        },
    );

    RESOLVING_THIS_PROP.with(|set| {
        set.borrow_mut().remove(&key);
    });
    result
}

/// Search class-like members for a concrete method body containing `cursor_offset`,
/// then scan that body for the last `$this->propName = <expr>` assignment.
pub(super) fn find_property_assignment_in_members<'b>(
    members: impl Iterator<Item = &'b ClassLikeMember<'b>>,
    prop_name: &str,
    cursor_offset: u32,
) -> Option<&'b Expression<'b>> {
    let block = crate::util::find_enclosing_method_block_in_members(members, cursor_offset)?;
    find_last_this_property_assignment(block.statements.iter(), prop_name, cursor_offset)
}

/// Walk top-level statements to find the enclosing method, then scan
/// its body for the last `$this->propName = <expr>` before the cursor.
pub(super) fn find_this_property_assignment_in_toplevel<'b>(
    statements: impl Iterator<Item = &'b Statement<'b>>,
    prop_name: &str,
    cursor_offset: u32,
) -> Option<&'b Expression<'b>> {
    for stmt in statements {
        let stmt_span = stmt.span();
        if cursor_offset < stmt_span.start.offset || cursor_offset > stmt_span.end.offset {
            continue;
        }
        match stmt {
            _ if let Some(body) = crate::parser::class_like_body(stmt) => {
                if let Some(found) = find_property_assignment_in_members(
                    body.members.iter(),
                    prop_name,
                    cursor_offset,
                ) {
                    return Some(found);
                }
            }
            // A class (and thus the enclosing method) can be declared
            // inside a namespace block or a conditional.  The recursive
            // call's cursor-containment check skips branches that don't
            // enclose the cursor.
            _ => {
                if let Some(found) = crate::parser::find_map_nested_statement(stmt, |inner| {
                    find_this_property_assignment_in_toplevel(
                        std::iter::once(inner),
                        prop_name,
                        cursor_offset,
                    )
                }) {
                    return Some(found);
                }
            }
        }
    }
    None
}

/// Scan `statements` for the last unconditional `$this->propName = <expr>`
/// whose offset is before `cursor_offset`.  Returns the RHS expression.
pub(super) fn find_last_this_property_assignment<'b>(
    statements: impl Iterator<Item = &'b Statement<'b>>,
    prop_name: &str,
    cursor_offset: u32,
) -> Option<&'b Expression<'b>> {
    let mut last_rhs: Option<&'b Expression<'b>> = None;

    for stmt in statements {
        if stmt.span().start.offset >= cursor_offset {
            break;
        }
        if let Statement::Expression(expr_stmt) = stmt
            && let Some(rhs) = extract_this_property_assignment_rhs(expr_stmt.expression, prop_name)
        {
            last_rhs = Some(rhs);
        }
    }

    last_rhs
}

/// If `expr` is `$this->propName = <rhs>`, return `Some(rhs)`.
pub(super) fn extract_this_property_assignment_rhs<'b>(
    expr: &'b Expression<'b>,
    prop_name: &str,
) -> Option<&'b Expression<'b>> {
    let Expression::Assignment(assignment) = expr else {
        return None;
    };
    if !assignment.operator.is_assign() {
        return None;
    }
    let Expression::Access(Access::Property(pa)) = assignment.lhs else {
        return None;
    };
    let Expression::Variable(Variable::Direct(dv)) = pa.object else {
        return None;
    };
    if dv.name != b"$this" {
        return None;
    }
    let ClassLikeMemberSelector::Identifier(ident) = &pa.property else {
        return None;
    };
    if bytes_to_str(ident.value) != prop_name {
        return None;
    }
    Some(assignment.rhs)
}
