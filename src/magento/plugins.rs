//! Magento plugins: the classes a `di.xml` registers on a type to run
//! before, after, or around its methods.
//!
//! ```xml
//! <type name="Magento\Quote\Model\Quote">
//!     <plugin name="acme_cart_limit" type="Acme\Shop\Plugin\CartLimit"/>
//! </type>
//! ```
//!
//! A public method of the plugin class whose name starts with `before`,
//! `around`, or `after` intercepts the method the rest of its name names,
//! with its first letter lowered (`beforeAddProduct()` is about
//! `addProduct()`), as `Interception\Definition\Runtime` reads it.  A plugin
//! registered on a class or an interface runs for every class below it too.
//! A plugin registered on a virtual type never runs: the interceptor looks
//! plugins up by the class it extends.

use std::collections::HashSet;

use tower_lsp_server::gen_lsp_types::{Diagnostic, DiagnosticSeverity, Location};

use crate::Backend;
use crate::atom::atom;
use crate::class_lookup::{Fqn, ResolvedClassLoader};
use crate::diagnostics::helpers::FileDiagnosticContext;
use crate::php_type::PhpType;
use crate::types::{ClassInfo, MethodInfo, Visibility};

use super::di::DiConfig;

/// Diagnostic code for a plugin Magento never runs or cannot call.
pub(crate) const INVALID_MAGENTO_PLUGIN_CODE: &str = "invalid_magento_plugin";

/// The interface that marks a class Magento generates no interceptor for,
/// as `InterceptableValidator` reads it: the proxies implement it.
const NONINTERCEPTABLE_INTERFACE: &str =
    "Magento\\Framework\\ObjectManager\\NoninterceptableInterface";

/// Why Magento's interceptor never runs a plugin on a class.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NeverIntercepted {
    /// The class is final, so no interceptor can extend it.
    Final,
    /// The class implements `NoninterceptableInterface`.
    Noninterceptable,
}

/// When a plugin method runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PluginKind {
    Before,
    Around,
    After,
}

/// The kind of plugin method `name` is and the name of the method it
/// intercepts.  `None` for a method that intercepts nothing.
pub(crate) fn intercepted_method(name: &str) -> Option<(PluginKind, String)> {
    let (kind, rest) = if let Some(rest) = name.strip_prefix("before") {
        (PluginKind::Before, rest)
    } else if let Some(rest) = name.strip_prefix("around") {
        (PluginKind::Around, rest)
    } else {
        (PluginKind::After, name.strip_prefix("after")?)
    };
    let mut chars = rest.chars();
    let first = chars.next()?;
    let mut method = String::with_capacity(rest.len());
    method.push(first.to_ascii_lowercase());
    method.push_str(chars.as_str());
    Some((kind, method))
}

/// Why Magento's interceptor leaves `method` alone, or `None` when it
/// intercepts it.  Magento intercepts the public methods that are not
/// static, final, a constructor or destructor, or one of the few it
/// excludes by name.
pub(crate) fn not_intercepted(method: &MethodInfo) -> Option<&'static str> {
    let name = method.name.as_str();
    if name.eq_ignore_ascii_case("__construct") {
        Some("a constructor")
    } else if name.eq_ignore_ascii_case("__destruct") {
        Some("a destructor")
    } else if method.visibility != Visibility::Public {
        Some("not public")
    } else if method.is_static {
        Some("static")
    } else if method.is_final {
        Some("final")
    } else if ["__sleep", "__wakeup", "__clone", "_resetState"]
        .iter()
        .any(|excluded| name.eq_ignore_ascii_case(excluded))
    {
        Some("one Magento never intercepts")
    } else {
        None
    }
}

/// Whether `ty` names `self`, `static`, `parent`, or `$this`, which mean a
/// class only relative to the method declaring them.
pub(crate) fn is_relative(ty: &PhpType) -> bool {
    let text = ty.to_string();
    text.contains("$this")
        || text
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '\\'))
            .any(|word| {
                ["self", "static", "parent"]
                    .iter()
                    .any(|relative| word.eq_ignore_ascii_case(relative))
            })
}

