//! Static scan of Laravel's authorization gate: `Gate::define()` abilities
//! and the model → policy map.
//!
//! Laravel resolves an authorization string (`Gate::allows('update-post')`,
//! `$user->can('update', $post)`, `@can('view', $post)`) at runtime against a
//! `Gate` instance the application boots.  Two things populate it, and both
//! are literal facts in source:
//!
//! * **Gate definitions** — `Gate::define('name', …)` in a service provider's
//!   `boot()`, plus the `Gate::resource()` shorthand that expands to one
//!   ability per CRUD verb.
//! * **The policy map** — `Gate::policy(Model::class, Policy::class)`, the
//!   `protected $policies = […]` array an `AuthServiceProvider` declares, the
//!   `#[UsePolicy]` attribute on the model, and (when none of those name a
//!   policy) Laravel's discovery convention.  Every public method of the
//!   resolved policy is an ability valid *for that model*.
//!
//! This module recovers the first group with a source scan of the shape the
//! macro and morph-map scanners use ([`scan_gate_registrations`], stored in a
//! [`LaravelGateIndex`]), and the second with the registration map plus a
//! lazy, class-index-driven lookup ([`policy_class_for_model`]) that consumers
//! call when they know which model an ability was checked against.
//!
//! Registrations whose ability name is not a literal string are skipped: a
//! partial set is still useful, and an unrecoverable name simply keeps
//! resolving to nothing rather than to a guess.

use std::collections::HashMap;
use std::sync::Arc;

use mago_allocator::LocalArena;
use mago_database::file::FileId;
use mago_names::resolver::NameResolver;
use mago_span::HasSpan;
use mago_syntax::cst::*;
use mago_syntax::parser::parse_file_content;

use super::file_contributions::{Contribution, FileContributions};
use super::helpers::string_literal_at;
use crate::atom::{bytes_to_str, literal_bytes_to_str};
use crate::class_lookup::Fqn;
use crate::names::OwnedResolvedNames;
use crate::types::{ClassInfo, MethodInfo};

/// FQN of the gate contract the `Gate` facade proxies.
const GATE_FACADE_FQN: &str = "Illuminate\\Support\\Facades\\Gate";

/// The abilities `Gate::resource()` registers when no explicit list is given,
/// matching `Illuminate\Auth\Access\Gate::resourceAbilityMap()`.
const RESOURCE_ABILITIES: &[&str] = &["viewAny", "view", "create", "update", "delete"];

/// Policy methods that are framework hooks rather than abilities.
///
/// `before`/`after` run around *every* check, and the rest are the response
/// helpers `HandlesAuthorization` mixes in.  None of them is a name a
/// `Gate::allows(…)` call may legitimately use.
const NON_ABILITY_POLICY_METHODS: &[&str] = &[
    "before",
    "after",
    "allow",
    "deny",
    "denyWithStatus",
    "denyAsNotFound",
];

/// One `Gate::define('name', …)` registration recovered from source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GateDefinition {
    /// The ability name, e.g. `update-post`.
    pub name: String,
    /// Byte offset of the ability string literal's content (just inside the
    /// opening quote) in the file the registration was found in.
    pub offset: u32,
    /// The callback's parameter list as written, e.g.
    /// `User $user, Post $post`.  Shown in hover so the ability documents
    /// what it expects.  `None` when the callback is not a literal
    /// closure/arrow function.
    pub signature: Option<String>,
    /// The class method the ability delegates to, when the callback names
    /// one instead of being a closure.
    pub callback: Option<GateCallback>,
}

/// A class method a `Gate::define()` registration hands the check to:
/// `[PostPolicy::class, 'delete']`, `'App\Policies\PostPolicy@delete'`, or a
/// bare invokable class name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GateCallback {
    /// FQN of the class, without a leading separator.
    pub class_fqn: String,
    /// The method the gate calls on it.
    pub method: String,
}

/// One model → policy binding recovered from source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PolicyRegistration {
    /// FQN of the model the policy governs.
    pub model_fqn: String,
    /// FQN of the policy class.
    pub policy_fqn: String,
    /// Byte offset of the registration (the model expression).
    pub offset: u32,
}

