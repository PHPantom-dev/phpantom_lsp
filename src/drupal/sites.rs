//! What a file's symbol map records for Drupal: the hooks, entity types,
//! fields, plugins, routes, and callbacks its code declares and names.

use crate::atom::Atom;

/// What a Drupal hook span is, keyed back to its [`SymbolKind::StringKey`]
/// span by `start`.  A hook span with no site is the documentation.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct HookSite {
    pub start: u32,
    pub role: HookRole,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum HookRole {
    /// An implementation, for `extension`.  Whether that extension is a
    /// theme is known for a procedural function, whose file says, and
    /// looked up by name for a hook class.  An implementation Drupal does
    /// not collect (an install-time hook, an update function) only links
    /// to its documentation.
    Implementation {
        extension: Atom,
        is_theme: Option<bool>,
        collected: bool,
    },
    /// An invocation, limited to `extension` when it names one.
    Invocation { extension: Option<Atom> },
    /// The hook whose implementation, another class's, a `#[ReorderHook]`
    /// moves or a `#[RemoveHook]` removes.
    Target,
}

/// An invoking call inside one of the core methods that fire hooks under
/// computed names (see `drupal::computed_hooks`), with the shape of the
/// name it builds: `*` for each part not written out, and `_alter` after
/// an alter type.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ComputedHookSite {
    /// The method the call is in.
    pub method: Atom,
    /// The byte range of the call's hook argument.
    pub start: u32,
    pub end: u32,
    pub shape: String,
    /// The call is an alter call.
    pub alter: bool,
    /// The call reaches themes (a theme manager's) or modules (a module
    /// handler's), when its receiver says which.
    pub themes: Option<bool>,
}

/// What a Drupal entity type declaration gives its ID: the entity class,
/// and the storage handler that loads it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct EntityTypeSite {
    /// Byte offset of the ID's first character, matching the declaration's
    /// [`SymbolKind::StringKey`] span.
    pub start: u32,
    /// The class the attribute or annotation is written on.
    pub class: crate::atom::Atom,
    /// The `storage` handler the declaration names, or the default storage
    /// of its kind of entity type; `None` when it names none and has no
    /// default.
    pub storage: Option<crate::atom::Atom>,
    /// The `entity_keys` the declaration writes, as written: an empty field
    /// name is a key the entity type does not have.
    pub keys: Vec<(String, String)>,
    /// The `revision_metadata_keys` the declaration writes, as written.
    pub revision_metadata_keys: Vec<(String, String)>,
    /// The declaration's `translatable` is true.
    pub translatable: bool,
    /// The declaration is a content entity type's.
    pub content: bool,
    /// The entity type its `bundle_entity_type` names, whose entities are
    /// its bundles.
    pub bundle_entity_type: Option<String>,
}

/// A method that declares the base fields of Drupal content entities: an
/// entity class's `baseFieldDefinitions()`, or a helper such as a trait's
/// `ownerBaseFieldDefinitions()`, whose result joins them.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BaseFieldMethodSite {
    /// The class or trait that declares the method.
    pub owner: crate::atom::Atom,
    /// The method's name, as declared.
    pub method: crate::atom::Atom,
    /// Each `$fields[NAME] = BaseFieldDefinition::create('type')` and each
    /// `NAME => BaseFieldDefinition::create('type')` array entry, in source
    /// order.
    pub fields: Vec<BaseFieldSite>,
    /// The other base field methods it calls on `parent::`, `static::`, or
    /// `self::`, in source order.
    pub includes: Vec<BaseFieldInclude>,
    /// The fields it unsets from what it takes from those.
    pub removed: Vec<BaseFieldName>,
}

impl BaseFieldMethodSite {
    /// Whether the two declare the same fields, wherever they are written.
    pub(crate) fn declares_as(&self, other: &Self) -> bool {
        self.owner == other.owner
            && self.method == other.method
            && self.includes == other.includes
            && self.removed == other.removed
            && self.fields.len() == other.fields.len()
            && self.fields.iter().zip(&other.fields).all(|(a, b)| {
                a.name == b.name
                    && a.field_type == b.field_type
                    && a.target == b.target
                    && a.bundle_condition == b.bundle_condition
            })
    }
}

/// A base field a [`BaseFieldMethodSite`] creates.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BaseFieldSite {
    pub name: BaseFieldName,
    /// The field type `create()` names.
    pub field_type: String,
    /// The entity type a `setSetting('target_type', …)` on it names.
    pub target: Option<FieldTarget>,
    /// Whether it is created only when the entity type has a bundle entity
    /// type (`true`) or only when it has none (`false`), as the branches
    /// of an `if ($entity_type->getBundleEntityType())` decide.
    pub bundle_condition: Option<bool>,
    /// Byte range of the name: a string's contents, or the key lookup.
    pub start: u32,
    pub end: u32,
}

