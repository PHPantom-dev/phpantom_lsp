//! The services Sylius' ResourceBundle registers for each resource.
//!
//! A bundle built on ResourceBundle names its resources in its
//! configuration tree, and its extension hands them to
//! `registerResources('sylius', …)`, which registers
//! `sylius.repository.promotion`, `sylius.factory.promotion`,
//! `sylius.manager.promotion` and `sylius.controller.promotion` for the
//! `promotion` resource, with a `sylius.model.promotion.class` parameter for
//! each class, at compile time.  No service file names them, so they are
//! worked out from where the resources are configured: the defaults the
//! bundle's `DependencyInjection/Configuration.php` declares, then the YAML
//! the bundles ship (Sylius keeps its application configuration in its
//! bundles' `Resources/config`), then the application's `config/packages`,
//! each overriding the classes the ones before configured.  The
//! application's own resources, under `sylius_resource`, are named with
//! their application (`app.book`).
//!
//! A repository and a factory carry the resource's model as their type
//! argument, so what `find()` and `createNew()` return is typed.  Each
//! environment a `when@env` block or a `config/packages/<env>/` folder
//! configures gives the services it changes as declarations of their own,
//! the way every environment's service definitions are read.

use std::collections::HashMap;
use std::sync::Arc;

use mago_syntax::cst::*;

use super::ContainerValue;
use crate::Backend;
use crate::atom::atom;
use crate::php_type::PhpType;
use crate::symbol_map::{StringKeyKind, SymbolMap};

/// ResourceBundle's Doctrine ORM driver, the only one whose default
/// repository and manager are known.
const DRIVER_DOCTRINE_ORM: &str = "doctrine/orm";

/// The configuration key the application's own resources are under.
const APPLICATION_RESOURCES: &str = "sylius_resource";

/// The classes ResourceBundle uses when a resource configures none.
const DEFAULT_REPOSITORY: &str = "Sylius\\Bundle\\ResourceBundle\\Doctrine\\ORM\\EntityRepository";
const DEFAULT_FACTORY: &str = "Sylius\\Resource\\Factory\\Factory";
const DEFAULT_CONTROLLER: &str = "Sylius\\Bundle\\ResourceBundle\\Controller\\ResourceController";
const ORM_MANAGER: &str = "Doctrine\\ORM\\EntityManagerInterface";

/// One resource as one file configures it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Resource {
    /// Its name within the bundle (`promotion`, `promotion_translation`):
    /// the keys it is under, joined.
    name: String,
    /// The keys it is under in `resources`.  A default under a prototype
    /// has a `*` key, which stands for any one key.
    path: Vec<String>,
    /// The classes it configures (`model`, `repository`, …), each a class
    /// name or a `%parameter%`.
    classes: Vec<(String, String)>,
    /// The driver an application resource configures for itself.
    driver: Option<String>,
    /// Where its innermost key is written.
    start: u32,
    end: u32,
}

impl Resource {
    fn class(&self, kind: &str) -> Option<&str> {
        self.classes
            .iter()
            .find(|(known, _)| known == kind)
            .map(|(_, class)| class.as_str())
    }

    fn set_class(&mut self, kind: &str, class: String) {
        match self.classes.iter_mut().find(|(known, _)| known == kind) {
            Some((_, known)) => *known = class,
            None => self.classes.push((kind.to_string(), class)),
        }
    }
}

/// What one YAML file configures for one bundle's resources, in one
/// environment (`None` for every one).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ResourceConfig {
    alias: String,
    env: Option<String>,
    driver: Option<String>,
    resources: Vec<Resource>,
}

/// What a bundle's `DependencyInjection` declares about its resources.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ResourceBundle {
    /// Its configuration key (`sylius_promotion`).
    alias: String,
    /// The application its extension registers the resources under.
    application: String,
    /// Its default driver, when it can be read.
    driver: Option<String>,
    defaults: Vec<Resource>,
}

/// What a file says about resources.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ResourceSource {
    Bundle(ResourceBundle),
    Config(Vec<ResourceConfig>),
}

/// A service or parameter ResourceBundle registers, and where the resource
/// it is registered for is configured.
#[derive(Debug, Clone, PartialEq)]
struct Generated {
    kind: StringKeyKind,
    key: String,
    start: u32,
    end: u32,
    values: Vec<ContainerValue>,
}