/// The value an `after` plugin of `origin` receives as its result, for a
/// method that declares a native return type: `null` for `void`, the
/// subject for `self`, `static`, and `$this`, and otherwise the return type
/// with its names resolved (the native one is kept as written).
fn result_type(origin: &MethodInfo, subject: &str) -> Option<PhpType> {
    let native = origin.native_return_type.as_ref()?;
    if native.is_void() {
        return Some(PhpType::null());
    }
    let returned = origin.return_type.as_ref()?;
    let text = returned.to_string();
    if ["self", "static", "$this"]
        .iter()
        .any(|relative| text.eq_ignore_ascii_case(relative))
    {
        return Some(PhpType::named(atom(subject)));
    }
    (!is_relative(returned) && !text.eq_ignore_ascii_case("never")).then(|| returned.clone())
}

/// A plugin method that intercepts some method.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PluginMethod {
    /// The plugin's class.
    pub(crate) class: String,
    /// The plugin method's name.
    pub(crate) method: String,
}

impl Backend {
    /// Why Magento's interceptor never runs a plugin on `class`, or `None`
    /// when it may: a final class cannot be extended, and Magento generates
    /// no interceptor for a class that implements `NoninterceptableInterface`.
    pub(crate) fn magento_never_intercepted(&self, class: &ClassInfo) -> Option<NeverIntercepted> {
        if class.kind != crate::types::ClassLikeKind::Class {
            return None;
        }
        if class.is_final {
            return Some(NeverIntercepted::Final);
        }
        let class_loader = |name: Fqn<'_>| self.find_or_load_class(&name);
        crate::class_lookup::is_subtype_of(class, NONINTERCEPTABLE_INTERFACE, &class_loader)
            .then_some(NeverIntercepted::Noninterceptable)
    }

    /// The class `name`, a type or plugin `di.xml` names, is: a virtual
    /// type's class, or the class of that name.
    fn magento_di_class_name(config: &DiConfig, name: &str) -> String {
        config
            .virtual_type_class(name, None)
            .unwrap_or_else(|| name.to_string())
    }

    /// `class` and every class and interface above it.
    fn class_and_ancestors(&self, class: &ClassInfo) -> HashSet<String> {
        let mut seen: HashSet<String> = HashSet::new();
        seen.insert(class.fqn().to_string());
        let mut pending: Vec<String> = class
            .parent_class
            .iter()
            .chain(class.interfaces.iter())
            .map(|name| name.to_string())
            .collect();
        while let Some(name) = pending.pop() {
            if !seen.insert(name.clone()) {
                continue;
            }
            if let Some(ancestor) = self.find_or_load_class(&name) {
                pending.extend(
                    ancestor
                        .parent_class
                        .iter()
                        .chain(ancestor.interfaces.iter())
                        .map(|name| name.to_string()),
                );
            }
        }
        seen
    }

    /// The plugin methods that intercept `method` of `class`: those of the
    /// plugins registered on it or on a class or interface above it, and
    /// with `below`, on a class below it, whose methods override or inherit
    /// it.
    pub(crate) fn magento_plugin_methods(
        &self,
        class: &str,
        method: &str,
        below: bool,
    ) -> Vec<PluginMethod> {
        if !self.is_magento_project() {
            return Vec::new();
        }
        let config = self.magento_di();
        if config.plugins().is_empty() {
            return Vec::new();
        }
        let Some(target) = self.find_or_load_class(class) else {
            return Vec::new();
        };
        let ancestors = self.class_and_ancestors(&target);
        let class_loader = |name: Fqn<'_>| self.find_or_load_class(&name);
        let candidates: Vec<&super::di::Plugin> = if below {
            config.plugins().iter().collect()
        } else {
            ancestors
                .iter()
                .flat_map(|ancestor| config.plugins_on(ancestor))
                .collect()
        };
        let mut out: Vec<PluginMethod> = Vec::new();
        for plugin in candidates {
            if config.is_virtual_type(&plugin.subject) {
                continue;
            }
            let plugin_class = Self::magento_di_class_name(&config, &plugin.class);
            let Some(plugin_info) = self.find_or_load_class(&plugin_class) else {
                continue;
            };
            let methods: Vec<&MethodInfo> = plugin_info
                .methods
                .iter()
                .filter(|candidate| {
                    candidate.visibility == Visibility::Public
                        && intercepted_method(&candidate.name).is_some_and(|(_, intercepted)| {
                            intercepted.eq_ignore_ascii_case(method)
                        })
                })
                .map(|candidate| candidate.as_ref())
                .collect();
            if methods.is_empty() {
                continue;
            }
            let related = ancestors.contains(&plugin.subject)
                || (below
                    && self
                        .find_or_load_class(&plugin.subject)
                        .is_some_and(|subject| {
                            crate::class_lookup::is_subtype_of(&subject, class, &class_loader)
                        }));
            if !related {
                continue;
            }
            for found in methods {
                let entry = PluginMethod {
                    class: plugin_info.fqn().to_string(),
                    method: found.name.to_string(),
                };
                if !out.contains(&entry) {
                    out.push(entry);
                }
            }
        }
        out
    }

