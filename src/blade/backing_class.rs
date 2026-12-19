//! The variables the class backing a component view puts in its scope.
//!
//! Blade merges a class component's public properties and its public
//! zero-argument methods into the data its view renders with, and Livewire
//! hands its view the component instance (as `$this`, `$_instance`, and
//! `$__livewire`) plus the component's public properties. None of that is
//! written in the template and no caller passes it, so a component body
//! that reads a member of its own class reports it undefined unless the
//! backing class is resolved and its members fed into the declaration
//! chain documented in [`super::signature`].
//!
//! The class is found the way Laravel finds it: over the class-component
//! namespaces a service provider registered, the default
//! `App\View\Components` convention (`components.alert` →
//! `App\View\Components\Alert`), and, for Livewire, the configured
//! `livewire.class_namespace` (`livewire.create-refund` →
//! `App\Livewire\CreateRefund`).  When no convention names a class, the
//! component whose `render()` returns the view is the one it belongs to,
//! and a Filament page or widget, whose inherited `render()` renders its
//! `$view` property, is the one that property names.
//!
//! What counts as view data is narrower than the class's public surface,
//! and each framework draws the line differently: see [`Exposure`] for the
//! two rules and [`Backend::class_member_vars`] for the one member list
//! both the template's declarations and the call-site checks read.

use std::sync::Arc;

use crate::Backend;
use crate::atom::Atom;
use crate::class_lookup::Fqn;
use crate::php_type::PhpType;
use crate::symbol_map::{FILAMENT_BASE_PAGE, FILAMENT_WIDGET, ReceiverClass};
use crate::types::{ClassInfo, MethodInfo, Visibility};

use super::call_site_inference::InjectedVars;

/// The base class every Blade class component extends.
const COMPONENT_BASE: &str = "Illuminate\\View\\Component";

/// The base class every Livewire component extends.
const LIVEWIRE_BASE: &str = "Livewire\\Component";

/// The base class every mailable extends.
const MAILABLE_BASE: &str = "Illuminate\\Mail\\Mailable";

/// Where Livewire looks for component classes when the application does
/// not configure `livewire.class_namespace`.
const LIVEWIRE_DEFAULT_NAMESPACE: &str = "App\\Livewire";

/// What Blade wraps an argument-less public method in before merging it
/// into the view data.
///
/// The variable is declared with this runtime type, not the method's
/// return type: the wrapper is what makes both `{{ $total }}` and
/// `{{ $total() }}` work, and naming the return type instead would report
/// the first of those as an error. The return type rides along as the
/// wrapper's type argument, which a stub patch makes `__invoke()` return.
pub(crate) const INVOKABLE_VARIABLE: &str = "Illuminate\\View\\InvokableComponentVariable";

/// The names Livewire binds the component instance to as ordinary
/// variables in its view.
///
/// Livewire binds it to `$this` as well, which no declaration here can
/// cover: a variable arrives by being assigned in the virtual PHP's
/// prologue and pulled into the wrapper function with `global`, and PHP
/// allows neither for `$this`.  The preprocessor handles that one by
/// wrapping the body in a method of a subclass of the component instead
/// (see `super::preprocessor::preprocess_with_vars`).
const LIVEWIRE_INSTANCE_VARS: [&str; 2] = ["_instance", "__livewire"];

/// Which framework's rules decide the members a component hands its view.
///
/// The two differ in more than which kinds of member they merge, so the
/// member set cannot be computed without knowing the framework.
#[derive(Clone, Copy)]
enum Exposure {
    /// Laravel merges a component's public properties *and* its public
    /// argument-less methods, skipping every name
    /// `Component::shouldIgnore()` lists. That list is the base class's own
    /// public surface, and it is checked against both kinds of member, so a
    /// property sharing a name with a base-class method is skipped too.
    BladeComponent,
    /// Livewire merges the public properties the subclass declares and
    /// nothing else (`Utils::getPublicPropertiesDefinedOnSubclass()`): a
    /// public method is an *action* (what `wire:click` calls), reached
    /// through the typed instance rather than being a variable of its own.
    /// Because the filter is by declaring class, a property is skipped only
    /// when the base declares a *property* of that name.
    LivewireComponent,
    /// A mailable merges the public properties the subclass declares
    /// (`Mailable::buildViewData()` skips the ones `Mailable` itself
    /// declares) and nothing else: its methods build the message rather
    /// than naming data.
    Mailable,
}