/// Everything one file contributes to the gate index.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct GateScan {
    pub definitions: Vec<GateDefinition>,
    pub policies: Vec<PolicyRegistration>,
    /// Whether the file registers a `Gate::before()` callback.  Such a
    /// callback answers checks by its own rules, so the abilities it accepts
    /// are not written anywhere the scan can read.
    pub before_callback: bool,
}

impl Contribution for GateScan {
    fn is_empty(&self) -> bool {
        self.definitions.is_empty() && self.policies.is_empty() && !self.before_callback
    }
}

/// Extract every literal gate definition and policy registration from a
/// file's source.
///
/// Returns an empty scan when the file mentions neither `Gate` nor a
/// `$policies` property, so the parse is only paid for candidate files.  The
/// token is the bare word rather than `Gate::` so that an aliased import
/// (`use …\Gate as Authorization;`) still qualifies; the price is a walk of
/// the odd file that only holds a `PaymentGateway`, which the worklist below
/// keeps cheap.
pub(crate) fn scan_gate_registrations(content: &str) -> GateScan {
    let bytes = content.as_bytes();
    if memchr::memmem::find(bytes, b"Gate").is_none()
        && memchr::memmem::find(bytes, b"$policies").is_none()
    {
        return GateScan::default();
    }

    let arena = LocalArena::new();
    let file_id = FileId::new(b"input.php");
    let program = parse_file_content(&arena, file_id, bytes);
    let resolved = NameResolver::new(&arena).resolve(program);
    let owned = OwnedResolvedNames::from_resolved(&resolved);

    let mut scan = GateScan::default();
    collect_gate_nodes(Node::Program(program), &owned, content, &mut scan);
    scan
}

/// Collect `Gate::…` calls and `$policies` property arrays from the whole
/// tree.
///
/// Walks an explicit worklist rather than recursing: PHP nests one node per
/// link of a method chain, and a real file's chains go deep enough that a
/// recursive walk overflows the stack.
fn collect_gate_nodes<'ast, 'arena>(
    root: Node<'ast, 'arena>,
    resolved: &OwnedResolvedNames,
    content: &str,
    scan: &mut GateScan,
) {
    let mut pending: Vec<Node<'ast, 'arena>> = vec![root];
    while let Some(node) = pending.pop() {
        match node {
            Node::StaticMethodCall(smc) => {
                if let ClassLikeMemberSelector::Identifier(ident) = &smc.method
                    && subject_is_gate(smc.class, resolved)
                {
                    collect_gate_call(
                        bytes_to_str(ident.value),
                        &smc.argument_list,
                        resolved,
                        content,
                        scan,
                    );
                }
            }
            Node::PlainProperty(plain) => {
                for item in plain.items.iter() {
                    let PropertyItem::Concrete(concrete) = item else {
                        continue;
                    };
                    if concrete.variable.name.strip_prefix(b"$").unwrap_or(b"") != b"policies" {
                        continue;
                    }
                    collect_policy_map(concrete.value, resolved, scan);
                }
            }
            _ => {}
        }
        node.visit_children(|child| pending.push(child));
    }
}