    /// The methods of `class`'s own that plugins intercept, each with the
    /// number of plugins intercepting it and where their methods are
    /// declared: the plugins registered on it or on a class or interface
    /// above it.  A class Magento never intercepts and the methods its
    /// interceptor leaves alone have none.
    pub(crate) fn magento_intercepted_methods(
        &self,
        class: &ClassInfo,
    ) -> Vec<(crate::atom::Atom, usize, Vec<Location>)> {
        if !self.is_magento_project() {
            return Vec::new();
        }
        let config = self.magento_di();
        if config.plugins().is_empty() {
            return Vec::new();
        }
        let mut ancestors: Vec<String> = self.class_and_ancestors(class).into_iter().collect();
        ancestors.sort_unstable();
        // Each plugin method, by the lowercased name of what it intercepts.
        let mut intercepting: Vec<(String, PluginMethod)> = Vec::new();
        for plugin in ancestors.iter().flat_map(|name| config.plugins_on(name)) {
            if config.is_virtual_type(&plugin.subject) {
                continue;
            }
            let plugin_class = Self::magento_di_class_name(&config, &plugin.class);
            let Some(plugin_info) = self.find_or_load_class(&plugin_class) else {
                continue;
            };
            for candidate in &plugin_info.methods {
                if candidate.visibility != Visibility::Public {
                    continue;
                }
                let Some((_, intercepted)) = intercepted_method(&candidate.name) else {
                    continue;
                };
                let entry = (
                    intercepted.to_ascii_lowercase(),
                    PluginMethod {
                        class: plugin_info.fqn().to_string(),
                        method: candidate.name.to_string(),
                    },
                );
                if !intercepting.contains(&entry) {
                    intercepting.push(entry);
                }
            }
        }
        drop(config);
        if intercepting.is_empty() || self.magento_never_intercepted(class).is_some() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for method in &class.methods {
            if method.name_offset == 0 || method.is_virtual || not_intercepted(method).is_some() {
                continue;
            }
            let lower = method.name.to_ascii_lowercase();
            let mut plugins: Vec<&str> = Vec::new();
            let mut locations: Vec<Location> = Vec::new();
            for (_, found) in intercepting.iter().filter(|(name, _)| *name == lower) {
                if !plugins.contains(&found.class.as_str()) {
                    plugins.push(&found.class);
                }
                if let Some(location) =
                    self.class_member_declaration_location(&found.class, &found.method, false)
                    && !locations.contains(&location)
                {
                    locations.push(location);
                }
            }
            if !plugins.is_empty() {
                out.push((method.name, plugins.len(), locations));
            }
        }
        out
    }

    /// Where the plugin methods that intercept `method` of any of
    /// `classes`, or of a class above or below one, are declared.
    pub(crate) fn magento_plugin_method_locations(
        &self,
        classes: &[String],
        method: &str,
    ) -> Vec<Location> {
        let mut locations: Vec<Location> = Vec::new();
        for class in classes {
            for found in self.magento_plugin_methods(class, method, true) {
                if let Some(location) =
                    self.class_member_declaration_location(&found.class, &found.method, false)
                    && !locations.contains(&location)
                {
                    locations.push(location);
                }
            }
        }
        locations
    }

    /// The hover lines that list the plugins intercepting `method` when it
    /// is called on a `class`.
    pub(crate) fn magento_plugin_hover_lines(&self, class: &str, method: &str) -> Vec<String> {
        let methods = self.magento_plugin_methods(class, method, false);
        if methods.is_empty() {
            return Vec::new();
        }
        let list: Vec<String> = methods
            .iter()
            .map(|found| format!("- `\\{}::{}()`", found.class, found.method))
            .collect();
        vec![format!(
            "Magento plugins intercept it:\n{}",
            list.join("\n")
        )]
    }