/// The services and parameters ResourceBundle registers, by the file that
/// configures each resource last.
#[derive(Default)]
pub(crate) struct ResourceDeclarations {
    files: Vec<(String, Vec<Generated>)>,
    /// The map a visitor is handed: the declarations are no file's spans.
    empty: SymbolMap,
}

// ─── Configuration.php ──────────────────────────────────────────────────────

/// The application name and driver an extension's `registerResources()`
/// call passes; the driver is `None` when it is no string (usually
/// `$config['driver']`).
fn registered_application(
    program: &Program<'_>,
    content: &str,
) -> Option<(String, Option<String>)> {
    struct Finder;
    type Found = Option<(String, Option<String>)>;
    impl<'ast, 'arena> mago_syntax::walker::Walker<'ast, 'arena, (Found, &str)> for Finder {
        crate::ast_walk::iterative_binary_walk!((Found, &str));

        fn walk_in_method_call(&self, node: &'ast MethodCall<'arena>, found: &mut (Found, &str)) {
            let ClassLikeMemberSelector::Identifier(name) = &node.method else {
                return;
            };
            if found.0.is_some() || !name.value.eq_ignore_ascii_case(b"registerResources") {
                return;
            }
            let mut arguments = node.argument_list.arguments.iter();
            let (Some(Argument::Positional(app)), Some(Argument::Positional(driver))) =
                (arguments.next(), arguments.next())
            else {
                return;
            };
            let Some((app, _, _)) = crate::parser::resolved_string_literal(app.value, found.1)
            else {
                return;
            };
            let driver = crate::parser::resolved_string_literal(driver.value, found.1)
                .map(|(driver, _, _)| driver.to_string());
            found.0 = Some((app.to_string(), driver));
        }
    }
    let mut found = (None, content);
    for statement in program.statements.iter() {
        mago_syntax::walker::Walker::walk_statement(&Finder, statement, &mut found);
    }
    found.0
}

/// Where a builder chain is: on a node (its path) or on its children.
#[derive(Clone, Default)]
struct BuilderAt {
    path: Vec<String>,
    /// Where each node's name is written.
    at: Vec<(u32, u32)>,
    children: bool,
}

/// What a configuration tree declares: its key, its driver's default, and
/// its resources' default classes, in the order they are declared.
#[derive(Default)]
struct TreeReader<'c> {
    content: &'c str,
    alias: Option<String>,
    driver: Option<String>,
    resources: Vec<Resource>,
}