/// Read one `Gate::<method>(…)` call into the scan.
fn collect_gate_call(
    method: &str,
    arguments: &ArgumentList<'_>,
    resolved: &OwnedResolvedNames,
    content: &str,
    scan: &mut GateScan,
) {
    // `Gate::before()` runs ahead of every check and may grant any ability it
    // likes — typically from a permission table nothing in source describes.
    // Recording that a file registers one is the whole contribution; the
    // callback names no ability to index.
    if method.eq_ignore_ascii_case("before") {
        scan.before_callback = true;
        return;
    }

    let mut args = arguments.arguments.iter();
    let (Some(first), second) = (args.next(), args.next()) else {
        return;
    };

    if method.eq_ignore_ascii_case("define") {
        if let Some((name, offset)) = string_literal_at(first.value(), content) {
            scan.definitions.push(GateDefinition {
                name: name.to_string(),
                offset,
                signature: second.and_then(|arg| callback_signature(arg.value(), content)),
                callback: second.and_then(|arg| callback_method(arg.value(), resolved)),
            });
        }
        return;
    }

    if method.eq_ignore_ascii_case("policy") {
        let Some(second) = second else {
            return;
        };
        let (Some(model_fqn), Some(policy_fqn)) = (
            class_constant_fqn(first.value(), resolved),
            class_constant_fqn(second.value(), resolved),
        ) else {
            return;
        };
        scan.policies.push(PolicyRegistration {
            model_fqn,
            policy_fqn,
            offset: first.value().span().start.offset,
        });
        return;
    }

    // `Gate::resource('photos', PhotoPolicy::class)` registers one ability
    // per CRUD verb, named `<resource>.<verb>`.  A third argument replaces
    // the default verb list with an explicit `ability => method` map.
    if method.eq_ignore_ascii_case("resource")
        && let Some((prefix, offset)) = string_literal_at(first.value(), content)
    {
        let policy_fqn = second.and_then(|arg| {
            class_constant_fqn(arg.value(), resolved).or_else(|| string_value(arg.value()))
        });
        let explicit: Vec<(String, String)> = args
            .next()
            .map(|arg| ability_method_pairs(arg.value(), content))
            .unwrap_or_default();
        let abilities: Vec<(String, String)> = if explicit.is_empty() {
            RESOURCE_ABILITIES
                .iter()
                .map(|a| (a.to_string(), a.to_string()))
                .collect()
        } else {
            explicit
        };
        for (ability, method) in abilities {
            scan.definitions.push(GateDefinition {
                name: format!("{prefix}.{ability}"),
                offset,
                signature: None,
                callback: policy_fqn.as_ref().map(|class| GateCallback {
                    class_fqn: class.trim_start_matches('\\').to_string(),
                    method,
                }),
            });
        }
    }
}

/// Read a `[Model::class => Policy::class, …]` literal into the scan.
fn collect_policy_map(expr: &Expression<'_>, resolved: &OwnedResolvedNames, scan: &mut GateScan) {
    let Some(elements) = crate::parser::array_literal_elements(expr) else {
        return;
    };
    for element in elements.iter() {
        let ArrayElement::KeyValue(kv) = element else {
            continue;
        };
        let (Some(model_fqn), Some(policy_fqn)) = (
            class_constant_fqn(kv.key, resolved),
            class_constant_fqn(kv.value, resolved),
        ) else {
            continue;
        };
        scan.policies.push(PolicyRegistration {
            model_fqn,
            policy_fqn,
            offset: kv.key.span().start.offset,
        });
    }
}

/// `(ability, method)` pairs from the `['ability' => 'method']` map
/// `Gate::resource()` takes as its ability argument.
///
/// Laravel iterates the map as `$ability => $method`, so an entry written
/// without a key is named by its list index: `['publish']` registers
/// `<resource>.0`, calling `publish`.
fn ability_method_pairs(expr: &Expression<'_>, content: &str) -> Vec<(String, String)> {
    let elements = match expr {
        Expression::Array(array) => &array.elements,
        Expression::LegacyArray(array) => &array.elements,
        _ => return Vec::new(),
    };
    let mut next_index = 0usize;
    elements
        .iter()
        .filter_map(|element| match element {
            ArrayElement::KeyValue(kv) => {
                let (ability, _) = string_literal_at(kv.key, content)?;
                let (method, _) = string_literal_at(kv.value, content)?;
                Some((ability.to_string(), method.to_string()))
            }
            ArrayElement::Value(value) => {
                let index = next_index;
                next_index += 1;
                string_literal_at(value.value, content)
                    .map(|(method, _)| (index.to_string(), method.to_string()))
            }
            _ => None,
        })
        .collect()
}

/// Whether the class written before `::define` resolves to Laravel's `Gate`.
///
/// Both the facade and the `Illuminate\Contracts\Auth\Access\Gate` contract
/// (which a provider may reference directly) count; requiring the resolved
/// FQN keeps an unrelated `Gate` class in the current namespace from matching
/// while an aliased import still does.
fn subject_is_gate(class: &Expression<'_>, resolved: &OwnedResolvedNames) -> bool {
    let Expression::Identifier(ident) = class else {
        return false;
    };
    let raw = bytes_to_str(ident.value());
    let fqn = resolved
        .get(ident.span().start.offset)
        .map(|fqn| fqn.trim_start_matches('\\').to_string())
        .unwrap_or_else(|| raw.trim_start_matches('\\').to_string());
    fqn.eq_ignore_ascii_case(GATE_FACADE_FQN)
        || fqn.eq_ignore_ascii_case("Illuminate\\Contracts\\Auth\\Access\\Gate")
        || fqn.eq_ignore_ascii_case("Illuminate\\Auth\\Access\\Gate")
}