    /// Go to the methods the plugin method `name`, declared at `offset` in
    /// `uri`, intercepts: the method of that name of each type its class
    /// is registered on.  `None` when it is no plugin method.
    pub(crate) fn magento_plugin_method_definitions(
        &self,
        uri: &str,
        offset: u32,
        name: &str,
    ) -> Option<Vec<Location>> {
        if !self.is_magento_project() {
            return None;
        }
        let (_, intercepted) = intercepted_method(name)?;
        let ctx = self.file_context(uri);
        let class = crate::class_lookup::find_class_at_offset(&ctx.classes, offset)?;
        if class
            .get_method(name)
            .is_none_or(|method| method.visibility != Visibility::Public)
        {
            return None;
        }
        let config = self.magento_di();
        let subjects: Vec<String> = config
            .plugins_of_class(&class.fqn())
            .map(|plugin| Self::magento_di_class_name(&config, &plugin.subject))
            .collect();
        drop(config);
        let mut locations: Vec<Location> = Vec::new();
        for subject in subjects {
            if let Some(location) =
                self.class_member_declaration_location(&subject, &intercepted, false)
                && !locations.contains(&location)
            {
                locations.push(location);
            }
        }
        (!locations.is_empty()).then_some(locations)
    }

    /// Report the plugin methods of the file's plugin classes that Magento
    /// never calls or cannot call: one whose types have no method of its
    /// name, one for a method Magento does not intercept, and one whose
    /// parameters cannot take what Magento passes.
    ///
    /// A type that does not load, a class Magento never intercepts, and a
    /// virtual type are left to the `di.xml` that registers the plugin on
    /// them.
    pub(crate) fn collect_magento_plugin_diagnostics(
        &self,
        ctx: &FileDiagnosticContext,
        uri: &str,
        content: &str,
        out: &mut Vec<Diagnostic>,
    ) {
        if !self.is_magento_project() {
            return;
        }
        let config = self.magento_di();
        if config.plugins().is_empty() {
            return;
        }
        let class_loader = |name: Fqn<'_>| self.find_or_load_class(&name);
        for class in &ctx.file.classes {
            let mut subjects: Vec<&str> = Vec::new();
            for plugin in config.plugins_of_class(&class.fqn()) {
                if !subjects.contains(&plugin.subject.as_str()) {
                    subjects.push(&plugin.subject);
                }
            }
            if subjects.is_empty() {
                continue;
            }
            for method in class.methods.iter() {
                if method.visibility != Visibility::Public
                    || method.is_virtual
                    || method.name_offset == 0
                {
                    continue;
                }
                let Some((kind, intercepted)) = intercepted_method(&method.name) else {
                    continue;
                };
                let Some(message) = self.plugin_method_problem(
                    &config,
                    &subjects,
                    method,
                    kind,
                    &intercepted,
                    &class_loader,
                ) else {
                    continue;
                };
                let start = method.name_offset as usize;
                let Some(range) =
                    self.offset_range_to_lsp_range(uri, content, start, start + method.name.len())
                else {
                    continue;
                };
                out.push(crate::diagnostics::helpers::make_diagnostic(
                    range,
                    DiagnosticSeverity::Warning,
                    INVALID_MAGENTO_PLUGIN_CODE,
                    message,
                ));
            }
        }
    }