impl Exposure {
    /// The base class the framework's components extend.
    fn base(self) -> &'static str {
        match self {
            Self::BladeComponent => COMPONENT_BASE,
            Self::LivewireComponent => LIVEWIRE_BASE,
            Self::Mailable => MAILABLE_BASE,
        }
    }

    /// Whether public methods become variables of the view.
    fn merges_methods(self) -> bool {
        matches!(self, Self::BladeComponent)
    }
}

impl Backend {
    /// The variables the backing class of a component view contributes,
    /// and the class the view's `$this` is bound to.  Empty when no view
    /// name resolves to a backing class.
    ///
    /// Only the first name that resolves contributes: a template is one
    /// component, even when several view roots make it addressable by
    /// more than one name.
    ///
    /// Only a Livewire view reports a `$this` class: Laravel renders a
    /// Blade component's view through the view engine, where `$this` is
    /// the engine rather than the component.
    pub(crate) fn blade_backing_class_vars(
        &self,
        view_names: &[String],
    ) -> (InjectedVars, Option<String>) {
        for view_name in view_names {
            if let Some(class) = self.livewire_component_class(view_name) {
                let fqn = class.fqn().to_string();
                return (self.livewire_scope_vars(&class), Some(fqn));
            }
            if let Some(class) = self.blade_component_class(view_name) {
                return (self.component_scope_vars(&class), None);
            }
        }
        match self.render_backing_class(view_names) {
            Some(class) if self.is_component_of(&class, LIVEWIRE_BASE) => {
                let fqn = class.fqn().to_string();
                (self.livewire_scope_vars(&class), Some(fqn))
            }
            Some(class) => (self.component_scope_vars(&class), None),
            None => (Vec::new(), None),
        }
    }

    /// The variables the class of the view-based Livewire component whose
    /// template is at `uri` hands the template, and the name the class is
    /// known by, which the template's `$this` is bound to: the class a
    /// single-file component writes in the template itself, or the one a
    /// multi-file component writes in the PHP file beside it.
    ///
    /// A single-file component's class is read from the template's own
    /// last parse, so before that only the name is known.
    pub(crate) fn template_component_scope(
        &self,
        uri: &str,
        content: &str,
    ) -> Option<(InjectedVars, String)> {
        let fqn = crate::blade::template_component_class(uri, content)
            .or_else(|| self.multi_file_view_class(uri))?;
        let vars = self
            .find_or_load_class(&fqn)
            .filter(|class| class.fqn().eq_ignore_ascii_case(&fqn))
            .map(|class| self.livewire_scope_vars(&class))
            .unwrap_or_default();
        Some((vars, fqn))
    }