/// The parameter list of a closure or arrow function, as written in source.
fn callback_signature(expr: &Expression<'_>, content: &str) -> Option<String> {
    let span = match expr {
        Expression::Closure(closure) => closure.parameter_list.span(),
        Expression::ArrowFunction(arrow) => arrow.parameter_list.span(),
        _ => return None,
    };
    let text = content.get(span.start.offset as usize..span.end.offset as usize)?;
    let inner = text
        .trim()
        .strip_prefix('(')?
        .strip_suffix(')')?
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    (!inner.is_empty()).then_some(inner)
}

/// The class method a non-closure `Gate::define()` callback names.
///
/// Mirrors `Gate::buildAbilityCallback()`: an array callback is joined to the
/// `Class@method` form, and a class string without `@` means `__invoke`.  A
/// string spells the runtime class name, so it is taken as a FQN as written.
fn callback_method(expr: &Expression<'_>, resolved: &OwnedResolvedNames) -> Option<GateCallback> {
    if let Some(elements) = crate::parser::array_literal_elements(expr) {
        let mut values = elements.iter().map(|element| match element {
            ArrayElement::Value(value) => Some(value.value),
            _ => None,
        });
        let (Some(Some(class)), Some(Some(method)), None) =
            (values.next(), values.next(), values.next())
        else {
            return None;
        };
        let class_fqn = class_constant_fqn(class, resolved).or_else(|| string_value(class))?;
        let method = string_value(method)?;
        return Some(GateCallback {
            class_fqn: class_fqn.trim_start_matches('\\').to_string(),
            method,
        });
    }

    let text = match crate::parser::class_fetch_identifier(expr) {
        Some(ident) => resolved.class_fqn(ident)?,
        None => string_value(expr)?,
    };
    let (class, method) = text.split_once('@').unwrap_or((&text, "__invoke"));
    let class = class.trim_start_matches('\\');
    (!class.is_empty() && !method.is_empty()).then(|| GateCallback {
        class_fqn: class.to_string(),
        method: method.to_string(),
    })
}

/// The value of a plain string literal, with escaped backslashes collapsed.
fn string_value(expr: &Expression<'_>) -> Option<String> {
    let Expression::Literal(Literal::String(s)) = expr else {
        return None;
    };
    let value = literal_bytes_to_str(s.value?)?;
    Some(value.replace("\\\\", "\\"))
}

/// The FQN behind a `Model::class` expression, resolved via the file's `use`
/// statements.  A plain string literal is accepted too, since
/// `['App\Models\Post' => …]` is a legal (if unidiomatic) spelling.
fn class_constant_fqn(expr: &Expression<'_>, resolved: &OwnedResolvedNames) -> Option<String> {
    // `self`/`static`/`parent` name no class that can be loaded from here.
    if let Some(ident) = crate::parser::class_fetch_identifier(expr) {
        return resolved.class_fqn(ident);
    }
    let Expression::Literal(Literal::String(s)) = expr else {
        return None;
    };
    let value = literal_bytes_to_str(s.value?)?;
    let fqn = value.replace("\\\\", "\\");
    let fqn = fqn.trim_start_matches('\\');
    (!fqn.is_empty() && fqn.contains('\\')).then(|| fqn.to_string())
}

// ─── Index ───────────────────────────────────────────────────────────────────

/// Where a gate ability was defined, and with what callback signature.
#[derive(Clone, Debug)]
pub(crate) struct GateAbilityTarget {
    /// URI of the file holding the `Gate::define()` call.
    pub uri: String,
    /// Byte offset of the ability literal within that file.
    pub offset: u32,
    /// The callback's parameter list, when it was a literal closure.
    pub signature: Option<String>,
    /// The class method the ability delegates to, when it names one.
    pub callback: Option<GateCallback>,
}

