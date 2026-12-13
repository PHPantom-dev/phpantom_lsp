//! The members of a Livewire component its view names in `wire:` attributes.
//!
//! `wire:model="title"` binds an input to the component's public property
//! `$title`, and `wire:click="save"` (like `wire:submit`, `wire:keydown` and
//! the other event listeners) calls its public method `save()`.  Neither is
//! PHP, so neither reaches the virtual PHP the rest of the engine reads:
//! this finds them in the raw template, for completion, go-to-definition and
//! the check that the component declares the member.
//!
//! Only a value that is plainly one member is read.  Livewire's magic
//! actions (`$refresh`, `$set('title', '')`, `$parent.save`), a value with
//! Blade in it, and a JavaScript expression are left alone.

use std::ops::Range;
use std::sync::Arc;

use crate::Backend;
use crate::class_lookup::Fqn;
use crate::types::{ClassInfo, Visibility};

/// The base class every Livewire component extends.
const LIVEWIRE_BASE: &str = "Livewire\\Component";

/// The `wire:` directives whose value calls an action: the browser events
/// Livewire listens for, `wire:poll` and `wire:init`.
const ACTION_DIRECTIVES: [&str; 18] = [
    "click",
    "dblclick",
    "submit",
    "change",
    "input",
    "blur",
    "focus",
    "keydown",
    "keyup",
    "keypress",
    "mouseenter",
    "mouseleave",
    "mousedown",
    "mouseup",
    "scroll",
    "contextmenu",
    "poll",
    "init",
];

/// Lifecycle hooks Livewire calls itself and refuses to run as an action,
/// so completion does not offer them.
const LIFECYCLE_HOOKS: [&str; 7] = [
    "mount",
    "boot",
    "booted",
    "render",
    "rendering",
    "rendered",
    "exception",
];

/// Lifecycle hook families, matched by prefix: `hydrate`, `updatingTitle`.
const LIFECYCLE_PREFIXES: [&str; 4] = ["hydrate", "dehydrate", "updating", "updated"];

/// What a `wire:` attribute's value names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WireTarget {
    /// A public property, by `wire:model`.
    Property,
    /// A public method, by an event listener.
    Action,
}

/// One `wire:` attribute value that names a member.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WireMember {
    pub(crate) target: WireTarget,
    /// The member's name as written.
    pub(crate) name: String,
    /// Where the name sits in the template.
    pub(crate) span: Range<usize>,
}

/// The `wire:` attribute value the cursor is writing a member name in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WireCursor {
    pub(crate) target: WireTarget,
    /// Where the name being written starts.
    pub(crate) start: usize,
    /// The whole name the cursor sits in, for go-to-definition.
    pub(crate) name: String,
}

/// One `wire:` attribute, with its value's span.
struct WireAttribute {
    target: WireTarget,
    value: Range<usize>,
}

/// Every `wire:` attribute in `source` whose directive names a member,
/// whether or not its value does.
fn wire_attributes(source: &str) -> Vec<WireAttribute> {
    let bytes = source.as_bytes();
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = source[from..].find("wire:") {
        let start = from + at;
        from = start + "wire:".len();
        if start == 0 || !bytes[start - 1].is_ascii_whitespace() || !in_html_tag(source, start) {
            continue;
        }
        let directive_end = source[from..]
            .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':')))
            .map_or(source.len(), |len| from + len);
        let directive = &source[from..directive_end];
        let base = directive.split('.').next().unwrap_or_default();
        let target = if base == "model" {
            WireTarget::Property
        } else if ACTION_DIRECTIVES.contains(&base) {
            WireTarget::Action
        } else {
            continue;
        };
        let rest = &source[directive_end..];
        let Some(after_eq) = rest.strip_prefix('=') else {
            continue;
        };
        let Some(quote) = after_eq.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
            continue;
        };
        let value_start = directive_end + 2;
        let Some(len) = source[value_start..].find(quote) else {
            continue;
        };
        found.push(WireAttribute {
            target,
            value: value_start..value_start + len,
        });
        from = value_start + len;
    }
    found
}

/// Whether `offset` is inside an HTML tag: the nearest `<` before it comes
/// after the nearest `>`.
fn in_html_tag(source: &str, offset: usize) -> bool {
    let before = &source[..offset];
    match (before.rfind('<'), before.rfind('>')) {
        (Some(open), Some(close)) => open > close,
        (Some(_), None) => true,
        _ => false,
    }
}

/// The member a value names, as `(start, end)` offsets within it, or `None`
/// for one that is not plainly a single member.
///
/// A property binding may reach into it (`form.title`, `items.0`), so only
/// its first segment is the property; an action may pass arguments
/// (`delete(3)`).
fn member_in_value(target: WireTarget, value: &str) -> Option<(usize, usize)> {
    let start = value.len() - value.trim_start().len();
    let name_len = value[start..]
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(value.len() - start);
    let name = &value[start..start + name_len];
    if name.is_empty() || name.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let rest = value[start + name_len..].trim_end();
    let plain = match target {
        WireTarget::Property => rest.is_empty() || rest.starts_with(['.', '[']),
        WireTarget::Action => {
            let rest = rest.trim_start();
            rest.is_empty() || (rest.starts_with('(') && rest.ends_with(')'))
        }
    };
    (plain && !value.contains("{{") && !value.contains("{!!")).then_some((start, start + name_len))
}