    /// The component class whose `render()` returns one of `view_names`.
    ///
    /// The naming conventions are only what Laravel predicts; what links a
    /// component to its template at runtime is the view `render()` hands
    /// back.  A class outside every registered namespace, or one rendering
    /// a template its name does not map to, is only found this way.
    ///
    /// Read from the render sites the symbol maps already record, so this
    /// resolves no types: a site counts when it sits in the `render()`
    /// method of a class extending one of the component bases, or is the
    /// `$view` property default of a Filament page or widget.  When more
    /// than one class renders the template, the first by name wins, so the
    /// answer does not depend on the order the files were parsed in.
    fn render_backing_class(&self, view_names: &[String]) -> Option<Arc<ClassInfo>> {
        use crate::symbol_map::{StringKeyKind, SymbolKind};

        let keys: Vec<crate::reference_index::ReferenceIndexKey> = view_names
            .iter()
            .map(
                |name| crate::reference_index::ReferenceIndexKey::StringKey {
                    kind: StringKeyKind::View,
                    key: name.clone(),
                },
            )
            .collect();
        let mut found: Option<Arc<ClassInfo>> = None;
        for (uri, map) in self.user_file_symbol_maps_for_reference_keys_nonblocking(&keys) {
            if self.is_blade_file(&uri) {
                continue;
            }
            // A render site counts inside the class's own `render()`, and a
            // `$view` property default anywhere in the class, since the
            // `render()` it inherits renders the property.
            let render_sites = map.spans.iter().filter_map(|span| match &span.kind {
                SymbolKind::StringKey {
                    kind: StringKeyKind::View,
                    key,
                    ..
                } if view_names.contains(key) => Some((span.start, false)),
                _ => None,
            });
            let property_sites = map.typed_receiver_sites.iter().filter_map(|site| {
                (site.receiver == ReceiverClass::ViewProperty && view_names.contains(&site.key))
                    .then_some((site.start, true))
            });
            let mut sites = render_sites.chain(property_sites).peekable();
            if sites.peek().is_none() {
                continue;
            }
            let Some(classes) = self.shared_classes_for_uri(&uri) else {
                continue;
            };
            for (offset, is_property) in sites {
                let Some(class) = crate::class_lookup::find_class_at_offset(&classes, offset)
                else {
                    continue;
                };
                if !is_property && !is_in_render_method(class, offset) {
                    continue;
                }
                if found
                    .as_ref()
                    .is_some_and(|known| *known.fqn() <= *class.fqn())
                {
                    continue;
                }
                let fqn = class.fqn();
                let component = if is_property {
                    self.view_property_component(&fqn)
                } else {
                    self.component_class_named(&fqn, COMPONENT_BASE)
                        .or_else(|| self.component_class_named(&fqn, LIVEWIRE_BASE))
                };
                if component.is_some() {
                    found = component;
                }
            }
        }
        found
    }

    /// Load `fqn` when it is a Livewire component whose inherited `render()`
    /// renders its `$view` property: a Filament page or widget.
    ///
    /// A Filament view component renders its `$view` too, but it is no
    /// Livewire component and hands its view none of its members, so it
    /// backs nothing.
    fn view_property_component(&self, fqn: &str) -> Option<Arc<ClassInfo>> {
        let class = self.component_class_named(fqn, LIVEWIRE_BASE)?;
        let loader = |name: Fqn<'_>| self.find_or_load_class(&name);
        [FILAMENT_BASE_PAGE, FILAMENT_WIDGET]
            .iter()
            .any(|base| crate::class_lookup::is_subclass_of(fqn, base, &loader))
            .then_some(class)
    }

    /// Whether `class` extends the framework base `base`.
    fn is_component_of(&self, class: &ClassInfo, base: &str) -> bool {
        let loader = |name: Fqn<'_>| self.find_or_load_class(&name);
        crate::class_lookup::is_subclass_of(&class.fqn(), base, &loader)
    }