/// Project-wide index of Laravel gate definitions and policy registrations.
///
/// Stored on [`Backend`](crate::Backend) and built for Laravel projects after
/// indexing.  `files` is the source of truth (one entry per contributing
/// file, so an edit can replace just that file's registrations); the rest are
/// derived lookup maps.
#[derive(Default)]
pub(crate) struct LaravelGateIndex {
    pub(crate) files: FileContributions<GateScan>,
    /// Ability name → where `Gate::define()` declared it.
    abilities: HashMap<String, GateAbilityTarget>,
    /// Model FQN → the FQN of the policy registered for it.
    policies: HashMap<String, String>,
    /// Whether a project file registers a `Gate::before()` callback.  Derived
    /// from `files` by [`Self::rebuild`]; a vendor package's own callback
    /// governs that package's checks, not the application's.
    project_before_callback: bool,
    /// Whether `composer.json` lists a package that authorizes from a runtime
    /// permission table.  Set from the manifest rather than derived from the
    /// file scans, so [`Self::rebuild`] leaves it alone.
    runtime_permission_package: bool,
}

impl LaravelGateIndex {
    /// Rebuild the derived lookup maps from the per-file scans.
    ///
    /// A duplicate keeps the first registration seen: scan order across files
    /// is not the runtime boot order, so first-wins is the stable choice
    /// (matching the macro and morph-map indexes).
    pub(crate) fn rebuild(&mut self) {
        let mut abilities: HashMap<String, GateAbilityTarget> = HashMap::new();
        let mut policies: HashMap<String, String> = HashMap::new();
        let mut project_before_callback = false;

        for (uri, scan) in self.files.iter() {
            project_before_callback |= scan.before_callback && !uri.contains("/vendor/");
            for definition in &scan.definitions {
                abilities
                    .entry(definition.name.clone())
                    .or_insert_with(|| GateAbilityTarget {
                        uri: uri.clone(),
                        offset: definition.offset,
                        signature: definition.signature.clone(),
                        callback: definition.callback.clone(),
                    });
            }
            for registration in &scan.policies {
                policies
                    .entry(registration.model_fqn.clone())
                    .or_insert_with(|| registration.policy_fqn.clone());
            }
        }

        self.abilities = abilities;
        self.policies = policies;
        self.project_before_callback = project_before_callback;
    }

    /// Record whether `composer.json` lists a runtime-permission package.
    ///
    /// Read from the manifest at startup, so a rebuild of the file scans must
    /// carry it across rather than recompute it.
    pub(crate) fn set_runtime_permission_package(&mut self, present: bool) {
        self.runtime_permission_package = present;
    }

    /// Whether `composer.json` listed a runtime-permission package.
    pub(crate) fn runtime_permission_package(&self) -> bool {
        self.runtime_permission_package
    }

    /// Whether the set of valid ability names is open rather than enumerable.
    ///
    /// Two things open it: a `Gate::before()` callback in project code, and a
    /// dependency on a package that resolves abilities from a database
    /// permission table.  Either way the abilities an application checks are
    /// never written in source, so the enumerated set covers none of them and
    /// an ability missing from it says nothing about whether it is real.
    pub(crate) fn ability_space_is_open(&self) -> bool {
        self.project_before_callback || self.runtime_permission_package
    }

    /// Where `Gate::define()` declared an ability, if it did.
    pub(crate) fn definition(&self, ability: &str) -> Option<&GateAbilityTarget> {
        self.abilities.get(ability)
    }

    /// Every ability name a `Gate::define()` call registered.
    pub(crate) fn definition_names(&self) -> Vec<String> {
        self.abilities.keys().cloned().collect()
    }

    /// The FQN of the policy explicitly registered for a model, if any.
    pub(crate) fn policy_for(&self, model_fqn: &str) -> Option<&str> {
        self.policies
            .get(model_fqn.trim_start_matches('\\'))
            .map(String::as_str)
    }