    /// Report the plugins `content`, the `di.xml` at `uri`, disables by a
    /// name no `di.xml` registers a plugin by on its type or on one of the
    /// type's ancestors, whose plugins it inherits, where the declaration
    /// reaches it (see [`DiConfig::declares_plugin`]).  Such a declaration
    /// turns nothing off, and Magento says nothing.
    ///
    /// Left alone until Magento's own modules are installed, since theirs
    /// are the plugins a project turns off, and for a type that or one of
    /// whose ancestors does not load.
    pub(crate) fn collect_disabled_plugin_diagnostics(
        &self,
        uri: &str,
        content: &str,
        out: &mut Vec<Diagnostic>,
    ) {
        let file = super::di::read_di_file(content);
        let mut disables = file
            .plugins
            .iter()
            .filter(|plugin| plugin.disabled == Some(true) && plugin.class.is_none())
            .peekable();
        if disables.peek().is_none() || !self.magento_core_installed() {
            return;
        }
        let area = super::Area::of_config_uri(uri);
        let config = self.magento_di();
        let mut lineages: std::collections::HashMap<&str, Option<Vec<String>>> =
            std::collections::HashMap::new();
        for disable in disables {
            let Some(subjects) = lineages
                .entry(disable.subject.as_str())
                .or_insert_with(|| self.magento_plugin_lineage(&config, &disable.subject, area))
            else {
                continue;
            };
            let declared_here = file.plugins.iter().any(|plugin| {
                plugin.class.is_some()
                    && plugin.name == disable.name
                    && subjects
                        .iter()
                        .any(|subject| subject.eq_ignore_ascii_case(&plugin.subject))
            });
            if declared_here || config.declares_plugin(subjects, &disable.name, area) {
                continue;
            }
            let scope = area
                .map(|area| format!(" globally or in the {} area", area.folder()))
                .unwrap_or_default();
            out.push(crate::diagnostics::helpers::make_diagnostic(
                disable.range,
                DiagnosticSeverity::Warning,
                INVALID_MAGENTO_PLUGIN_CODE,
                format!(
                    "No plugin '{}' is registered on {} or its ancestors{scope}, so this disables nothing",
                    disable.name, disable.subject
                ),
            ));
        }
    }

    /// `subject` and every type whose plugins it inherits, as
    /// `PluginListGenerator::inheritPlugins()` walks them: a virtual type's
    /// class, and a class's parent and interfaces, theirs in turn.  `None`
    /// when one of them is neither a virtual type nor a class that loads.
    fn magento_plugin_lineage(
        &self,
        config: &DiConfig,
        subject: &str,
        area: Option<super::Area>,
    ) -> Option<Vec<String>> {
        let mut lineage: Vec<String> = Vec::new();
        let mut pending: Vec<String> = vec![subject.to_string()];
        while let Some(name) = pending.pop() {
            if lineage
                .iter()
                .any(|known| known.eq_ignore_ascii_case(&name))
            {
                continue;
            }
            if let Some(class) = config.virtual_type_class(&name, area) {
                pending.push(class);
            } else {
                let class = self.find_or_load_class(&name)?;
                pending.extend(
                    class
                        .parent_class
                        .iter()
                        .chain(class.interfaces.iter())
                        .map(|ancestor| ancestor.trim_start_matches('\\'))
                        // PHP's stubs declare `\Traversable` to extend
                        // `iterable`, which is no class.
                        .filter(|ancestor| crate::php_type::is_class_like_name(ancestor))
                        .map(str::to_string),
                );
            }
            lineage.push(name);
        }
        Some(lineage)
    }

    /// What keeps Magento from calling `method`, a plugin method of a class
    /// registered on `subjects`.
    fn plugin_method_problem(
        &self,
        config: &DiConfig,
        subjects: &[&str],
        method: &MethodInfo,
        kind: PluginKind,
        intercepted: &str,
        class_loader: &ResolvedClassLoader<'_>,
    ) -> Option<String> {
        let mut found: Vec<(&str, MethodInfo)> = Vec::new();
        let mut missing: Vec<&str> = Vec::new();
        for subject in subjects {
            if config.is_virtual_type(subject) {
                continue;
            }
            let class = self.find_or_load_class(subject)?;
            if self.magento_never_intercepted(&class).is_some() {
                continue;
            }
            let merged = crate::virtual_members::resolve_class_fully_cached(
                &class,
                class_loader,
                &self.resolved_class_cache,
            );
            match merged.methods.iter().find(|candidate| {
                !candidate.is_virtual && candidate.name.eq_ignore_ascii_case(intercepted)
            }) {
                Some(origin) => found.push((subject, MethodInfo::clone(origin))),
                None => missing.push(subject),
            }
        }
        if found.is_empty() {
            return (!missing.is_empty()).then(|| {
                format!(
                    "{} has no method {intercepted}(), so Magento never calls {}()",
                    missing.join(" or "),
                    method.name
                )
            });
        }
        let intercepted_by: Vec<&(&str, MethodInfo)> = found
            .iter()
            .filter(|(_, origin)| not_intercepted(origin).is_none())
            .collect();
        if intercepted_by.is_empty() {
            let (subject, origin) = &found[0];
            let reason = not_intercepted(origin).unwrap_or_default();
            return Some(format!(
                "Magento cannot intercept {subject}::{}(), which is {reason}",
                origin.name
            ));
        }
        intercepted_by.iter().find_map(|(subject, origin)| {
            signature_problem(method, kind, subject, origin, class_loader)
        })
    }
}

