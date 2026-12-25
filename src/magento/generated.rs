//! The classes Magento generates.
//!
//! Magento writes factories, proxies, interceptors, search results,
//! extension attribute classes, and deferred proxies into `generated/code` when it compiles
//! dependency injection, or on first use in developer mode.  Code names them
//! long before they exist, and `generated/` is git-ignored, so each one is
//! built here from the class it is generated for when a lookup misses, with
//! the declaration Magento's own generator gives it.  A class the project
//! declares under the same name always wins, since the loader only asks
//! once every ordinary lookup has missed.
//!
//! A generated class depends on nothing of its source class but the name
//! and kind: everything else it has, it inherits or names.  Each lookup
//! loads the source again and rebuilds the class when either changed.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::Arc;

use super::extension_attributes::ExtensionAttribute;
use crate::Backend;
use crate::php_type::PhpType;
use crate::resolution::ClassLoadHooks;
use crate::types::{ClassInfo, ClassLikeKind};

/// Magento's part in class loading: the generated classes, built when every
/// ordinary lookup missed.
pub(crate) const CLASS_LOAD_HOOKS: ClassLoadHooks = ClassLoadHooks {
    claim_name: |_, _| None,
    fallback: Backend::magento_generated_class,
    aliases_of: |_, _| Vec::new(),
    refine: |_, class| class,
    refine_generation: |_| 0,
};

const OBJECT_MANAGER: &str = "Magento\\Framework\\ObjectManagerInterface";
const NONINTERCEPTABLE: &str = "Magento\\Framework\\ObjectManager\\NoninterceptableInterface";
const INTERCEPTOR_INTERFACE: &str = "Magento\\Framework\\Interception\\InterceptorInterface";
const INTERCEPTOR_TRAIT: &str = "Magento\\Framework\\Interception\\Interceptor";
const SEARCH_RESULTS: &str = "Magento\\Framework\\Api\\SearchResults";
const EXTENSION_ATTRIBUTES: &str = "Magento\\Framework\\Api\\ExtensionAttributesInterface";
const ABSTRACT_SIMPLE_OBJECT: &str = "Magento\\Framework\\Api\\AbstractSimpleObject";
const DEFERRED: &str = "Magento\\Framework\\Async\\DeferredInterface";

/// The kinds of class Magento generates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Generated {
    /// `FooFactory`, whose `create()` makes a `Foo`.
    Factory,
    /// `Foo\Proxy`, which stands in for a `Foo` until it is used.
    Proxy,
    /// `Foo\Interceptor`, a `Foo` that runs the plugins registered on it.
    Interceptor,
    /// `FooSearchResults`, a list of `Foo`.
    SearchResults,
    /// `FooExtensionInterface`, the extension attributes of `FooInterface`.
    ExtensionInterface,
    /// `FooExtension`, the class implementing `FooExtensionInterface`.
    Extension,
    /// `Foo\ProxyDeferred`, which stands in for a `Foo` an asynchronous
    /// operation is still making.
    ProxyDeferred,
}

/// The suffixes Magento's code generator recognises, in the order it tries
/// them (`app/etc/di.xml`'s `generatedEntities`): the first that ends a
/// name decides what the name is, so `FooSearchResultsFactory` is a factory
/// of the generated `FooSearchResults`.  Magento's own list also has an
/// `ExtensionInterfaceFactory` entry first, which makes the same factory the
/// `Factory` entry does, and entries for mappers, persistors, repositories,
/// converters, loggers, and remote services, which nothing names in
/// practice and which ordinary classes are often called.  No name can end
/// with one of those and one of these both, so leaving them out changes
/// nothing for the names these take.
const SUFFIXES: [(&str, Generated); 7] = [
    ("Factory", Generated::Factory),
    ("\\Proxy", Generated::Proxy),
    ("\\Interceptor", Generated::Interceptor),
    ("SearchResults", Generated::SearchResults),
    ("ExtensionInterface", Generated::ExtensionInterface),
    ("Extension", Generated::Extension),
    ("\\ProxyDeferred", Generated::ProxyDeferred),
];

/// What Magento would generate under `fqn`, and the name of the class it
/// would generate it from.  `None` for a name no generator takes, and for
/// one whose generator would reject it (`FooProxy`, where a proxy is
/// `Foo\Proxy`).
pub(crate) fn generated_kind(fqn: &str) -> Option<(Generated, String)> {
    let fqn = fqn.strip_prefix('\\').unwrap_or(fqn);
    let (kind, stem) = SUFFIXES
        .iter()
        .find_map(|(suffix, kind)| Some((*kind, fqn.strip_suffix(suffix)?)))?;
    // The generator takes the class the name is built from as what is left,
    // which must name a class of its own.
    if stem.is_empty() || stem.ends_with('\\') {
        return None;
    }
    let source = match kind {
        Generated::ExtensionInterface | Generated::Extension => format!("{stem}Interface"),
        _ => stem.to_string(),
    };
    Some((kind, source))
}