    /// The Blade component class a view name is the view of, over the
    /// registered class-component namespaces and then the default
    /// `App\View\Components` convention.
    fn blade_component_class(&self, view_name: &str) -> Option<Arc<ClassInfo>> {
        // The discovery index knows the class each tag name is backed by,
        // including the ones no name transform predicts — an index
        // component (`components.card` → `App\View\Components\Card\Card`)
        // is only findable by having seen the file.
        if let Some(tag) = super::component_names::component_tag_for_view_name(view_name)
            && let Some(fqn) = self.blade_component_fqn(&tag)
            && let Some(class) = self.component_class_named(&fqn, COMPONENT_BASE)
        {
            return Some(class);
        }

        let namespaces = self
            .laravel
            .provider_resources
            .read()
            .class_component_namespaces
            .clone();
        for (prefix, namespace) in &namespaces {
            let Some(rest) = view_name
                .strip_prefix(prefix.as_str())
                .and_then(|rest| rest.strip_prefix("::"))
            else {
                continue;
            };
            // A package that keeps its component views under the same
            // `components.` convention the application uses addresses them
            // as `prefix::components.name`, but the class still sits
            // directly under the registered namespace.
            let candidates = [rest.strip_prefix("components."), Some(rest)];
            for candidate in candidates.into_iter().flatten() {
                if let Some(class) = self.component_class_at(namespace, candidate, COMPONENT_BASE) {
                    return Some(class);
                }
            }
        }

        let rest = view_name.strip_prefix("components.")?;
        let namespace = format!("{}View\\Components", self.application_namespace());
        self.component_class_at(&namespace, rest, COMPONENT_BASE)
    }

    /// The Livewire component class a `livewire.…` view name belongs to.
    fn livewire_component_class(&self, view_name: &str) -> Option<Arc<ClassInfo>> {
        let rest = view_name.strip_prefix("livewire.")?;
        if let Some(fqn) = self.livewire_component_fqn(rest)
            && let Some(class) = self.component_class_named(&fqn, LIVEWIRE_BASE)
        {
            return Some(class);
        }
        let namespace = self.livewire_class_namespace();
        self.component_class_at(&namespace, rest, LIVEWIRE_BASE)
    }

    /// Load `namespace\Component\Name` for the dotted tail of a view name,
    /// provided it exists and really is a component.
    fn component_class_at(
        &self,
        namespace: &str,
        dotted: &str,
        base: &str,
    ) -> Option<Arc<ClassInfo>> {
        let fqn = format!(
            "{}\\{}",
            namespace.trim_matches('\\'),
            class_name_for_view_tail(dotted)?
        );
        self.component_class_named(&fqn, base)
    }

    /// Load `fqn`, provided it exists and really is a component.
    fn component_class_named(&self, fqn: &str, base: &str) -> Option<Arc<ClassInfo>> {
        let fqn = fqn.trim_matches('\\');
        let class = self.find_or_load_class(fqn)?;
        // A miss can still land on a class of the same short name, which
        // would put a stranger's members in the template's scope.
        if !class.fqn().eq_ignore_ascii_case(fqn) {
            return None;
        }
        let loader = |name: Fqn<'_>| self.find_or_load_class(&name);
        if !crate::class_lookup::is_subclass_of(fqn, base, &loader) {
            return None;
        }
        Some(class)
    }

    /// The application's root namespace, ending with `\` — the PSR-4 prefix
    /// mapped to `app/`, as Laravel's own `Application::getNamespace()`
    /// reads it from `composer.json`.
    pub(crate) fn application_namespace(&self) -> String {
        self.psr4_mappings()
            .read()
            .iter()
            .find(|mapping| {
                let dir = mapping
                    .base_path
                    .trim_start_matches("./")
                    .trim_end_matches('/');
                dir == "app"
            })
            .map(|mapping| mapping.prefix.clone())
            .unwrap_or_else(|| "App\\".to_string())
    }

    /// The namespace Livewire resolves component classes in.
    ///
    /// `config/livewire.php` is read straight from the workspace (through
    /// an open buffer when there is one) rather than through the cached
    /// config trees: this runs while a template is being opened, and that
    /// cache is built from the workspace index, which a keystroke must
    /// never wait on.
    pub(crate) fn livewire_class_namespace(&self) -> String {
        use crate::array_file::values::{ConfigValue, parse_config_tree};

        let Some(root) = self.laravel_root() else {
            return LIVEWIRE_DEFAULT_NAMESPACE.to_string();
        };
        let path = root.join("config").join("livewire.php");
        let content =
            crate::util::path_to_url(&path).and_then(|uri| self.get_file_content(uri.as_str()));
        let namespace = content
            .as_deref()
            .and_then(parse_config_tree)
            .and_then(|tree| match tree.value_at(&["class_namespace"]) {
                Some(ConfigValue::Str(namespace)) => Some(namespace.clone()),
                _ => None,
            });
        // A single-quoted namespace keeps its doubled separators in source.
        namespace
            .map(|namespace| namespace.replace("\\\\", "\\"))
            .unwrap_or_else(|| LIVEWIRE_DEFAULT_NAMESPACE.to_string())
    }