/// Every member `source`'s `wire:` attributes name.
pub(crate) fn wire_members(source: &str) -> Vec<WireMember> {
    wire_attributes(source)
        .into_iter()
        .filter_map(|attribute| {
            let value = &source[attribute.value.clone()];
            let (start, end) = member_in_value(attribute.target, value)?;
            Some(WireMember {
                target: attribute.target,
                name: value[start..end].to_string(),
                span: attribute.value.start + start..attribute.value.start + end,
            })
        })
        .collect()
}

/// The member name the cursor at `offset` is in, or is about to write, in a
/// `wire:` attribute's value.
pub(crate) fn wire_cursor_at(source: &str, offset: usize) -> Option<WireCursor> {
    let attribute = wire_attributes(source)
        .into_iter()
        .find(|attribute| attribute.value.start <= offset && offset <= attribute.value.end)?;
    let value = &source[attribute.value.clone()];
    let start = attribute.value.start + (value.len() - value.trim_start().len());
    if offset < start {
        return None;
    }
    let is_name = |c: char| c.is_ascii_alphanumeric() || c == '_';
    // Only the leading name is a member: past it the cursor is writing an
    // argument or a nested key.
    if !source[start..offset].chars().all(is_name) {
        return None;
    }
    let end = source[start..attribute.value.end]
        .find(|c: char| !is_name(c))
        .map_or(attribute.value.end, |len| start + len);
    Some(WireCursor {
        target: attribute.target,
        start,
        name: source[start..end].to_string(),
    })
}

/// Whether a public method is one Livewire runs itself rather than as an
/// action.
fn is_lifecycle_hook(name: &str) -> bool {
    LIFECYCLE_HOOKS
        .iter()
        .any(|hook| name.eq_ignore_ascii_case(hook))
        || LIFECYCLE_PREFIXES.iter().any(|prefix| {
            name.get(..prefix.len())
                .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
        })
}

/// A member a `wire:` attribute can name, for completion.
pub(crate) struct WireCandidate {
    pub(crate) name: String,
    /// The declared type of a property, or the signature of a method.
    pub(crate) detail: String,
}

impl Backend {
    /// The Livewire component class the template at `uri` renders with.
    ///
    /// A single-file component's is the class the template carries, and a
    /// multi-file component's the one the PHP file beside it declares.
    /// Otherwise it is read from the template's cached scope when a refresh
    /// pass built one, and worked out from its view names when not.
    pub(crate) fn livewire_view_component(&self, uri: &str) -> Option<Arc<ClassInfo>> {
        if let Some(content) = self.get_file_content_arc(uri)
            && let Some(fqn) = crate::blade::template_component_class(uri, &content)
        {
            return self.find_or_load_class(&fqn);
        }
        if let Some(fqn) = self.multi_file_view_class(uri) {
            return self.find_or_load_class(&fqn);
        }
        let cached = self
            .blade
            .injected_vars
            .read()
            .get(uri)
            .map(|scope| scope.this_class.clone());
        let fqn = match cached {
            Some(fqn) => fqn?,
            None => {
                let view_names = self.view_names_for_blade_uri(uri);
                if view_names.is_empty() {
                    return None;
                }
                self.blade_backing_class_vars(&view_names).1?
            }
        };
        self.find_or_load_class(fqn.trim_start_matches('\\'))
    }

