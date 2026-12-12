//! What a component tag can pass and fill, and where each is declared.
//!
//! A tag's attributes land in the constructor of a class component, the
//! `mount()` (or a public property) of a Livewire one, and the `@props` of
//! an anonymous one, or in a name the anonymous template reads without
//! declaring. Its named slots land in the variables the component's view
//! reads that nothing else supplies. Completion, hover, go-to-definition
//! and the quick fix that declares a missing prop all ask the same
//! questions, so they are answered once here.

use tower_lsp_server::gen_lsp_types::Location;

use crate::Backend;
use crate::class_lookup::Fqn;
use crate::text_position::{byte_range_to_lsp_range, position_to_byte_offset};
use crate::types::Visibility;

use super::component_names::{component_tag_names, view_names_for_component_tag};
use super::component_tags::{
    TagKind, TagSpan, component_tag_needles, enclosing_component_tags, may_contain_component_tag,
    tag_spans,
};
use super::signature::{self, mask_inert_regions};
use crate::template::attribute_names::{camel_case_attr_name, kebab_case};

/// What a component tag renders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ComponentTarget {
    /// A class-backed Blade component, and the name the Blade component
    /// index knows its tag by (`alert`, `flux::button`).
    Class { fqn: String, tag: String },
    /// A template Laravel renders through `AnonymousComponent`.
    Anonymous { view: String },
    /// A Livewire component class.
    Livewire { fqn: String },
}

/// Where a tag's attribute is received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AttributeSource {
    /// A parameter of the method the tag's attributes are handed to.
    Parameter { method: &'static str },
    /// A public property an attribute of the same name binds.
    Property,
    /// An entry of the template's `@props`.
    Prop,
    /// A name the template reads and nothing in it defines.
    ImplicitProp,
}

/// One attribute a component tag may carry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ComponentAttribute {
    /// The kebab-case name the attribute is written under.
    pub(crate) name: String,
    /// The variable, parameter or property the attribute fills.
    pub(crate) variable: String,
    /// What filling it means, shown beside the name: the declared type of
    /// the parameter or property it fills, or a prop's default value.
    pub(crate) detail: String,
    /// Whether the component has no value of its own for it, so a tag that
    /// leaves it out is short an argument.
    pub(crate) required: bool,
    pub(crate) source: AttributeSource,
}

impl Backend {
    /// What the tag written as `name` under `kind` renders.
    pub(crate) fn component_target(&self, kind: TagKind, name: &str) -> Option<ComponentTarget> {
        match kind.blade_name(name) {
            None => self
                .livewire_tag_class(name)
                .map(|fqn| ComponentTarget::Livewire { fqn }),
            Some(blade) => match self.blade_component_fqn(&blade) {
                Some(fqn) => Some(ComponentTarget::Class {
                    fqn,
                    tag: blade.into_owned(),
                }),
                None => self
                    .anonymous_component_view(&blade, &self.anonymous_component_namespaces())
                    .map(|view| ComponentTarget::Anonymous { view }),
            },
        }
    }

    /// The attributes `target` accepts.
    pub(crate) fn component_attributes(&self, target: &ComponentTarget) -> Vec<ComponentAttribute> {
        match target {
            // Livewire hands the tag's attributes to `mount()` and binds
            // whatever is left to the public properties of the same name,
            // so both are attributes a tag may carry.
            ComponentTarget::Livewire { fqn } => {
                self.class_component_attributes(fqn, "mount", true)
            }
            ComponentTarget::Class { fqn, .. } => {
                self.class_component_attributes(fqn, "__construct", false)
            }
            ComponentTarget::Anonymous { view } => self.anonymous_component_attributes(view),
        }
    }

    /// The attribute of `target` written as `written` (kebab or camel
    /// case alike), when the component declares it.
    pub(crate) fn component_attribute(
        &self,
        target: &ComponentTarget,
        written: &str,
    ) -> Option<ComponentAttribute> {
        let variable = camel_case_attr_name(written);
        self.component_attributes(target)
            .into_iter()
            .find(|attribute| attribute.variable == variable)
    }