    /// The names the class a `view()` call sits in contributes to the
    /// template it renders, or `None` when that class hands its view
    /// nothing of its own.
    ///
    /// Laravel merges a Blade component's public members into its view's
    /// data (`Component::data()`), Livewire does the same for a component's
    /// public properties plus the instance itself, and a mailable's
    /// `buildViewData()` merges every public property it declares, so a
    /// render that passes nothing still hands the template the members the
    /// class exposes. A plain controller's properties never reach the view,
    /// which is why this is keyed on the base class rather than applied to
    /// any enclosing class.
    ///
    /// The member set is the one [`Self::class_member_vars`] builds for the
    /// template's own prologue, so the declaration a body is typed from and
    /// the excuse a call site is given cannot disagree: a name the class
    /// does not really hand its view is neither declared nor treated as
    /// supplied.
    pub(crate) fn component_render_scope_names(&self, class: &ClassInfo) -> Option<Vec<String>> {
        let fqn = class.fqn();
        let loader = |name: Fqn<'_>| self.find_or_load_class(&name);
        let extends = |base: &str| crate::class_lookup::is_subclass_of(&fqn, base, &loader);
        // Livewire renders the view with the component bound, so `$this` is
        // the component inside the template.  `livewire_scope_vars` covers
        // the other names the instance arrives under.
        let (vars, extra): (_, &[&str]) = if extends(LIVEWIRE_BASE) {
            (self.livewire_scope_vars(class), &["this"])
        } else if extends(COMPONENT_BASE) {
            // `Component::data()` merges the attribute bag and the
            // component's name with the public members, and the rendering
            // engine adds the default slot on top.
            (
                self.component_scope_vars(class),
                &["attributes", "componentName", "slot"],
            )
        } else if extends(MAILABLE_BASE) {
            // A mailable's view renders from the data alone, plus the
            // `$message` handle `Mailer::send()` writes into every mail
            // view's data before rendering.
            (
                self.class_member_vars(class, Exposure::Mailable),
                &["message"],
            )
        } else {
            return None;
        };

        let mut names: Vec<String> = vars.into_iter().map(|(name, _)| name).collect();
        names.extend(extra.iter().map(|name| name.to_string()));
        Some(names)
    }

    /// A Blade component's scope: its public properties and its public
    /// argument-less methods.
    fn component_scope_vars(&self, class: &ClassInfo) -> InjectedVars {
        self.class_member_vars(class, Exposure::BladeComponent)
    }

    /// A Livewire component's scope: its public properties, plus the
    /// component instance under each of the names Livewire binds it to.
    fn livewire_scope_vars(&self, class: &ClassInfo) -> InjectedVars {
        let mut vars = self.class_member_vars(class, Exposure::LivewireComponent);
        let instance_type = format!("\\{}", class.fqn());
        for name in LIVEWIRE_INSTANCE_VARS {
            vars.push((name.to_string(), instance_type.clone()));
        }
        vars
    }