/// What in `method`'s parameters cannot take what Magento passes a plugin
/// method of `kind` for `origin`, a method of `subject`: the subject first,
/// then for an `around` method the callable that proceeds and for an
/// `after` method the result, then the arguments `origin` was called with.
///
/// A parameter is only reported when its type and what it is given have
/// no value in common, so neither is a subtype of the other.  A narrower
/// one is common practice (the concrete class behind the interface a
/// method returns) and fails only for a value the plugin does not expect.
/// Only native parameter types are compared, as only they fail a call.
fn signature_problem(
    method: &MethodInfo,
    kind: PluginKind,
    subject: &str,
    origin: &MethodInfo,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<String> {
    let accepts = |given: &PhpType, declared: &PhpType| {
        crate::class_lookup::is_subtype_of_typed(given, declared, class_loader)
    };
    let can_match =
        |given: &PhpType, declared: &PhpType| accepts(given, declared) || accepts(declared, given);
    let parameters = &method.parameters;
    let first = parameters.first()?;
    if let Some(declared) = &first.native_type_hint
        && !can_match(&PhpType::named(atom(subject)), declared)
    {
        return Some(format!(
            "The subject {} is typed {declared}, which {subject} is not",
            first.name
        ));
    }
    let mut rest = &parameters[1..];
    match kind {
        PluginKind::Before => {}
        PluginKind::Around => {
            let proceed = rest.first()?;
            if let Some(declared) = &proceed.native_type_hint
                && !accepts(&PhpType::named(atom("Closure")), declared)
            {
                return Some(format!(
                    "{} receives the callable that proceeds, but is typed {declared}",
                    proceed.name
                ));
            }
            rest = &rest[1..];
        }
        PluginKind::After => {
            let result = rest.first()?;
            if let Some(declared) = &result.native_type_hint
                && let Some(returned) = result_type(origin, subject)
                && !can_match(&returned, declared)
            {
                return Some(format!(
                    "{} receives what {subject}::{}() returns, {returned}, but is typed {declared}",
                    result.name, origin.name
                ));
            }
            rest = &rest[1..];
        }
    }
    let arguments = &origin.parameters;
    for (at, parameter) in rest.iter().enumerate() {
        if parameter.is_variadic {
            break;
        }
        let Some(argument) = arguments.get(at) else {
            if arguments.last().is_some_and(|last| last.is_variadic) || !parameter.is_required {
                break;
            }
            return Some(format!(
                "{} is required, but {subject}::{}() takes no argument for it",
                parameter.name, origin.name
            ));
        };
        if argument.is_variadic {
            break;
        }
        // Magento passes the arguments the call gave, not the defaults of
        // those it left out.
        if parameter.is_required && !argument.is_required {
            return Some(format!(
                "{} is required, but a call to {subject}::{}() may leave out {}",
                parameter.name, origin.name, argument.name
            ));
        }
        if let (Some(declared), Some(given)) =
            (&parameter.native_type_hint, &argument.native_type_hint)
            && !is_relative(given)
            && !can_match(given, declared)
        {
            return Some(format!(
                "{} is typed {declared}, but receives {}, typed {given} in {subject}::{}()",
                parameter.name, argument.name, origin.name
            ));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugin_methods_name_the_method_they_intercept() {
        assert_eq!(
            intercepted_method("beforeAddProduct"),
            Some((PluginKind::Before, "addProduct".to_string()))
        );
        assert_eq!(
            intercepted_method("aroundSave"),
            Some((PluginKind::Around, "save".to_string()))
        );
        assert_eq!(
            intercepted_method("afterGetURL"),
            Some((PluginKind::After, "getURL".to_string()))
        );
        assert_eq!(intercepted_method("after"), None);
        assert_eq!(intercepted_method("execute"), None);
        assert_eq!(intercepted_method("BeforeSave"), None);
    }

    #[test]
    fn relative_types_are_recognised() {
        assert!(is_relative(&PhpType::parse("?static")));
        assert!(is_relative(&PhpType::parse("self|int")));
        assert!(!is_relative(&PhpType::parse("Acme\\Selfish")));
    }
}