impl TreeReader<'_> {
    /// Follow one builder chain from its receiver, which is taken as the
    /// root: Sylius bundles build `resources` in a method handed the root
    /// node.
    fn chain(&mut self, outer: &MethodCall<'_>, names: &crate::names::OwnedResolvedNames) {
        let mut calls = vec![outer];
        let mut receiver = outer.object;
        loop {
            match crate::parser::unwrap_parens(receiver) {
                Expression::Call(Call::Method(call)) => {
                    calls.push(call);
                    receiver = call.object;
                }
                Expression::Instantiation(new) => {
                    self.tree_builder(new);
                    break;
                }
                _ => break,
            }
        }
        let mut cur = BuilderAt::default();
        for call in calls.into_iter().rev() {
            let ClassLikeMemberSelector::Identifier(name) = &call.method else {
                return;
            };
            let method = name.value.to_ascii_lowercase();
            let first = match call.argument_list.arguments.first() {
                Some(Argument::Positional(argument)) => Some(argument.value),
                _ => None,
            };
            match method.as_slice() {
                b"children" => cur.children = true,
                b"end" => {
                    if cur.children {
                        cur.children = false;
                    } else if let Some(last) = cur.path.pop() {
                        // A node's `end()` is back on its parent's
                        // children; a prototype's on the node it is the
                        // prototype of.
                        cur.at.pop();
                        cur.children = last != "*";
                    }
                }
                _ if method.ends_with(b"node") && cur.children => {
                    let Some((node, start, end)) = first.and_then(|value| {
                        crate::parser::resolved_string_literal(value, self.content)
                    }) else {
                        return;
                    };
                    cur.path.push(node.to_string());
                    cur.at.push((start as u32, end as u32));
                    cur.children = false;
                }
                _ if method.ends_with(b"prototype") && !cur.children => {
                    // A prototype is a node of its own, with no name, that
                    // its `end()` closes.
                    use mago_span::HasSpan;
                    let span = name.span();
                    cur.path.push("*".to_string());
                    cur.at.push((span.start.offset, span.end.offset));
                }
                b"defaultvalue" if !cur.children => {
                    if let Some(value) = first {
                        self.default_value(&cur, value, names);
                    }
                }
                _ => {}
            }
        }
    }

    /// The configuration key a `new TreeBuilder('key')` names.
    fn tree_builder(&mut self, new: &Instantiation<'_>) {
        if self.alias.is_some() {
            return;
        }
        let Expression::Identifier(class) = new.class else {
            return;
        };
        let written = crate::atom::bytes_to_str(class.value());
        if !written
            .rsplit('\\')
            .next()
            .is_some_and(|short| short.eq_ignore_ascii_case("TreeBuilder"))
        {
            return;
        }
        if let Some(Argument::Positional(key)) = new
            .argument_list
            .as_ref()
            .and_then(|list| list.arguments.first())
            && let Some((key, _, _)) =
                crate::parser::resolved_string_literal(key.value, self.content)
        {
            self.alias = Some(key.to_string());
        }
    }

    /// Record a node's default when it is a resource's class or the
    /// driver.
    fn default_value(
        &mut self,
        at: &BuilderAt,
        value: &Expression<'_>,
        names: &crate::names::OwnedResolvedNames,
    ) {
        let path = &at.path;
        if path.len() == 1 && path[0] == "driver" {
            self.driver = self.driver_value(value);
            return;
        }
        let Some(resources) = path.iter().position(|key| key == "resources") else {
            return;
        };
        let n = path.len();
        if n < resources + 4 || path[n - 2] != "classes" {
            return;
        }
        let Some(class) = self.class_name(value, names) else {
            return;
        };
        let keys = &path[resources + 1..n - 2];
        let name = keys.join("_");
        let resource = match self.resources.iter().position(|known| known.name == name) {
            Some(at) => &mut self.resources[at],
            None => {
                let (start, end) = at.at[n - 3];
                self.resources.push(Resource {
                    name,
                    path: keys.to_vec(),
                    classes: Vec::new(),
                    driver: None,
                    start,
                    end,
                });
                self.resources.last_mut().expect("just pushed")
            }
        };
        resource.set_class(&path[n - 1], class);
    }

    /// The class a default names: `Foo::class`, or a string.
    fn class_name(
        &self,
        value: &Expression<'_>,
        names: &crate::names::OwnedResolvedNames,
    ) -> Option<String> {
        if let Some((text, _, _)) = crate::parser::resolved_string_literal(value, self.content) {
            return Some(text.strip_prefix('\\').unwrap_or(text).to_string());
        }
        names.class_fetch_fqn(value)
    }

    /// A driver default: a string, or ResourceBundle's
    /// `DRIVER_DOCTRINE_ORM` constant.
    fn driver_value(&self, value: &Expression<'_>) -> Option<String> {
        if let Some((text, _, _)) = crate::parser::resolved_string_literal(value, self.content) {
            return Some(text.to_string());
        }
        let Expression::Access(Access::ClassConstant(access)) = value else {
            return None;
        };
        let ClassLikeConstantSelector::Identifier(constant) = &access.constant else {
            return None;
        };
        constant
            .value
            .eq_ignore_ascii_case(b"DRIVER_DOCTRINE_ORM")
            .then(|| DRIVER_DOCTRINE_ORM.to_string())
    }
}

/// Finds every builder chain of a file, and the `new TreeBuilder()` that
/// names its key.
struct ChainWalker<'n> {
    names: &'n crate::names::OwnedResolvedNames,
}