    /// The public members `class` exposes to its view, under the rules the
    /// framework it belongs to applies.
    fn class_member_vars(&self, class: &ClassInfo, exposure: Exposure) -> InjectedVars {
        let loader = |name: Fqn<'_>| self.find_or_load_class(&name);
        // The view is handed the component itself, never a specialisation
        // of it, so the component's own `@template`s read as they do
        // wherever the class is named without type arguments.
        let resolved = crate::virtual_members::resolve_class_fully_with_type_args(
            class,
            &loader,
            Some(&self.resolved_class_cache),
            &crate::inheritance::default_type_args(class),
        );
        let ignored = self.framework_member_names(exposure);
        let exposed =
            |name: &Atom| !name.starts_with("__") && !ignored.iter().any(|known| known == name);

        let mut vars: InjectedVars = Vec::new();
        for property in resolved.properties.iter() {
            if property.is_static
                || property.visibility != Visibility::Public
                || !exposed(&property.name)
            {
                continue;
            }
            let ty = match &property.type_hint {
                Some(ty) => component_type_in_view(ty.clone(), class),
                None => "mixed".to_string(),
            };
            vars.push((property.name.to_string(), ty));
        }

        if !exposure.merges_methods() {
            return vars;
        }

        for method in resolved.methods.iter() {
            if method.is_static
                || method.is_abstract
                || method.visibility != Visibility::Public
                || !exposed(&method.name)
                // A method that takes an argument is handed to the view as a
                // plain closure, which no template can call without knowing
                // what to pass, so Blade users never read it as a variable.
                || method.parameters.iter().any(|param| param.is_required)
            {
                continue;
            }
            vars.push((
                method.name.to_string(),
                component_method_variable_type(method, class),
            ));
        }

        vars
    }

    /// The member names the framework base class declares, which a
    /// component inherits but never exposes as view data.
    fn framework_member_names(&self, exposure: Exposure) -> Vec<Atom> {
        let Some(base_class) = self.find_or_load_class(exposure.base()) else {
            return Vec::new();
        };
        let loader = |name: Fqn<'_>| self.find_or_load_class(&name);
        let resolved = crate::virtual_members::resolve_class_fully_maybe_cached(
            &base_class,
            &loader,
            Some(&self.resolved_class_cache),
        );
        let properties = resolved.properties.iter().map(|property| property.name);
        if !exposure.merges_methods() {
            return properties.collect();
        }
        properties
            .chain(resolved.methods.iter().map(|method| method.name))
            .collect()
    }
}

/// A component member's type as the view's prologue writes it. The view
/// has no class for `self`, `static` or `parent` to name, so they are read
/// against the component.
fn component_type_in_view(ty: PhpType, class: &ClassInfo) -> String {
    let ty = if ty.contains_relative_class_ref() {
        ty.resolve_self_refs(&class.fqn(), class.parent_class.as_deref())
    } else {
        ty
    };
    absolute_type_string(&ty)
}

/// `ty` as a docblock string with every class name written absolutely.
///
/// The names were already resolved where the type was declared, so they
/// need no second lookup, only a leading `\` so that neither the
/// prologue's lack of a namespace nor imports in the view can redirect them.
pub(super) fn absolute_type_string(ty: &PhpType) -> String {
    ty.resolve_names(&|name| format!("\\{}", name.trim_start_matches('\\')))
        .to_reparseable_string()
}

/// Laravel only wraps a method with zero declared parameters. A method
/// callable without arguments because its parameters are optional is a closure.
fn component_method_variable_type(method: &MethodInfo, class: &ClassInfo) -> String {
    let returned = method.return_type.clone().unwrap_or_else(PhpType::mixed);
    // Nothing in the view binds the method's own `@template`s.
    let unbound = crate::inheritance::method_template_fallbacks(method);
    let in_view = |ty: PhpType| component_type_in_view(ty.substitute(&unbound), class);
    if method.parameters.is_empty() {
        format!("\\{INVOKABLE_VARIABLE}<{}>", in_view(returned))
    } else {
        let params = method.parameters.iter().map(Into::into).collect();
        in_view(PhpType::callable_spec("Closure", params, Some(returned)))
    }
}

/// Whether `offset` sits in the body of `class`'s own `render()` method.
///
/// A method records only where its name is, so the method an offset falls
/// in is the last one whose name precedes it.
pub(super) fn is_in_render_method(class: &ClassInfo, offset: u32) -> bool {
    class
        .methods
        .iter()
        .filter(|method| method.name_offset != 0 && method.name_offset <= offset)
        .max_by_key(|method| method.name_offset)
        .is_some_and(|method| method.name.eq_ignore_ascii_case("render"))
}