    /// The models a `Gate::policy()` / `$policies` registration governs by
    /// `policy_fqn`.
    pub(crate) fn models_for_policy(&self, policy_fqn: &str) -> Vec<String> {
        let mut models: Vec<String> = self
            .policies
            .iter()
            .filter(|(_, policy)| policy.eq_ignore_ascii_case(policy_fqn))
            .map(|(model, _)| model.clone())
            .collect();
        models.sort();
        models
    }

    /// Every explicitly registered policy class.
    pub(crate) fn registered_policy_fqns(&self) -> Vec<String> {
        let mut fqns: Vec<String> = self.policies.values().cloned().collect();
        fqns.sort();
        fqns.dedup();
        fqns
    }
}

// ─── Policy resolution ───────────────────────────────────────────────────────

/// The policy class governing a model, resolved the way Laravel's `Gate`
/// does.
///
/// Checks, in Laravel's own precedence order:
///
/// 1. An explicit `Gate::policy()` / `$policies` registration.
/// 2. The `#[UsePolicy(FooPolicy::class)]` attribute on the model.
/// 3. The discovery convention — `App\Models\Post` looks for
///    `App\Models\Policies\PostPolicy` and then `App\Policies\PostPolicy`.
///
/// Returns `None` when no policy class can be loaded, which leaves the
/// ability judged against the global `Gate::define()` set alone.
pub(crate) fn policy_class_for_model(
    backend: &crate::Backend,
    model_fqn: &str,
) -> Option<Arc<ClassInfo>> {
    let model_fqn = model_fqn.trim_start_matches('\\');

    let registered = backend
        .laravel
        .gates
        .read()
        .policy_for(model_fqn)
        .map(str::to_string);
    if let Some(policy_fqn) = registered
        && let Some(class) = load_policy(backend, &policy_fqn)
    {
        return Some(class);
    }

    if let Some(class) = backend.find_or_load_class(model_fqn)
        && let Some(policy) = class.laravel().and_then(|l| l.policy_class.clone())
        && let Some(policy_class) = load_policy(backend, &policy)
    {
        return Some(policy_class);
    }

    if let Some(class) = guessed_policy_names(model_fqn)
        .into_iter()
        .find_map(|candidate| load_policy(backend, &candidate))
    {
        return Some(class);
    }

    inherited_policy(backend, model_fqn)
}

/// The policy registered for one of the model's parent classes, which is
/// Laravel's last resort once neither a registration, an attribute nor the
/// naming convention settles it.  Laravel takes the first registration in
/// the order it was made; the scan keeps no order, so the registrations are
/// tried in name order to stay deterministic.
fn inherited_policy(backend: &crate::Backend, model_fqn: &str) -> Option<Arc<ClassInfo>> {
    let mut registrations: Vec<(String, String)> = backend
        .laravel
        .gates
        .read()
        .policies
        .iter()
        .map(|(model, policy)| (model.clone(), policy.clone()))
        .collect();
    if registrations.is_empty() {
        return None;
    }
    registrations.sort();
    let loader = |name: Fqn<'_>| backend.find_or_load_class(&name);
    registrations.into_iter().find_map(|(model, policy)| {
        crate::class_lookup::is_subclass_of(model_fqn, &model, &loader)
            .then(|| load_policy(backend, &policy))
            .flatten()
    })
}

/// Load a policy class with its parent chain and traits merged in, so that a
/// policy extending a shared base contributes the base's abilities too.
fn load_policy(backend: &crate::Backend, fqn: &str) -> Option<Arc<ClassInfo>> {
    let class = backend.find_or_load_class(fqn.trim_start_matches('\\'))?;
    Some(resolve_policy(backend, &class))
}

/// Merge a policy's parent chain and traits into it.
fn resolve_policy(backend: &crate::Backend, class: &ClassInfo) -> Arc<ClassInfo> {
    let class_loader = |name: Fqn<'_>| backend.find_or_load_class(&name);
    crate::virtual_members::resolve_class_fully_cached(
        class,
        &class_loader,
        &backend.resolved_class_cache,
    )
}