impl<'ast, 'arena, 'c> mago_syntax::walker::Walker<'ast, 'arena, TreeReader<'c>>
    for ChainWalker<'_>
{
    crate::ast_walk::iterative_binary_walk!(TreeReader<'c>);

    fn walk_in_instantiation(
        &self,
        node: &'ast Instantiation<'arena>,
        reader: &mut TreeReader<'c>,
    ) {
        reader.tree_builder(node);
    }

    // A chain is read whole from its outermost call, with its arguments: a
    // chain nested in one is not a builder's.
    fn walk_method_call(&self, node: &'ast MethodCall<'arena>, reader: &mut TreeReader<'c>) {
        reader.chain(node, self.names);
    }
}

/// What a bundle's `Configuration.php` declares about its resources, given
/// the source of the extension beside it.  `None` unless the extension
/// registers resources under a literal application name and the
/// configuration names its key.
pub(crate) fn parse_resource_bundle(
    uri: &str,
    configuration: &str,
    extension: &str,
) -> Option<ResourceBundle> {
    let arena = mago_allocator::LocalArena::new();
    let (application, driver) = {
        let file_id = mago_database::file::FileId::new(b"extension");
        let program =
            mago_syntax::parser::parse_file_content(&arena, file_id, extension.as_bytes());
        registered_application(program, extension)?
    };
    let file_id = mago_database::file::FileId::new(uri.as_bytes());
    let program =
        mago_syntax::parser::parse_file_content(&arena, file_id, configuration.as_bytes());
    let resolver = mago_names::resolver::NameResolver::new(&arena);
    let names = crate::names::OwnedResolvedNames::from_resolved(&resolver.resolve(program));
    let mut reader = TreeReader {
        content: configuration,
        ..TreeReader::default()
    };
    let walker = ChainWalker { names: &names };
    for statement in program.statements.iter() {
        mago_syntax::walker::Walker::walk_statement(&walker, statement, &mut reader);
    }
    Some(ResourceBundle {
        alias: reader.alias?,
        application,
        driver: driver.or(reader.driver),
        defaults: reader.resources,
    })
}

// ─── YAML ───────────────────────────────────────────────────────────────────

/// A mapping key and where it is written.
#[derive(Clone, Copy)]
struct YamlKey<'a> {
    name: &'a str,
    start: u32,
    end: u32,
}

/// A YAML scalar without its quotes, a double-quoted one with its escaped
/// backslashes read.
fn yaml_scalar(raw: &str) -> std::borrow::Cow<'_, str> {
    let raw = raw.trim();
    let (inner, (quote, _)) = crate::framework::strip_yaml_quotes(raw);
    if quote == 1 && raw.starts_with('"') && inner.contains("\\\\") {
        return std::borrow::Cow::Owned(inner.replace("\\\\", "\\"));
    }
    std::borrow::Cow::Borrowed(inner)
}