/// The entity type a base field points to.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum FieldTarget {
    EntityType(String),
    /// `$entity_type->getBundleEntityType()`: the entity type's own
    /// `bundle_entity_type`.
    BundleEntityType,
}

/// What a Drupal field storage file, `field.storage.<entity type>.<field>.yml`,
/// declares: a configurable field of an entity type.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FieldStorageSite {
    pub entity_type: String,
    pub field_name: String,
    /// The field type, its `type`.
    pub field_type: String,
    /// The entity type its `settings.target_type` names.
    pub target_type: Option<String>,
    /// Byte range of the `field_name` value.
    pub start: u32,
    pub end: u32,
}

impl FieldStorageSite {
    /// Whether the two declare the same field, wherever it is written.
    pub(crate) fn declares_as(&self, other: &Self) -> bool {
        self.entity_type == other.entity_type
            && self.field_name == other.field_name
            && self.field_type == other.field_type
            && self.target_type == other.target_type
    }
}

/// The name of a base field, as written.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum BaseFieldName {
    Literal(String),
    /// `$entity_type->getKey('key')`: the field the entity type names for
    /// the entity key.
    Key(String),
    /// `$entity_type->getRevisionMetadataKey('key')`.
    RevisionMetadataKey(String),
}

/// A base field method another one calls, whose fields join its own.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BaseFieldInclude {
    pub scope: MethodScope,
    pub method: crate::atom::Atom,
}

/// The class a `parent::`, `static::`, or `self::` call is made on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MethodScope {
    Parent,
    Static,
    Self_,
}

/// What a Drupal field item class declares about its field type's items
/// in `propertyDefinitions()` and `defaultStorageSettings()`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FieldItemSite {
    /// The class that declares the methods.
    pub owner: crate::atom::Atom,
    /// What its `propertyDefinitions()` declares, when it declares one.
    pub property_definitions: Option<PropertyDefinitionsSite>,
    /// What its `defaultStorageSettings()` says the `target_type` setting
    /// is, when it declares one that says.
    pub default_target: Option<DefaultTarget>,
}

/// The properties a field item class's `propertyDefinitions()` declares.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PropertyDefinitionsSite {
    /// Each `$properties['name'] = …`, in source order.
    pub properties: Vec<ItemPropertySite>,
    /// Each `unset($properties['name'])`.
    pub removed: Vec<String>,
    /// Whether it takes the properties `parent::propertyDefinitions()`
    /// gives.
    pub takes_parent: bool,
}

/// What a field item class's `defaultStorageSettings()` says the
/// `target_type` setting is: the entity type a reference field of its
/// field type points to when the field sets none.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum DefaultTarget {
    /// The setting it writes: the entity type, or `None` for a value that
    /// is not a string literal.
    Declared(Option<String>),
    /// It adds `parent::defaultStorageSettings()` before it writes any, so
    /// the parent's setting wins, as `+` keeps its left operand's keys:
    /// `otherwise` is the one it writes after, if it writes one.
    FromParent { otherwise: Option<Option<String>> },
}

/// A property a [`PropertyDefinitionsSite`] declares.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ItemPropertySite {
    pub name: String,
    /// The data type the definition's `create('type')` names, such as
    /// `entity` for an entity reference.
    pub data_type: Option<String>,
}

/// The class a Drupal plugin declaration is written on, such as a render
/// element's.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PluginClassSite {
    /// Byte offset of the plugin ID's first character, matching the
    /// declaration's [`SymbolKind::StringKey`] span.
    pub start: u32,
    /// The class the attribute or annotation is written on.
    pub class: crate::atom::Atom,
}

/// What a class's constructor passes to `DefaultPluginManager`'s, which is
/// what makes the class a plugin manager with a type of its own (see
/// `drupal::plugins`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PluginManagerSite {
    /// The class whose constructor it is.
    pub class: crate::atom::Atom,
    /// The plugin subdirectory, `Plugin/Block`, as written.
    pub subdir: String,
    /// The class named fifth: the attribute plugins declare themselves
    /// with, or, in older managers, the annotation.
    pub fifth: Option<crate::atom::Atom>,
    /// The class named sixth: the annotation, beside an attribute.
    pub sixth: Option<crate::atom::Atom>,
    /// Whether the class sets its discovery itself, and so may find
    /// plugins no attribute, annotation, or `setDefinition()` call declares.
    pub sets_discovery: bool,
    /// Whether the class declares a `getDiscovery()` that only decorates
    /// its parent's, adding derivatives and [`Self::static_plugins`].
    pub decorates_discovery: bool,
    /// The plugins the class declares itself by `setDefinition()`.
    pub static_plugins: Vec<StaticPluginSite>,
}