/// The policy class names Laravel's `Gate::guessPolicyName()` tries, in the
/// order it tries them.
///
/// The framework builds one candidate per prefix of the model's namespace
/// (`App\Policies\PostPolicy`, `App\Models\Policies\PostPolicy`), appends the
/// two `\Models\` → `\Policies\` rewrites when the namespace contains a
/// `Models` segment, then takes the *last* candidate that exists — so the
/// list is reversed here and the caller picks the first that loads.
pub(crate) fn guessed_policy_names(model_fqn: &str) -> Vec<String> {
    let model_fqn = model_fqn.trim_start_matches('\\');
    let Some((namespace, short)) = model_fqn.rsplit_once('\\') else {
        return vec![format!("Policies\\{model_fqn}Policy")];
    };

    let segments: Vec<&str> = namespace.split('\\').collect();
    let mut candidates: Vec<String> = (1..=segments.len())
        .map(|index| format!("{}\\Policies\\{short}Policy", segments[..index].join("\\")))
        .collect();

    // Laravel only applies the rewrites when a `Models` segment has something
    // after it, so `App\Models` itself is left to the prefix candidates.
    if namespace.contains("\\Models\\") {
        candidates.push(format!(
            "{}\\{short}Policy",
            namespace.replacen("\\Models\\", "\\Policies\\", 1)
        ));
        candidates.push(format!(
            "{}\\{short}Policy",
            namespace.replacen("\\Models\\", "\\Models\\Policies\\", 1)
        ));
    }

    candidates.reverse();
    candidates.dedup();
    candidates
}

/// The abilities a policy class declares: its public, non-static instance
/// methods, minus the framework hooks and response helpers.
pub(crate) fn policy_abilities(policy: &ClassInfo) -> Vec<&Arc<MethodInfo>> {
    policy
        .methods
        .iter()
        .filter(|method| {
            method.visibility == crate::types::Visibility::Public
                && !method.is_static
                && !method.name.starts_with("__")
                && !NON_ABILITY_POLICY_METHODS
                    .iter()
                    .any(|hook| method.name.eq_ignore_ascii_case(hook))
        })
        .collect()
}

/// Every ability valid for a model: the methods of its policy.
///
/// Returns `None` when the model has no resolvable policy — a caller must not
/// read that as "no abilities", but as "nothing is known about this model".
pub(crate) fn model_policy_abilities(
    backend: &crate::Backend,
    model_fqn: &str,
) -> Option<(Arc<ClassInfo>, Vec<String>)> {
    let policy = policy_class_for_model(backend, model_fqn)?;
    let names = policy_abilities(&policy)
        .into_iter()
        .map(|method| method.name.to_string())
        .collect();
    Some((policy, names))
}

/// Every ability name the project knows about: `Gate::define()` registrations
/// plus the methods of every policy class the workspace declares.
///
/// Policy classes are found from the explicit registrations and from the
/// naming convention (a class whose short name ends in `Policy`), which is
/// how Laravel's own discovery finds them.  The union is what completion
/// offers and what the unknown-ability diagnostic judges an ability against
/// when the call names no model.
pub(crate) fn enumerate_gate_abilities(backend: &crate::Backend) -> Vec<String> {
    let mut names = backend.laravel.gates.read().definition_names();

    for policy in project_policy_classes(backend) {
        names.extend(
            policy_abilities(&policy)
                .into_iter()
                .map(|method| method.name.to_string()),
        );
    }

    names.sort();
    names.dedup();
    names
}

/// Every policy class the project declares, loaded and fully resolved.
pub(crate) fn project_policy_classes(backend: &crate::Backend) -> Vec<Arc<ClassInfo>> {
    project_policies(backend)
        .into_iter()
        .map(|(_, resolved)| resolved)
        .collect()
}

/// Every policy class as a `(declared, resolved)` pair.
///
/// The declared class holds only the policy's own members, which is what
/// identifies where an ability is written; the resolved one carries the
/// inherited and trait members, which is what makes it an ability at all.
fn project_policies(backend: &crate::Backend) -> Vec<(Arc<ClassInfo>, Arc<ClassInfo>)> {
    policy_class_fqns(backend)
        .into_iter()
        .filter_map(|fqn| {
            let declared = backend.find_or_load_class(fqn.trim_start_matches('\\'))?;
            Some((Arc::clone(&declared), resolve_policy(backend, &declared)))
        })
        .collect()
}