/// Call `visit` for every scalar value of a block mapping, and every value
/// of a one-line flow mapping, with the keys that lead to it.  Sequences
/// and block scalars are skipped.
fn walk_yaml_mappings<'a>(content: &'a str, mut visit: impl FnMut(&[YamlKey<'a>], &str)) {
    let mut open: Vec<(usize, YamlKey<'a>)> = Vec::new();
    let mut skip_deeper_than: Option<usize> = None;
    let mut path: Vec<YamlKey<'a>> = Vec::new();
    for (line_start, line) in crate::framework::line_offsets(content) {
        let semantic = crate::yaml::content_before_comment(line);
        let trimmed = semantic.trim();
        if trimmed.is_empty() {
            continue;
        }
        let indent = crate::framework::leading_spaces(semantic);
        if let Some(deeper) = skip_deeper_than {
            if indent > deeper {
                continue;
            }
            skip_deeper_than = None;
        }
        while open.last().is_some_and(|(at, _)| *at >= indent) {
            open.pop();
        }
        if trimmed.starts_with('-') {
            skip_deeper_than = Some(indent);
            continue;
        }
        let Some((raw_key, key_start)) = super::resources::yaml_mapping_key(semantic, line_start)
        else {
            continue;
        };
        let Some(value) = semantic[key_start - line_start + raw_key.len()..]
            .trim_start()
            .strip_prefix(':')
        else {
            continue;
        };
        if !(value.is_empty() || value.starts_with([' ', '\t'])) {
            continue;
        }
        let (name, (quote, _)) = crate::framework::strip_yaml_quotes(raw_key);
        let start = (key_start + quote) as u32;
        let key = YamlKey {
            name,
            start,
            end: start + name.len() as u32,
        };
        let value = value.trim();
        if value.is_empty() {
            open.push((indent, key));
            continue;
        }
        if value.starts_with(['|', '>']) {
            skip_deeper_than = Some(indent);
            continue;
        }
        path.clear();
        path.extend(open.iter().map(|(_, key)| *key));
        if let Some(flow) = value
            .strip_prefix('{')
            .and_then(|rest| rest.strip_suffix('}'))
        {
            path.push(key);
            for entry in flow.split(',') {
                let Some((inner, inner_value)) = entry.split_once(':') else {
                    continue;
                };
                path.push(YamlKey {
                    name: crate::framework::strip_yaml_quotes(inner.trim()).0,
                    start,
                    end: start + name.len() as u32,
                });
                visit(&path, &yaml_scalar(inner_value));
                path.pop();
            }
        } else {
            path.push(key);
            visit(&path, &yaml_scalar(value));
        }
    }
}

/// The resources a YAML configuration file configures: under each
/// top-level key (or a `when@env` block's), its `driver` and the `classes`
/// of every resource below `resources`, a nested one named by joining its
/// keys (`promotion: translation:` is `promotion_translation`).  `env` is
/// the environment the whole file is for.
pub(crate) fn parse_resource_yaml(content: &str, env: Option<&str>) -> Vec<ResourceConfig> {
    let mut configs: Vec<ResourceConfig> = Vec::new();
    walk_yaml_mappings(content, |path, value| {
        let (env, path) = match path[0].name.strip_prefix("when@") {
            Some(block) => (Some(block), &path[1..]),
            None => (env, path),
        };
        if path.len() < 2 || value.is_empty() {
            return;
        }
        let alias = path[0].name;
        let at = match configs
            .iter()
            .position(|c| c.alias == alias && c.env.as_deref() == env)
        {
            Some(at) => at,
            None => {
                configs.push(ResourceConfig {
                    alias: alias.to_string(),
                    env: env.map(str::to_string),
                    driver: None,
                    resources: Vec::new(),
                });
                configs.len() - 1
            }
        };
        let config = &mut configs[at];
        let n = path.len();
        if n == 2 && path[1].name == "driver" {
            config.driver = Some(value.to_string());
            return;
        }
        if path[1].name != "resources" {
            return;
        }
        let (keys, kind) = if n == 4 && path[3].name == "driver" {
            (&path[2..3], None)
        } else if n >= 5 && path[n - 2].name == "classes" {
            (&path[2..n - 2], Some(path[n - 1].name))
        } else {
            return;
        };
        let names: Vec<String> = keys.iter().map(|key| key.name.to_string()).collect();
        let name = names.join("_");
        let innermost = keys[keys.len() - 1];
        let resource = match config.resources.iter().position(|r| r.name == name) {
            Some(at) => &mut config.resources[at],
            None => {
                config.resources.push(Resource {
                    name,
                    path: names,
                    classes: Vec::new(),
                    driver: None,
                    start: innermost.start,
                    end: innermost.end,
                });
                config.resources.last_mut().expect("just pushed")
            }
        };
        match kind {
            Some(kind) => resource.set_class(kind, value.to_string()),
            None => resource.driver = Some(value.to_string()),
        }
    });
    configs.retain(|config| config.driver.is_some() || !config.resources.is_empty());
    configs
}

/// Whether a YAML file's text can configure resources at all.
pub(crate) fn may_configure_resources(content: &str) -> bool {
    let bytes = content.as_bytes();
    memchr::memmem::find(bytes, b"resources").is_some()
        || memchr::memmem::find(bytes, b"driver").is_some()
}

// ─── Binding ────────────────────────────────────────────────────────────────

/// A resource's classes as configured so far, and where last.
#[derive(Clone)]
struct Entry {
    alias: String,
    resource: Resource,
    /// The file that configures it last.
    source: usize,
}

/// What the configuration says about resources so far.
#[derive(Default, Clone)]
struct ResourceSet {
    applications: HashMap<String, String>,
    drivers: HashMap<String, String>,
    entries: Vec<Entry>,
}

impl ResourceSet {
    fn merge(&mut self, alias: &str, source: usize, resource: &Resource) {
        let entry = match self
            .entries
            .iter()
            .position(|e| e.alias == alias && e.resource.name == resource.name)
        {
            Some(at) => &mut self.entries[at],
            None => {
                self.entries.push(Entry {
                    alias: alias.to_string(),
                    resource: Resource {
                        classes: Vec::new(),
                        driver: None,
                        ..resource.clone()
                    },
                    source,
                });
                self.entries.last_mut().expect("just pushed")
            }
        };
        for (kind, class) in &resource.classes {
            let class = class.strip_prefix('\\').unwrap_or(class);
            entry.resource.set_class(kind, class.to_string());
        }
        if resource.driver.is_some() {
            entry.resource.driver.clone_from(&resource.driver);
        }
        entry.resource.start = resource.start;
        entry.resource.end = resource.end;
        entry.source = source;
    }

    fn apply(&mut self, source: usize, what: &ResourceSource, env: Option<&str>) {
        match what {
            ResourceSource::Bundle(bundle) => {
                self.applications
                    .insert(bundle.alias.clone(), bundle.application.clone());
                if let Some(driver) = &bundle.driver {
                    self.drivers.insert(bundle.alias.clone(), driver.clone());
                }
                for resource in &bundle.defaults {
                    self.merge(&bundle.alias, source, resource);
                }
            }
            ResourceSource::Config(configs) => {
                for config in configs {
                    if config.env.is_some() && config.env.as_deref() != env {
                        continue;
                    }
                    if let Some(driver) = &config.driver {
                        self.drivers.insert(config.alias.clone(), driver.clone());
                    }
                    for resource in &config.resources {
                        self.merge(&config.alias, source, resource);
                    }
                }
            }
        }
    }

    /// The services and parameters ResourceBundle registers for every
    /// resource whose application is known: the bundle's extension names
    /// it, or an application resource's name does (`app.book`).  A class
    /// given as a `%parameter%` other than a resource's model parameter
    /// registers nothing that can be typed.
    fn bind(&self, mut out: impl FnMut(usize, &Resource, StringKeyKind, String, ContainerValue)) {
        let is_template = |entry: &Entry| entry.resource.path.iter().any(|key| key == "*");
        let mut targets: Vec<(&Entry, &str, &str)> = Vec::new();
        let mut models: HashMap<String, &Entry> = HashMap::new();
        for entry in self.entries.iter().filter(|entry| !is_template(entry)) {
            let (app, name) = match self.applications.get(&entry.alias) {
                Some(app) => (app.as_str(), entry.resource.name.as_str()),
                None if entry.alias == APPLICATION_RESOURCES => {
                    match entry.resource.name.split_once('.') {
                        Some((app, name)) if !app.is_empty() && !name.is_empty() => (app, name),
                        _ => continue,
                    }
                }
                None => continue,
            };
            models.insert(format!("{app}.{name}"), entry);
            targets.push((entry, app, name));
        }
        for (entry, app, name) in targets {
            let mut resource = entry.resource.clone();
            // A prototype's defaults fill what the configuration leaves out.
            for template in self.entries.iter().filter(|t| {
                t.alias == entry.alias
                    && is_template(t)
                    && matches_template(&entry.resource.path, &t.resource.path)
            }) {
                for (kind, class) in &template.resource.classes {
                    if resource.class(kind).is_none() {
                        resource.set_class(kind, class.clone());
                    }
                }
            }
            let is_application = entry.alias == APPLICATION_RESOURCES;
            if is_application {
                // ResourceBundle's own configuration gives every
                // application resource these.
                for (kind, class) in [
                    ("controller", DEFAULT_CONTROLLER),
                    ("factory", DEFAULT_FACTORY),
                ] {
                    if resource.class(kind).is_none() {
                        resource.set_class(kind, class.to_string());
                    }
                }
            }
            let driver = resource
                .driver
                .as_deref()
                .or_else(|| self.drivers.get(&entry.alias).map(String::as_str))
                .or(is_application.then_some(DRIVER_DOCTRINE_ORM));
            let orm = driver == Some(DRIVER_DOCTRINE_ORM);
            let model = resource
                .class("model")
                .and_then(|model| resource_class(model, &models));
            let mut emit = |kind: StringKeyKind, key: String, value: ContainerValue| {
                out(entry.source, &resource, kind, key, value);
            };
            let typed = |class: &str| match &model {
                Some(model) => ContainerValue::Specialised(PhpType::generic(
                    class,
                    vec![PhpType::named(atom(model))],
                )),
                None => ContainerValue::Class(atom(class)),
            };
            for kind in ["model", "controller", "factory", "repository", "form"] {
                if let Some(class) = resource
                    .class(kind)
                    .and_then(|class| resource_class(class, &models))
                {
                    emit(
                        StringKeyKind::ContainerParameter,
                        format!("{app}.{kind}.{name}.class"),
                        ContainerValue::Class(atom(&class)),
                    );
                }
            }
            let repository = match resource.class("repository") {
                Some(class) => resource_class(class, &models),
                None => orm.then(|| DEFAULT_REPOSITORY.to_string()),
            };
            if let Some(repository) = repository {
                emit(
                    StringKeyKind::ServiceId,
                    format!("{app}.repository.{name}"),
                    typed(&repository),
                );
            }
            if let Some(factory) = resource
                .class("factory")
                .and_then(|class| resource_class(class, &models))
            {
                emit(
                    StringKeyKind::ServiceId,
                    format!("{app}.factory.{name}"),
                    typed(&factory),
                );
            }
            if orm {
                emit(
                    StringKeyKind::ServiceId,
                    format!("{app}.manager.{name}"),
                    ContainerValue::Class(atom(ORM_MANAGER)),
                );
            }
            if let Some(controller) = resource
                .class("controller")
                .and_then(|class| resource_class(class, &models))
            {
                emit(
                    StringKeyKind::ServiceId,
                    format!("{app}.controller.{name}"),
                    ContainerValue::Class(atom(&controller)),
                );
            }
        }
    }
}

/// Whether a resource's path is one a prototype's defaults apply to: as
/// long, with the same key wherever the prototype's is not `*`.
fn matches_template(path: &[String], template: &[String]) -> bool {
    path.len() == template.len()
        && template
            .iter()
            .zip(path)
            .all(|(key, at)| key == "*" || key == at)
}

/// A configured class: a class name, or the model parameter ResourceBundle
/// sets for a resource (`%sylius.model.order.class%`) followed to that
/// resource's model; `None` for any other parameter.
fn resource_class(value: &str, models: &HashMap<String, &Entry>) -> Option<String> {
    let mut value = value;
    // A model parameter can name another resource's, but not forever.
    for _ in 0..8 {
        let Some(parameter) = value.strip_prefix('%') else {
            return super::container::is_class_name(value).then(|| value.to_string());
        };
        let (app, rest) = parameter.strip_suffix('%')?.split_once(".model.")?;
        let name = rest.strip_suffix(".class")?;
        value = models
            .get(&format!("{app}.{name}"))?
            .resource
            .class("model")?;
    }
    None
}

/// The services and parameters ResourceBundle registers for what `sources`
/// configure, each a file's URI and what it says, in the order they apply.
fn resource_declarations(sources: &[(&str, &ResourceSource)]) -> ResourceDeclarations {
    let mut envs: Vec<&str> = Vec::new();
    for (_, source) in sources {
        if let ResourceSource::Config(configs) = source {
            for env in configs.iter().filter_map(|config| config.env.as_deref()) {
                if !envs.contains(&env) {
                    envs.push(env);
                }
            }
        }
    }
    let mut by_key: HashMap<(StringKeyKind, String), (usize, Generated)> = HashMap::new();
    let mut order: Vec<(StringKeyKind, String)> = Vec::new();
    for env in std::iter::once(None).chain(envs.into_iter().map(Some)) {
        let mut set = ResourceSet::default();
        for (at, (_, source)) in sources.iter().enumerate() {
            set.apply(at, source, env);
        }
        set.bind(|source, resource, kind, key, value| {
            let entry = by_key.entry((kind, key.clone())).or_insert_with(|| {
                order.push((kind, key.clone()));
                (
                    source,
                    Generated {
                        kind,
                        key,
                        start: resource.start,
                        end: resource.end,
                        values: Vec::new(),
                    },
                )
            });
            if !entry.1.values.contains(&value) {
                entry.1.values.push(value);
            }
        });
    }
    let mut files: Vec<(String, Vec<Generated>)> = Vec::new();
    for key in order {
        let Some((source, generated)) = by_key.remove(&key) else {
            continue;
        };
        let uri = sources[source].0;
        match files.iter_mut().find(|(known, _)| known == uri) {
            Some((_, declared)) => declared.push(generated),
            None => files.push((uri.to_string(), vec![generated])),
        }
    }
    for (_, declared) in &mut files {
        declared.sort_by_key(|generated| generated.start);
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    ResourceDeclarations {
        files,
        empty: SymbolMap::default(),
    }
}

// ─── Backend ────────────────────────────────────────────────────────────────

/// The resource configuration Sylius support keeps for the project.
#[derive(Default)]
pub(crate) struct SyliusState {
    /// What each of the application's `config/packages` YAML files
    /// configures, by URI.
    packages: parking_lot::RwLock<HashMap<String, Vec<ResourceConfig>>>,
    /// The services and parameters the resources give, once worked out.
    declarations: parking_lot::Mutex<Option<Arc<ResourceDeclarations>>>,
}

/// The environment a `config/packages/<env>/` file is for.
fn package_env(config: &str) -> Option<&str> {
    let (_, rest) = config.rsplit_once("/config/packages/")?;
    let (env, file) = rest.split_once('/')?;
    (!file.contains('/')).then_some(env)
}

impl Backend {
    /// What the application's configuration file `uri` configures for
    /// resources, when it is one of its `config/packages` YAML files.
    pub(crate) fn scan_sylius_package_config(
        &self,
        uri: &str,
        content: &str,
    ) -> Option<Vec<ResourceConfig>> {
        if !self.is_symfony_project() {
            return None;
        }
        let config = self.symfony_config_uri(uri);
        if !super::config_tree::is_bundle_config_uri(&config) || !may_configure_resources(content) {
            return None;
        }
        let configs = parse_resource_yaml(content, package_env(&config));
        (!configs.is_empty()).then_some(configs)
    }

    /// Keep what the application's `config/packages` file `uri` configures
    /// for resources, `None` when it configures none or no longer exists.
    pub(crate) fn record_sylius_package_config(
        &self,
        uri: &str,
        configs: Option<Vec<ResourceConfig>>,
    ) {
        let state = &self.symfony.sylius;
        let changed = match configs {
            Some(configs) => {
                let mut packages = state.packages.write();
                if packages.get(uri) == Some(&configs) {
                    false
                } else {
                    packages.insert(uri.to_string(), configs);
                    true
                }
            }
            // Most files configure none, and should not wait on the lock.
            None => {
                state.packages.read().contains_key(uri)
                    && state.packages.write().remove(uri).is_some()
            }
        };
        if changed {
            self.forget_sylius_resource_declarations();
        }
    }

    /// Forget the services the resources give, once what configures them
    /// changed.
    pub(crate) fn forget_sylius_resource_declarations(&self) {
        *self.symfony.sylius.declarations.lock() = None;
        self.invalidate_container_index(false);
    }

    /// The services and parameters ResourceBundle registers for the
    /// project's resources.
    fn sylius_resource_declarations(&self) -> Arc<ResourceDeclarations> {
        // Held while they are worked out, so a change to what configures
        // them waits and is not overwritten by what was read before it.
        let mut known = self.symfony.sylius.declarations.lock();
        if let Some(known) = known.as_ref() {
            return Arc::clone(known);
        }
        let bundles = self.symfony_bundle_declarations();
        let found = if bundles
            .resources
            .iter()
            .any(|(_, source)| matches!(source, ResourceSource::Bundle(_)))
        {
            let packages = self.symfony.sylius.packages.read();
            let mut uris: Vec<&String> = packages.keys().collect();
            // A file under an environment's folder is loaded after the
            // ones beside it.
            uris.sort_by_key(|uri| (package_env(uri).is_some(), uri.as_str()));
            let packages: Vec<(String, ResourceSource)> = uris
                .into_iter()
                .map(|uri| (uri.clone(), ResourceSource::Config(packages[uri].clone())))
                .collect();
            let sources: Vec<(&str, &ResourceSource)> = bundles
                .resources
                .iter()
                .filter(|(_, source)| matches!(source, ResourceSource::Bundle(_)))
                .chain(
                    bundles
                        .resources
                        .iter()
                        .filter(|(_, source)| matches!(source, ResourceSource::Config(_))),
                )
                .chain(&packages)
                .map(|(uri, source)| (uri.as_str(), source))
                .collect();
            resource_declarations(&sources)
        } else {
            ResourceDeclarations::default()
        };
        let found = Arc::new(found);
        *known = Some(Arc::clone(&found));
        found
    }

    /// Visit every service ID or container parameter of `kind` that
    /// ResourceBundle registers for a resource, at the resource's key in
    /// the file that configures it last.
    pub(crate) fn visit_sylius_resource_declarations(
        &self,
        kind: StringKeyKind,
        mut visit: impl FnMut(&str, &SymbolMap, u32, u32, &str),
    ) {
        if !matches!(
            kind,
            StringKeyKind::ServiceId | StringKeyKind::ContainerParameter
        ) || !self.is_symfony_project()
        {
            return;
        }
        let declarations = self.sylius_resource_declarations();
        for (uri, generated) in &declarations.files {
            for generated in generated.iter().filter(|generated| generated.kind == kind) {
                visit(
                    uri,
                    &declarations.empty,
                    generated.start,
                    generated.end,
                    &generated.key,
                );
            }
        }
    }

    /// Visit what ResourceBundle registers each service ID or parameter of
    /// `kind` as.
    pub(super) fn visit_sylius_resource_values(
        &self,
        kind: StringKeyKind,
        mut visit: impl FnMut(&str, &[ContainerValue]),
    ) {
        let declarations = self.sylius_resource_declarations();
        for generated in declarations
            .files
            .iter()
            .flat_map(|(_, generated)| generated)
        {
            if generated.kind == kind {
                visit(&generated.key, &generated.values);
            }
        }
    }
}

#[cfg(test)]
#[path = "sylius_tests.rs"]
mod tests;