    /// Where the attribute of `target` written as `written` is declared:
    /// the parameter or property a class reads it into, or the `@props`
    /// entry (or first read) of an anonymous template.
    pub(crate) fn component_attribute_location(
        &self,
        target: &ComponentTarget,
        written: &str,
    ) -> Option<Location> {
        let attribute = self.component_attribute(target, written)?;
        match (target, &attribute.source) {
            (
                ComponentTarget::Class { fqn, .. } | ComponentTarget::Livewire { fqn },
                AttributeSource::Parameter { method },
            ) => self.method_parameter_location(fqn, method, &attribute.variable),
            (
                ComponentTarget::Class { fqn, .. } | ComponentTarget::Livewire { fqn },
                AttributeSource::Property,
            ) => self.class_member_declaration_location(fqn, &attribute.variable, true),
            (ComponentTarget::Anonymous { view }, AttributeSource::Prop) => {
                let source = self.blade_view_source(view)?;
                let entry = signature::extract_props(&source)?
                    .into_iter()
                    .find(|entry| camel_case_attr_name(&entry.name) == attribute.variable)?;
                self.view_location(view, &source, entry.name_offset, entry.name.len())
            }
            (ComponentTarget::Anonymous { view }, AttributeSource::ImplicitProp) => {
                self.first_read_location(view, &attribute.variable)
            }
            _ => None,
        }
    }

    /// The view a component renders: an anonymous component's template,
    /// or the view a class component's `render()` returns (by Laravel's
    /// `components.` convention when no render site names one).
    pub(crate) fn component_view(&self, target: &ComponentTarget) -> Option<String> {
        match target {
            ComponentTarget::Anonymous { view } => Some(view.clone()),
            ComponentTarget::Class { fqn, tag } => self.render_view_of(fqn).or_else(|| {
                let discovery = self.blade_discovery();
                view_names_for_component_tag(tag, &self.anonymous_component_namespaces())
                    .into_iter()
                    .find(|name| discovery.views.contains_key(name))
            }),
            ComponentTarget::Livewire { .. } => None,
        }
    }

    /// The named slots `target` takes: the names its view reads that
    /// neither the view, the class behind it, nor a service provider
    /// supplies, so only the tag can, through an attribute or a slot.
    ///
    /// A class component's constructor parameters are left out: the class
    /// is built from the tag's attributes before its slots are rendered,
    /// so a slot cannot fill one.
    pub(crate) fn component_slot_names(&self, target: &ComponentTarget) -> Vec<String> {
        let Some(view) = self.component_view(target) else {
            return Vec::new();
        };
        let Some(source) = self.blade_view_source(&view) else {
            return Vec::new();
        };
        let implicit = {
            let directives = self.blade.directives.read();
            super::implicit_props::implicit_props(&source, &directives)
        };
        if implicit.is_empty() {
            return implicit;
        }
        let names = std::slice::from_ref(&view);
        let (backing, _) = self.blade_backing_class_vars(names);
        let shared = self.blade_provider_vars(names);
        let parameters: Vec<String> = match target {
            ComponentTarget::Class { .. } => self
                .component_attributes(target)
                .into_iter()
                .map(|attribute| attribute.variable)
                .collect(),
            _ => Vec::new(),
        };
        implicit
            .into_iter()
            .filter(|name| {
                !backing
                    .iter()
                    .chain(shared.iter())
                    .any(|(supplied, _)| supplied == name)
                    && !parameters.contains(name)
            })
            .collect()
    }

    /// Where the slot `name` of `target` is read in its view, for
    /// navigating from the `<x-slot>` that fills it.
    pub(crate) fn component_slot_location(
        &self,
        target: &ComponentTarget,
        name: &str,
    ) -> Option<Location> {
        let view = self.component_view(target)?;
        self.first_read_location(&view, name)
    }

    /// The components the template at `uri` is rendered inside of, as a
    /// tag in the body of another component: the ones whose data its
    /// `@aware` can pull from.
    pub(crate) fn enclosing_components_of_template(&self, uri: &str) -> Vec<ComponentTarget> {
        let view_names = self.view_names_for_blade_uri(uri);
        let tags = component_tag_names(&view_names, &self.anonymous_component_namespaces());
        if tags.is_empty() {
            return Vec::new();
        }
        let needles = component_tag_needles(&tags);
        let mut parents: Vec<(TagKind, String)> = Vec::new();
        for (caller, content) in self.blade_caller_snapshot() {
            if caller == uri || !may_contain_component_tag(&content, &needles) {
                continue;
            }
            let spans = tag_spans(&content);
            for tag in spans.iter().filter(|tag| renders_one_of(tag, &tags)) {
                for parent in enclosing_component_tags(&spans, tag.span.start) {
                    let key = (parent.kind, parent.name.clone());
                    if !parents.contains(&key) {
                        parents.push(key);
                    }
                }
            }
        }
        parents
            .into_iter()
            .filter_map(|(kind, name)| self.component_target(kind, &name))
            .fold(Vec::new(), |mut targets, target| {
                if !targets.contains(&target) {
                    targets.push(target);
                }
                targets
            })
    }