/// Whether Magento generates a `kind` from a class of kind `source`.
fn takes_source(kind: Generated, source: ClassLikeKind) -> bool {
    match kind {
        Generated::Interceptor => source == ClassLikeKind::Class,
        _ => matches!(source, ClassLikeKind::Class | ClassLikeKind::Interface),
    }
}

/// The source of the class Magento generates as `kind` under `fqn` from
/// `source`, a class of kind `source_kind`: what its generator writes,
/// apart from the method bodies, and the members a proxy or interceptor
/// repeats from the class it extends, which it inherits here instead.
/// `attributes` are the extension attributes of `source`, which an
/// extension interface and class have the accessors of.
fn generated_source(
    fqn: &str,
    kind: Generated,
    source: &str,
    source_kind: ClassLikeKind,
    attributes: &[ExtensionAttribute],
) -> String {
    let (namespace, short) = match fqn.rsplit_once('\\') {
        Some((namespace, short)) => (Some(namespace), short),
        None => (None, fqn),
    };
    // A class named in a single-quoted PHP string, as a default value.
    let quoted = format!("'\\\\{}'", source.replace('\\', "\\\\"));
    let mut php = String::with_capacity(512);
    php.push_str("<?php\n");
    if let Some(namespace) = namespace {
        let _ = writeln!(php, "namespace {namespace};\n");
    }
    match kind {
        Generated::Factory => {
            let _ = write!(
                php,
                "/**\n * Factory class for @see \\{source}\n */\nclass {short}\n{{\n    \
                 /**\n     * Factory constructor\n     *\n     \
                 * @param \\{OBJECT_MANAGER} $objectManager\n     \
                 * @param string $instanceName\n     */\n    \
                 public function __construct(\\{OBJECT_MANAGER} $objectManager, $instanceName = {quoted}) {{}}\n\n    \
                 /**\n     * Create class instance with specified parameters\n     *\n     \
                 * @param array $data\n     * @return \\{source}\n     */\n    \
                 public function create(array $data = []) {{}}\n}}\n"
            );
        }
        Generated::Proxy | Generated::ProxyDeferred => {
            let declaration = if source_kind == ClassLikeKind::Interface {
                format!("class {short} implements \\{source}, \\{NONINTERCEPTABLE}")
            } else {
                format!("class {short} extends \\{source} implements \\{NONINTERCEPTABLE}")
            };
            let constructor = if kind == Generated::Proxy {
                format!(
                    "/**\n     * Proxy constructor\n     *\n     \
                     * @param \\{OBJECT_MANAGER} $objectManager\n     \
                     * @param string $instanceName\n     * @param bool $shared\n     */\n    \
                     public function __construct(\\{OBJECT_MANAGER} $objectManager, $instanceName = {quoted}, $shared = true) {{}}"
                )
            } else {
                format!(
                    "/**\n     * ProxyDeferred constructor\n     */\n    \
                     public function __construct(\\{DEFERRED} $deferred) {{}}"
                )
            };
            let label = if kind == Generated::Proxy {
                "Proxy"
            } else {
                "ProxyDeferred"
            };
            let _ = write!(
                php,
                "/**\n * {label} class for @see \\{source}\n */\n{declaration}\n{{\n    {constructor}\n}}\n"
            );
        }
        Generated::Interceptor => {
            let _ = write!(
                php,
                "/**\n * Interceptor class for @see \\{source}\n */\n\
                 class {short} extends \\{source} implements \\{INTERCEPTOR_INTERFACE}\n{{\n    \
                 use \\{INTERCEPTOR_TRAIT};\n}}\n"
            );
        }
        Generated::SearchResults => {
            let _ = write!(
                php,
                "/**\n * SearchResults class for @see \\{source}\n */\n\
                 class {short} extends \\{SEARCH_RESULTS}\n{{\n    \
                 /**\n     * Returns array of items\n     *\n     \
                 * @return \\{source}[]\n     */\n    \
                 public function getItems() {{}}\n}}\n"
            );
        }
        Generated::ExtensionInterface => {
            let _ = write!(
                php,
                "/**\n * ExtensionInterface class for @see \\{source}\n */\n\
                 interface {short} extends \\{EXTENSION_ATTRIBUTES}\n{{\n"
            );
            write_accessors(&mut php, attributes, false);
            php.push_str("}\n");
        }
        Generated::Extension => {
            let _ = write!(
                php,
                "/**\n * Extension class for @see \\{source}\n */\n\
                 class {short} extends \\{ABSTRACT_SIMPLE_OBJECT} implements \\{fqn}Interface\n{{\n"
            );
            write_accessors(&mut php, attributes, true);
            php.push_str("}\n");
        }
    }
    php
}