/// A callback a Drupal form or render array names under one of its callback
/// keys, keyed back by `start` to the span of the method it names.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DrupalCallbackSite {
    pub start: u32,
    pub key: CallbackKey,
    pub shape: CallbackShape,
}

/// How Drupal calls the callbacks under a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CallbackKey {
    /// A form callback, which Drupal rewrites `'::method'` in for the form
    /// before it calls it.
    Form,
    /// A render callback (`#pre_render`, `#lazy_builder`, …), which Drupal
    /// calls without that rewrite.
    Render,
    /// `#value_callback`, which Drupal calls only when it is a native
    /// callable and ignores otherwise.
    Value,
}

/// How a callback names its method.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CallbackShape {
    /// `'::method'`.
    FormMethod,
    /// `'service:method'`.
    ServiceMethod,
    /// `'Class::method'`, with where the class name runs in the string when
    /// the source spells it as it reads.
    ClassMethod { class: Option<(u32, u32)> },
    /// A class name joined to `'::method'`.
    JoinedMethod,
    /// An array callable.
    ArrayCallable,
}

/// A byte range a Drupal file runs only when the module `module` is
/// installed: the branch of an `if (…moduleExists('m'))`, or the rest of a
/// block after `if (!…moduleExists('m')) { return; }`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ModuleGuard {
    pub start: u32,
    pub end: u32,
    pub module: String,
}

/// A plugin a manager declares by `setDefinition('id', ['class' => …])`
/// on its discovery.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct StaticPluginSite {
    pub id: String,
    /// The definition's `class`.
    pub class: crate::atom::Atom,
}

/// An attribute or annotation on a class in a `Drupal\` namespace that
/// gives it an ID, which makes the class a plugin when the marker is a
/// plugin type's (see `drupal::plugins`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PluginDeclarationSite {
    /// Byte range of the ID's contents.
    pub start: u32,
    pub end: u32,
    /// Empty when the ID is not a string literal, such as a class constant,
    /// and the range is then the argument's.
    pub id: String,
    /// The class the marker is written on.
    pub class: crate::atom::Atom,
    /// An attribute's resolved class, or an annotation's name as written.
    pub marker: crate::atom::Atom,
    pub is_annotation: bool,
    /// Byte range of the docblock an annotation is written in, which the
    /// annotations nested in its arguments share; the ID's for an
    /// attribute.
    pub doc_start: u32,
    pub doc_end: u32,
    /// The `list_class` the marker names, a field type's item list class.
    pub list_class: Option<crate::atom::Atom>,
}

/// A route a Drupal routing file or `#[Route]` declares, with what Drupal
/// reads from it besides its name to upcast its parameters (see
/// `drupal::upcasting`): the path, the controller and title callback, the
/// parameters its `options` declare, the values its `defaults` give, and
/// the entity type an `_entity_view` or `_entity_form` default names.
///
/// Kept beside the spans, which hold the name and the path's parameters,
/// since only the type engine and hover read the rest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DrupalRouteSite {
    pub name: String,
    pub path: String,
    /// The method the route dispatches to, as `Class::method` without the
    /// leading `\`: its `_form`'s `buildForm()`, else its `_controller`
    /// (a class alone is its `__invoke()`).  `None` for a controller
    /// written as `service:method`, whose class only the container knows.
    pub controller: Option<String>,
    /// The `_title_callback`, spelled like [`Self::controller`].
    pub title_callback: Option<String>,
    /// Each parameter `options.parameters` declares, with or without a
    /// `type`.
    pub parameters: Vec<DeclaredParameter>,
    /// Each `defaults` key that is not one of Drupal's own (`_controller`,
    /// `_title`, …), with whether its value is `NULL`.  Drupal converts a
    /// parameter only when the path or a default gives it a value.
    pub defaults: Vec<(String, bool)>,
    /// The entity type the `_entity_view` default names, else the
    /// `_entity_form` one.
    pub entity_type: Option<String>,
}

/// A parameter a route's `options.parameters` declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DeclaredParameter {
    pub name: String,
    /// The `type` it declares, as written (`entity:node`).
    pub ty: Option<String>,
    /// Whether it names a `converter` or a `tempstore`, which convert it
    /// some other way than Drupal's entity converter.
    pub converted_otherwise: bool,
}