    /// The location of `$param` in the signature of `class_fqn::method`.
    fn method_parameter_location(
        &self,
        class_fqn: &str,
        method: &str,
        param: &str,
    ) -> Option<Location> {
        let method_at = self.class_member_declaration_location(class_fqn, method, false)?;
        let content = self.get_file_content(method_at.uri.as_str())?;
        let from = position_to_byte_offset(&content, method_at.range.start);
        // The signature ends where the body opens (or at the `;` of an
        // abstract one); a parameter is never past that.
        let end = content[from..]
            .find(['{', ';'])
            .map_or(content.len(), |at| from + at);
        let at = find_variable(&content[from..end], param)? + from;
        Some(Location {
            uri: method_at.uri,
            range: byte_range_to_lsp_range(&content, at, at + 1 + param.len()),
        })
    }

    /// The view the `render()` method of `class_fqn` returns, read from
    /// the class file's recorded view names.
    fn render_view_of(&self, class_fqn: &str) -> Option<String> {
        use crate::symbol_map::{StringKeyKind, SymbolKind};

        let class_fqn = class_fqn.trim_start_matches('\\');
        let uri = self.class_declaration_uri(class_fqn)?;
        // A file the index let go of is read the way the editor would have
        // it, which takes its parse.
        self.wake_dormant_files(std::iter::once(uri.as_str()));
        let map = self.symbol_map_for(&uri)?;
        let classes = self.shared_classes_for_uri(&uri)?;
        map.spans.iter().find_map(|span| {
            let SymbolKind::StringKey {
                kind: StringKeyKind::View,
                key,
                ..
            } = &span.kind
            else {
                return None;
            };
            let class = crate::class_lookup::find_class_at_offset(&classes, span.start)?;
            (class.fqn().eq_ignore_ascii_case(class_fqn)
                && super::backing_class::is_in_render_method(class, span.start))
            .then(|| key.to_string())
        })
    }

    /// Where the view `view` first reads `$name`.
    fn first_read_location(&self, view: &str, name: &str) -> Option<Location> {
        let source = self.blade_view_source(view)?;
        // Comments and `@verbatim` read nothing; a `@php` block does.
        let masked = mask_inert_regions(&source, false);
        let at = find_variable(&masked, name)?;
        self.view_location(view, &source, at, name.len() + 1)
    }

    /// `len` bytes at `start` in the view `view`, whose text is `source`.
    fn view_location(
        &self,
        view: &str,
        source: &str,
        start: usize,
        len: usize,
    ) -> Option<Location> {
        let path = self.blade_view_path(view)?;
        Some(Location {
            uri: crate::util::path_to_url(&path)?,
            range: byte_range_to_lsp_range(source, start, start + len),
        })
    }

    /// The attributes a component class accepts: the parameters of the
    /// method that receives them, plus (for Livewire) the public
    /// properties an attribute of the same name binds.
    fn class_component_attributes(
        &self,
        fqn: &str,
        method: &'static str,
        public_properties: bool,
    ) -> Vec<ComponentAttribute> {
        let Some(class) = self.find_or_load_class(fqn.trim_matches('\\')) else {
            return Vec::new();
        };
        let loader = |name: Fqn<'_>| self.find_or_load_class(&name);
        let resolved = crate::virtual_members::resolve_class_fully_maybe_cached(
            &class,
            &loader,
            Some(&self.resolved_class_cache),
        );

        let mut attributes: Vec<ComponentAttribute> = Vec::new();
        if let Some(signature) = resolved
            .methods
            .iter()
            .find(|candidate| candidate.name.eq_ignore_ascii_case(method))
        {
            for param in signature.parameters.iter() {
                // A variadic parameter collects what is left over
                // positionally, so no attribute names it.
                if param.is_variadic {
                    continue;
                }
                let variable = param.name.trim_start_matches('$').to_string();
                push_attribute(
                    &mut attributes,
                    ComponentAttribute {
                        name: kebab_case(&variable),
                        variable,
                        detail: param
                            .type_hint
                            .as_ref()
                            .map(|ty| ty.to_string())
                            .unwrap_or_default(),
                        required: param.is_required,
                        source: AttributeSource::Parameter { method },
                    },
                );
            }
        }
        if public_properties {
            for property in resolved.properties.iter() {
                if property.is_static || property.visibility != Visibility::Public {
                    continue;
                }
                push_attribute(
                    &mut attributes,
                    ComponentAttribute {
                        name: kebab_case(&property.name),
                        variable: property.name.to_string(),
                        detail: property
                            .type_hint
                            .as_ref()
                            .map(|ty| ty.to_string())
                            .unwrap_or_default(),
                        // A property always holds whatever it was
                        // declared with, so no tag is short of it.
                        required: false,
                        source: AttributeSource::Property,
                    },
                );
            }
        }
        attributes
    }