/// The class-name tail a dotted view name maps to: `forms.date-picker`
/// becomes `Forms\DatePicker`, matching Laravel's own
/// `ComponentTagCompiler::formatClassName()`.
///
/// `None` when a segment holds a character a class name cannot, so the
/// lookup is skipped rather than built from garbage.
fn class_name_for_view_tail(dotted: &str) -> Option<String> {
    let mut out = String::with_capacity(dotted.len());
    for segment in dotted.split('.') {
        if segment.is_empty() {
            return None;
        }
        if !out.is_empty() {
            out.push('\\');
        }
        let mut capitalise_next = true;
        for ch in segment.chars() {
            if ch == '-' || ch == '_' {
                capitalise_next = true;
                continue;
            }
            if !ch.is_ascii_alphanumeric() {
                return None;
            }
            if capitalise_next {
                out.extend(ch.to_uppercase());
                capitalise_next = false;
            } else {
                out.push(ch);
            }
        }
    }
    (!out.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_tail_becomes_a_studly_class_path() {
        assert_eq!(class_name_for_view_tail("alert").as_deref(), Some("Alert"));
        assert_eq!(
            class_name_for_view_tail("forms.date-picker").as_deref(),
            Some("Forms\\DatePicker")
        );
        assert_eq!(
            class_name_for_view_tail("create_refund").as_deref(),
            Some("CreateRefund")
        );
        // An already-camelCased segment keeps its inner capitals.
        assert_eq!(
            class_name_for_view_tail("userProfile").as_deref(),
            Some("UserProfile")
        );
    }

    #[test]
    fn a_tail_that_cannot_be_a_class_name_resolves_to_nothing() {
        assert_eq!(class_name_for_view_tail(""), None);
        assert_eq!(class_name_for_view_tail("alert."), None);
        assert_eq!(class_name_for_view_tail("mail::message"), None);
    }

    /// A package registers its component classes under a tag prefix, and
    /// the views it publishes under that prefix are backed by them.
    #[test]
    fn a_registered_namespace_backs_the_views_under_its_prefix() {
        let dir = tempfile::tempdir().unwrap();
        let write = |relative: &str, content: &str| {
            let path = dir.path().join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, content).unwrap();
        };
        write(
            "composer.json",
            r#"{"autoload": {"psr-4": {
                "Nightshade\\": "packages/nightshade/src/",
                "Illuminate\\": "stubs/Illuminate/"
            }}}"#,
        );
        write(
            "stubs/Illuminate/View/Component.php",
            "<?php\nnamespace Illuminate\\View;\n\
             abstract class Component { public function render() {} }\n",
        );
        write(
            "packages/nightshade/src/Views/Components/Calendar.php",
            "<?php\nnamespace Nightshade\\Views\\Components;\n\
             use Illuminate\\View\\Component;\n\
             class Calendar extends Component {\n\
                 public string $month = '';\n\
                 public function render() {}\n\
             }\n",
        );

        let (mappings, _) = crate::composer::parse_composer_json(dir.path());
        let backend = Backend::new_test_with_workspace(dir.path().to_path_buf(), mappings);
        backend
            .laravel
            .provider_resources
            .write()
            .class_component_namespaces
            .push((
                "nightshade".to_string(),
                "Nightshade\\Views\\Components".to_string(),
            ));

        let declares_month = |view_name: &str| {
            backend
                .blade_backing_class_vars(&[view_name.to_string()])
                .0
                .iter()
                .any(|(name, ty)| name == "month" && ty == "string")
        };
        assert!(declares_month("nightshade::calendar"));
        // A package that keeps its component views under the same
        // `components.` convention the application uses.
        assert!(declares_month("nightshade::components.calendar"));
        assert!(!declares_month("nightshade::missing"));
    }
}