/// Every policy method named `ability`, paired with the class that *declares*
/// it, ordered by that class's FQN so the result is stable between requests.
///
/// Two policies extending a shared base both offer an ability the base
/// declares; the declaring class is reported once, so a consumer navigating to
/// the ability lands on the one method that implements it rather than on every
/// policy that inherits it.
pub(crate) fn policy_methods_named(
    backend: &crate::Backend,
    ability: &str,
) -> Vec<(Arc<ClassInfo>, Arc<MethodInfo>)> {
    let mut found: Vec<(Arc<ClassInfo>, Arc<MethodInfo>)> = Vec::new();
    for (declared, resolved) in project_policies(backend) {
        let Some(method) = policy_abilities(&resolved)
            .into_iter()
            .find(|method| method.name.eq_ignore_ascii_case(ability))
            .cloned()
        else {
            continue;
        };
        // The resolved policy carries inherited methods, whose `name_offset`
        // indexes the file that declares them — so walk back to that class.
        let (owner, method) =
            declaring_policy_class(backend, declared, ability).unwrap_or((resolved, method));
        if !found
            .iter()
            .any(|(existing, _)| existing.fqn() == owner.fqn())
        {
            found.push((owner, method));
        }
    }
    found.sort_by_key(|(policy, _)| policy.fqn());
    found
}

/// The method a `Gate::define()` callback names, paired with the class that
/// declares it.
///
/// Inherited methods are attributed to the parent that declares them, so the
/// location lands in the right file; a method only the fully resolved class
/// carries (from a trait or an `@method` tag) is paired with that class.
pub(crate) fn gate_callback_method(
    backend: &crate::Backend,
    callback: &GateCallback,
) -> Option<(Arc<ClassInfo>, Arc<MethodInfo>)> {
    let declared = backend.find_or_load_class(&callback.class_fqn)?;
    if let Some(found) = declaring_policy_class(backend, Arc::clone(&declared), &callback.method) {
        return Some(found);
    }
    let resolved = resolve_policy(backend, &declared);
    let method = resolved
        .methods
        .iter()
        .find(|method| method.name.eq_ignore_ascii_case(&callback.method))
        .cloned()?;
    Some((resolved, method))
}

/// Walk a policy's own methods and then its parent chain for the class that
/// declares `ability`.
///
/// `policy` is the *declared* class — its own members only — so a match means
/// the ability is written there rather than inherited.  Returns `None` when no
/// class in the chain declares it as its own member (the ability comes from a
/// trait, or a parent cannot be loaded), leaving the caller with the resolved
/// policy it started from.
fn declaring_policy_class(
    backend: &crate::Backend,
    policy: Arc<ClassInfo>,
    ability: &str,
) -> Option<(Arc<ClassInfo>, Arc<MethodInfo>)> {
    let mut current = policy;
    loop {
        let own = current
            .methods
            .iter()
            .find(|method| method.name.eq_ignore_ascii_case(ability) && method.name_offset != 0);
        if let Some(method) = own {
            let method = method.clone();
            return Some((current, method));
        }
        let parent = current.parent_class.as_ref()?;
        current = backend.find_or_load_class(parent)?;
    }
}

/// The FQNs of every policy class in the project: those explicitly registered
/// plus those the `*Policy` naming convention identifies.
///
/// Vendor classes are excluded — a package's own policies govern its models,
/// not the application's, and loading every `*Policy` in `vendor/` would cost
/// far more than the abilities are worth.
fn policy_class_fqns(backend: &crate::Backend) -> Vec<String> {
    let mut fqns = backend.laravel.gates.read().registered_policy_fqns();
    {
        let index = backend.symbols.fqn_uri_index.read();
        for (fqn, uri) in index.iter() {
            if uri.contains("/vendor/") {
                continue;
            }
            let short = fqn.rsplit('\\').next().unwrap_or(fqn);
            if short.len() > "Policy".len() && short.ends_with("Policy") {
                fqns.push(fqn.to_string());
            }
        }
    }
    fqns.sort();
    fqns.dedup();
    fqns
}

#[cfg(test)]
#[path = "gates_tests.rs"]
mod tests;