/// Write the getter and the setter of each of `attributes` as
/// `ExtensionAttributesGenerator` writes them, with bodies when they are a
/// class's: the getter returns the attribute's type or `null`, and the
/// setter returns `$this`, declaring its parameter's type when PHP can.
fn write_accessors(php: &mut String, attributes: &[ExtensionAttribute], with_bodies: bool) {
    let body = if with_bodies { " {}" } else { ";" };
    for attribute in attributes {
        // The generator adds a leading `\` to a class and keeps a scalar as
        // written.  One with no type at all becomes `mixed` here, where the
        // generator would write nothing before the `|null`.
        let ty = match attribute.ty.as_str() {
            "" => "mixed".to_string(),
            ty if ty.contains('\\') && !ty.starts_with('\\') => format!("\\{ty}"),
            ty => ty.to_string(),
        };
        let suffix = &attribute.suffix;
        let mut parameter = suffix.clone();
        if let Some(first) = parameter.get_mut(..1) {
            first.make_ascii_lowercase();
        }
        let native = if declares_parameter_type(&ty) {
            format!("{ty} ")
        } else {
            String::new()
        };
        let _ = write!(
            php,
            "    /**\n     * @return {ty}|null\n     */\n    \
             public function get{suffix}(){body}\n\n    \
             /**\n     * @param {ty} ${parameter}\n     * @return $this\n     */\n    \
             public function set{suffix}({native}${parameter}){body}\n\n"
        );
    }
}

/// Whether the generator declares an extension attribute of type `ty` as
/// the setter's parameter type: `TypeProcessor::isValidTypeDeclaration()`,
/// which leaves out the scalars, `mixed`, and lists.
fn declares_parameter_type(ty: &str) -> bool {
    const SIMPLE: [&str; 10] = [
        "string", "str", "int", "integer", "float", "double", "bool", "boolean", "mixed", "anyType",
    ];
    !SIMPLE.contains(&ty) && ty != "null" && !ty.ends_with("[]") && !ty.starts_with("ArrayOf")
}

/// A generated class, with the name and kind of the class it was built
/// from, which decide whether it is still current.
struct GeneratedClass {
    source: String,
    source_kind: ClassLikeKind,
    class: Arc<ClassInfo>,
}

/// The generated classes built so far, by lowercased name.
#[derive(Default)]
pub(crate) struct GeneratedClasses {
    classes: parking_lot::RwLock<HashMap<String, GeneratedClass>>,
}

impl GeneratedClasses {
    pub(crate) fn clear(&self) {
        self.classes.write().clear();
    }
}

impl Backend {
    /// The class Magento would generate under `name`, built from the class
    /// it is generated for; `None` outside a Magento project, for a name no
    /// generator takes, and when the class it would be built from does not
    /// exist or is of a kind its generator does not take.
    pub(crate) fn magento_generated_class(&self, name: &str) -> Option<Arc<ClassInfo>> {
        if !self.is_magento_project() {
            return None;
        }
        let fqn = base_class_name(name)?;
        let (kind, source_name) = generated_kind(&fqn)?;
        let source = self.find_or_load_class(&source_name)?;
        if !takes_source(kind, source.kind) {
            return None;
        }
        let source_fqn = source.fqn();
        let key = fqn.to_ascii_lowercase();
        let generated = &self.magento.generated.classes;
        if let Some(known) = generated.read().get(&key)
            && known.source == source_fqn.as_str()
            && known.source_kind == source.kind
        {
            return Some(Arc::clone(&known.class));
        }
        let clears = self.magento.extension_attributes.clears();
        let attributes = match kind {
            Generated::ExtensionInterface | Generated::Extension => {
                Some(self.magento_extension_attributes())
            }
            _ => None,
        };
        let php = generated_source(
            &fqn,
            kind,
            &source_fqn,
            source.kind,
            attributes
                .as_deref()
                .map_or(&[], |attributes| attributes.of(&source_fqn)),
        );
        let class = Arc::new(self.parse_php_resolved(&php).into_iter().next()?);
        let mut generated = generated.write();
        // The classes are forgotten after the attributes are, so one made
        // from attributes forgotten since is either seen here or dropped.
        if self.magento.extension_attributes.clears() == clears {
            generated.insert(
                key,
                GeneratedClass {
                    source: source_fqn.to_string(),
                    source_kind: source.kind,
                    class: Arc::clone(&class),
                },
            );
        }
        Some(class)
    }

    /// The name of the class Magento generates `fqn` from, when `fqn` is a
    /// class [`magento_generated_class`](Self::magento_generated_class)
    /// builds.  What go-to-definition on a generated class goes to.
    pub(crate) fn magento_generated_class_source(&self, fqn: &str) -> Option<String> {
        if !self.is_magento_project() {
            return None;
        }
        let (kind, source_name) = generated_kind(&base_class_name(fqn)?)?;
        let source = self.find_or_load_class(&source_name)?;
        takes_source(kind, source.kind).then(|| source.fqn().to_string())
    }
}

/// `name` without a leading `\` or `?` and without generic arguments, as
/// [`Backend::find_or_load_class`] accepts it.  `None` for a type that names
/// no single class.
fn base_class_name(name: &str) -> Option<std::borrow::Cow<'_, str>> {
    let bare = name.trim_start_matches(['?', '\\']);
    if bare
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'\\' || b >= 0x80)
    {
        return Some(std::borrow::Cow::Borrowed(bare));
    }
    let parsed = PhpType::parse(name);
    let base = parsed.base_name()?;
    Some(std::borrow::Cow::Owned(
        base.strip_prefix('\\').unwrap_or(base).to_string(),
    ))
}

#[cfg(test)]
#[path = "generated_tests.rs"]
mod tests;