    /// The attributes an anonymous component accepts: what its template's
    /// `@props` declares, then the names its body reads that nothing in the
    /// template defines.
    ///
    /// `@aware` is deliberately left out: those entries are pulled from
    /// the surrounding component's data rather than named by the tag.
    fn anonymous_component_attributes(&self, view: &str) -> Vec<ComponentAttribute> {
        let Some(source) = self.blade_view_source(view) else {
            return Vec::new();
        };
        let mut attributes = Vec::new();
        for entry in signature::extract_props(&source).unwrap_or_default() {
            push_attribute(
                &mut attributes,
                ComponentAttribute {
                    name: kebab_case(&entry.name),
                    variable: camel_case_attr_name(&entry.name),
                    detail: entry
                        .default
                        .as_ref()
                        .map(|default| format!("= {default}"))
                        .unwrap_or_default(),
                    required: entry.default.is_none(),
                    source: AttributeSource::Prop,
                },
            );
        }
        // A small partial usually has no `@props` line at all and reads the
        // tag's attributes straight off its own scope. Nothing but the tag
        // can fill a name the template neither defines nor is handed, so
        // reading one is the template declaring an attribute implicitly
        // (see [`super::implicit_props`]).
        let implicit = {
            let directives = self.blade.directives.read();
            super::implicit_props::implicit_props(&source, &directives)
        };
        if implicit.is_empty() {
            return attributes;
        }
        // Only worth asking once the template turns out to read something
        // it does not declare: a template whose `@props` covers its whole
        // body pays for neither lookup.
        let view = view.to_string();
        let names = std::slice::from_ref(&view);
        let (backing, _) = self.blade_backing_class_vars(names);
        let shared = self.blade_provider_vars(names);
        for name in implicit {
            // A member of the class backing the view, or a variable a
            // provider shares or composes into it, reaches the template
            // whatever the tag writes, so neither is the tag's to pass.
            if backing
                .iter()
                .chain(shared.iter())
                .any(|(supplied, _)| supplied == &name)
            {
                continue;
            }
            push_attribute(
                &mut attributes,
                ComponentAttribute {
                    name: kebab_case(&name),
                    variable: name,
                    detail: "implicit prop".to_string(),
                    // The template has no value of its own for it, so a tag
                    // that leaves it out renders an undefined variable.
                    required: true,
                    source: AttributeSource::ImplicitProp,
                },
            );
        }
        attributes
    }
}

/// Whether `tag` is written for one of the Blade component names `tags`.
fn renders_one_of(tag: &TagSpan, tags: &[String]) -> bool {
    tag.kind
        .blade_name(&tag.name)
        .is_some_and(|name| tags.iter().any(|known| *known == name))
}

/// The offset of the first `$name` in `text` that is the whole variable,
/// not the start of a longer one.
pub(crate) fn find_variable(text: &str, name: &str) -> Option<usize> {
    let needle = format!("${name}");
    let bytes = text.as_bytes();
    let mut from = 0;
    while let Some(found) = text[from..].find(&needle) {
        let at = from + found;
        let end = at + needle.len();
        if !bytes
            .get(end)
            .is_some_and(|&b| b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80)
        {
            return Some(at);
        }
        from = end;
    }
    None
}

/// Record an attribute, leaving an earlier entry of the same name alone.
///
/// A Livewire component usually declares a `mount()` parameter and the
/// public property it assigns under one name; the parameter is the one
/// that describes what the tag passes.
fn push_attribute(attributes: &mut Vec<ComponentAttribute>, attribute: ComponentAttribute) {
    if attributes
        .iter()
        .any(|existing| existing.name == attribute.name)
    {
        return;
    }
    attributes.push(attribute);
}