impl DrupalRouteSite {
    /// What `options.parameters` declares for the parameter `name`.
    pub(crate) fn declared(&self, name: &str) -> Option<&DeclaredParameter> {
        self.parameters
            .iter()
            .find(|parameter| parameter.name == name)
    }

    /// Whether Drupal gives the parameter `name` a value to convert: the
    /// path declares it, or a default gives it one.
    pub(crate) fn passes(&self, name: &str) -> bool {
        crate::drupal::routing::path_parameter_names(&self.path)
            .any(|placeholder| placeholder == name)
            || self.defaults.iter().any(|(default, _)| default == name)
    }

    /// Whether a default gives the parameter `name` the value `NULL`, which
    /// Drupal leaves as it is.
    pub(crate) fn defaults_to_null(&self, name: &str) -> bool {
        self.defaults
            .iter()
            .any(|(default, is_null)| *is_null && default == name)
    }
}

/// What a file declares about Drupal entity fields (see
/// [`crate::drupal::base_fields`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct DrupalFieldSites {
    /// The methods of the file's classes and traits that declare base
    /// fields.
    pub base_field_methods: Vec<BaseFieldMethodSite>,
    /// What the file's field item classes declare about their items.
    pub field_items: Vec<FieldItemSite>,
    /// The configurable field the file declares, when it is a field storage
    /// file.
    pub storage: Option<FieldStorageSite>,
}

impl DrupalFieldSites {
    /// The sites, unless there are none.
    pub(crate) fn boxed(self) -> Option<Box<Self>> {
        (!self.base_field_methods.is_empty()
            || !self.field_items.is_empty()
            || self.storage.is_some())
        .then(|| Box::new(self))
    }
}

/// What a file's symbol map records for Drupal.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct FileFacts {
    /// The entity types the file's entity classes declare, sorted by
    /// `start`.  Empty for every file that declares none.
    pub(crate) entity_types: Vec<EntityTypeSite>,
    /// What the file declares about Drupal entity fields.  Boxed, since
    /// nearly every file declares nothing.
    pub(crate) fields: Option<Box<DrupalFieldSites>>,
    /// The classes the file's Drupal plugin declarations are written on,
    /// sorted by `start`.  Empty for every file that declares none.
    pub(crate) plugin_classes: Vec<PluginClassSite>,
    /// The plugin types the file's plugin managers declare.  Empty for
    /// every file that declares none.
    pub(crate) plugin_managers: Vec<PluginManagerSite>,
    /// The IDs the attributes and annotations of the file's classes in a
    /// `Drupal\` namespace give them, sorted by `start`: the plugins among
    /// them are told apart by the plugin types (see `drupal::plugins`).
    pub(crate) plugins: Vec<PluginDeclarationSite>,
    /// The code the file runs only when a module is installed, by a
    /// `moduleExists('m')` check (see [`ModuleGuard`]).  Empty for every
    /// file that checks none.
    pub(crate) module_guards: Vec<ModuleGuard>,
    /// The shapes of the Drupal route names the file's route builders give
    /// routes they build from parts, `*` for each part that is not
    /// written out (`search.view_*`).  Empty for every file that builds
    /// none.
    pub(crate) route_patterns: Vec<String>,
    /// The `Class::method` and `Class` names Drupal's attribute route
    /// discovery gives the file's controller routes besides their own,
    /// which no text of the file spells out.  Empty for every file that
    /// declares none.
    pub(crate) route_aliases: Vec<String>,
    /// The Drupal routes the file declares, in source order.  Empty for
    /// every file that declares none.
    pub(crate) routes: Vec<DrupalRouteSite>,
    /// What each Drupal hook implementation and invocation of the file is,
    /// sorted by `start`.  Empty for every file that has none.
    pub(crate) hooks: Vec<HookSite>,
    /// The invoking calls of the core methods that fire hooks under
    /// computed names.  Empty for every other file.
    pub(crate) computed_hooks: Vec<ComputedHookSite>,
    /// The callbacks the file's form and render arrays name under their
    /// callback keys, sorted by `start`.  Empty for every file that names
    /// none.
    pub(crate) callbacks: Vec<DrupalCallbackSite>,
}