    /// The members of `class` a `wire:` attribute of `target` can name,
    /// sorted by name: its public properties, or its public methods apart
    /// from the lifecycle hooks.  Livewire's own base class contributes
    /// none, since its public surface is the framework's API rather than
    /// the component's.
    pub(crate) fn wire_candidates(
        &self,
        class: &ClassInfo,
        target: WireTarget,
    ) -> Vec<WireCandidate> {
        let loader = |name: Fqn<'_>| self.find_or_load_class(&name);
        let resolved = crate::virtual_members::resolve_class_fully_maybe_cached(
            class,
            &loader,
            Some(&self.resolved_class_cache),
        );
        // The base class resolved the same way, so the members its traits
        // bring in are recognised as the framework's too.
        let base = self.find_or_load_class(LIVEWIRE_BASE).map(|base| {
            crate::virtual_members::resolve_class_fully_maybe_cached(
                &base,
                &loader,
                Some(&self.resolved_class_cache),
            )
        });
        let mut candidates: Vec<WireCandidate> = match target {
            WireTarget::Property => resolved
                .properties
                .iter()
                .filter(|property| {
                    !property.is_static
                        && property.visibility == Visibility::Public
                        && !base.as_ref().is_some_and(|base| {
                            base.properties.iter().any(|own| own.name == property.name)
                        })
                })
                .map(|property| WireCandidate {
                    name: property.name.to_string(),
                    detail: property
                        .type_hint
                        .as_ref()
                        .map(|ty| ty.to_string())
                        .unwrap_or_default(),
                })
                .collect(),
            WireTarget::Action => resolved
                .methods
                .iter()
                .filter(|method| {
                    !method.is_static
                        && method.visibility == Visibility::Public
                        && !method.name.starts_with("__")
                        && !is_lifecycle_hook(&method.name)
                        && !base.as_ref().is_some_and(|base| {
                            base.methods
                                .iter()
                                .any(|own| own.name.eq_ignore_ascii_case(&method.name))
                        })
                })
                .map(|method| WireCandidate {
                    name: method.name.to_string(),
                    detail: format!(
                        "({})",
                        method
                            .parameters
                            .iter()
                            .map(|param| param.name.to_string())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                })
                .collect(),
        };
        candidates.sort_by(|a, b| a.name.cmp(&b.name));
        candidates.dedup_by(|a, b| a.name == b.name);
        candidates
    }

    /// Whether `class` has a member a `wire:` attribute of `target` names
    /// `name` by, or might have one this cannot see: a component that
    /// handles calls through a `__call` of its own answers to any action.
    pub(crate) fn wire_member_exists(
        &self,
        class: &ClassInfo,
        target: WireTarget,
        name: &str,
    ) -> bool {
        let loader = |fqn: Fqn<'_>| self.find_or_load_class(&fqn);
        let resolved = crate::virtual_members::resolve_class_fully_maybe_cached(
            class,
            &loader,
            Some(&self.resolved_class_cache),
        );
        match target {
            WireTarget::Property => resolved.properties.iter().any(|property| {
                property.name == name
                    && !property.is_static
                    && property.visibility == Visibility::Public
            }),
            WireTarget::Action => {
                resolved.methods.iter().any(|method| {
                    method.name.eq_ignore_ascii_case(name)
                        && !method.is_static
                        && method.visibility == Visibility::Public
                }) || self.handles_own_calls(class)
            }
        }
    }

    /// Whether `class`, or a parent of it below Livewire's base class,
    /// declares `__call`.
    fn handles_own_calls(&self, class: &ClassInfo) -> bool {
        let mut current: Option<Arc<ClassInfo>> = None;
        let mut seen = 0;
        loop {
            let class = current.as_deref().unwrap_or(class);
            if class.fqn().eq_ignore_ascii_case(LIVEWIRE_BASE) {
                return false;
            }
            if class.get_method("__call").is_some() {
                return true;
            }
            let Some(parent) = class.parent_class else {
                return false;
            };
            seen += 1;
            // A parent chain that loops back on itself is broken code;
            // stop rather than walk it forever.
            if seen > 64 {
                return false;
            }
            current = self.find_or_load_class(&parent);
            if current.is_none() {
                return false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(source: &str) -> Vec<(WireTarget, String)> {
        wire_members(source)
            .into_iter()
            .map(|member| {
                assert_eq!(&source[member.span.clone()], member.name);
                (member.target, member.name)
            })
            .collect()
    }

    #[test]
    fn model_and_actions_name_members() {
        assert_eq!(
            names(
                "<input wire:model.live=\"form.title\">\n<button wire:click=\"delete(3)\" wire:keydown.enter='save'>"
            ),
            vec![
                (WireTarget::Property, "form".to_string()),
                (WireTarget::Action, "delete".to_string()),
                (WireTarget::Action, "save".to_string()),
            ]
        );
    }

    #[test]
    fn magic_and_dynamic_values_are_left_alone() {
        assert!(
            names(
                "<button wire:click=\"$refresh\" wire:submit=\"{{ $action }}\" wire:change=\"a && b\">"
            )
            .is_empty()
        );
        // A directive that names no member, and text outside a tag.
        assert!(
            names("<div wire:loading wire:target=\"save\"> wire:click=\"save\"</div>").is_empty()
        );
    }

    #[test]
    fn the_cursor_is_found_in_a_value() {
        let source = "<button wire:click=\"sa\">";
        let offset = source.find("sa\"").unwrap() + 2;
        let cursor = wire_cursor_at(source, offset).unwrap();
        assert_eq!(cursor.target, WireTarget::Action);
        assert_eq!(cursor.name, "sa");
        assert_eq!(&source[cursor.start..offset], "sa");

        let empty = "<input wire:model=\"\">";
        let cursor = wire_cursor_at(empty, empty.find("\"\"").unwrap() + 1).unwrap();
        assert_eq!(cursor.target, WireTarget::Property);
        assert!(cursor.name.is_empty());

        // Inside the arguments is not the member.
        let args = "<button wire:click=\"delete(id)\">";
        assert!(wire_cursor_at(args, args.find("id)").unwrap() + 1).is_none());
    }

    #[test]
    fn lifecycle_hooks_are_recognised() {
        assert!(is_lifecycle_hook("mount"));
        assert!(is_lifecycle_hook("updatedTitle"));
        assert!(is_lifecycle_hook("hydrate"));
        assert!(!is_lifecycle_hook("save"));
    }
}