impl FileFacts {
    /// What the facts hold on the heap.
    #[cfg(feature = "mem-audit")]
    pub(crate) fn heap_bytes(&self) -> usize {
        use std::mem::size_of;
        let mut total = 0;
        total += self.entity_types.capacity() * size_of::<EntityTypeSite>()
            + self
                .entity_types
                .iter()
                .flat_map(|site| site.keys.iter().chain(&site.revision_metadata_keys))
                .map(|(key, value)| {
                    size_of::<(String, String)>() + key.capacity() + value.capacity()
                })
                .sum::<usize>()
            + self
                .entity_types
                .iter()
                .filter_map(|site| site.bundle_entity_type.as_ref())
                .map(String::capacity)
                .sum::<usize>();
        if let Some(fields) = &self.fields {
            total += size_of::<DrupalFieldSites>();
            total += fields.base_field_methods.capacity() * size_of::<BaseFieldMethodSite>();
            for site in &fields.base_field_methods {
                total += site.fields.capacity() * size_of::<BaseFieldSite>()
                    + site.includes.capacity() * size_of::<BaseFieldInclude>()
                    + site.removed.capacity() * size_of::<BaseFieldName>()
                    + site
                        .removed
                        .iter()
                        .map(|name| match name {
                            BaseFieldName::Literal(name)
                            | BaseFieldName::Key(name)
                            | BaseFieldName::RevisionMetadataKey(name) => name.capacity(),
                        })
                        .sum::<usize>();
                for field in &site.fields {
                    total += field.field_type.capacity()
                        + match &field.target {
                            Some(FieldTarget::EntityType(target)) => target.capacity(),
                            _ => 0,
                        };
                }
            }
            total += fields.field_items.capacity() * size_of::<FieldItemSite>();
            for site in &fields.field_items {
                if let Some(definitions) = &site.property_definitions {
                    total += definitions.properties.capacity() * size_of::<ItemPropertySite>()
                        + definitions.removed.capacity() * size_of::<String>()
                        + definitions
                            .removed
                            .iter()
                            .map(String::capacity)
                            .sum::<usize>();
                    for property in &definitions.properties {
                        total += property.name.capacity()
                            + property.data_type.as_ref().map_or(0, String::capacity);
                    }
                }
                if let Some(
                    DefaultTarget::Declared(Some(target))
                    | DefaultTarget::FromParent {
                        otherwise: Some(Some(target)),
                    },
                ) = &site.default_target
                {
                    total += target.capacity();
                }
            }
            if let Some(storage) = &fields.storage {
                total += storage.entity_type.capacity()
                    + storage.field_name.capacity()
                    + storage.field_type.capacity()
                    + storage.target_type.as_ref().map_or(0, String::capacity);
            }
        }
        total += self.plugin_classes.capacity() * size_of::<PluginClassSite>();
        total += self.plugin_managers.capacity() * size_of::<PluginManagerSite>();
        total += self.plugins.capacity() * size_of::<PluginDeclarationSite>();
        total += self.route_patterns.capacity() * size_of::<String>();
        total += self.route_aliases.capacity() * size_of::<String>();
        total += self.hooks.capacity() * size_of::<HookSite>();
        total += self.computed_hooks.capacity() * size_of::<ComputedHookSite>();
        for site in &self.computed_hooks {
            total += site.shape.capacity();
        }
        total += self.callbacks.capacity() * size_of::<DrupalCallbackSite>();
        for name in self.route_patterns.iter().chain(&self.route_aliases) {
            total += name.capacity();
        }
        total += self.routes.capacity() * size_of::<DrupalRouteSite>();
        for route in &self.routes {
            total += route.name.capacity() + route.path.capacity();
            total += route.controller.as_ref().map_or(0, String::capacity);
            total += route.title_callback.as_ref().map_or(0, String::capacity);
            total += route.entity_type.as_ref().map_or(0, String::capacity);
            total += route.parameters.capacity() * size_of::<DeclaredParameter>();
            for parameter in &route.parameters {
                total += parameter.name.capacity();
                total += parameter.ty.as_ref().map_or(0, String::capacity);
            }
            total += route.defaults.capacity() * size_of::<(String, bool)>();
            for (name, _) in &route.defaults {
                total += name.capacity();
            }
        }
        total
    }

    /// Whether the file builds Drupal routes whose names no text of it
    /// spells out.
    pub(crate) fn builds_route_names(&self) -> bool {
        !self.route_patterns.is_empty() || !self.route_aliases.is_empty()
    }

    /// Whether the callback the file's form or render array names at
    /// `start` is looked up as a method, when one is named there.
    pub(crate) fn callback_looks_up_method(&self, start: u32) -> Option<bool> {
        super::forms::callback_at(&self.callbacks, start).map(super::forms::looks_up_method)
    }

    /// The code the file runs only when a module is installed: the module,
    /// and where the code starts and ends.
    pub(crate) fn module_guarded_code(&self) -> impl Iterator<Item = (&str, u32, u32)> {
        self.module_guards
            .iter()
            .map(|guard| (guard.module.as_str(), guard.start, guard.end))
    }
}
