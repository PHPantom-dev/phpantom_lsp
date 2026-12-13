//! The code lenses Laravel puts on a class: the routes that dispatch to a
//! controller's methods, and the classes and files a class is paired with.

use tower_lsp_server::gen_lsp_types::{CodeLens, Location, Position, Range};

use crate::Backend;
use crate::code_lens::{MethodLens, line_indent};
use crate::laravel::virtual_members::RouteAction;
use crate::text_position::LineIndex;
use crate::types::ClassInfo;

impl Backend {
    /// The lenses on the methods of a controller, one per route that
    /// dispatches to a method, each going to where the route is registered.
    /// Discovering the routes reads every user file's symbol map, so the
    /// caller asks only once the workspace is indexed.
    pub(crate) fn laravel_route_method_lenses(&self, class: &ClassInfo) -> Vec<MethodLens> {
        if !self.resolved_class_cache.read().laravel().is_enabled() {
            return Vec::new();
        }
        let routes = self.cached_routes();
        let mut lenses = Vec::new();
        for action in routes.controller_actions(&class.fqn()) {
            let Some(method) = class
                .methods
                .iter()
                .find(|method| method.name.eq_ignore_ascii_case(&action.method))
            else {
                continue;
            };
            let position = action.declaration.position;
            lenses.push(MethodLens {
                method: method.name,
                title: route_lens_title(action),
                targets: vec![(
                    String::new(),
                    Location {
                        uri: (*action.declaration.file).clone(),
                        range: Range {
                            start: position,
                            end: position,
                        },
                    },
                )],
            });
        }
        lenses
    }

    /// The lenses linking a Laravel class to the classes and files it is
    /// paired with (a model's factory, policy, observers, migrations and
    /// resources, an event's listeners, and the way back), one per kind of
    /// link.  A link that belongs to a method sits on the method's line.
    pub(crate) fn push_laravel_related_lenses(
        &self,
        uri: &str,
        class: &ClassInfo,
        index: &LineIndex,
        lenses: &mut Vec<CodeLens>,
    ) {
        let links = self.laravel_related_links(class);
        if links.is_empty() {
            return;
        }
        // Group by line and kind, keeping the order the links came in.
        type Targets = Vec<(String, Location)>;
        let mut groups: Vec<(u32, (&str, &str), Targets)> = Vec::new();
        for link in links {
            let offset = link
                .anchor
                .and_then(|anchor| class.methods.iter().find(|method| method.name == anchor))
                .map_or(class.keyword_offset, |method| method.name_offset);
            match groups
                .iter_mut()
                .find(|(known, kind, _)| *known == offset && *kind == link.kind)
            {
                Some((_, _, targets)) => {
                    if !targets.iter().any(|(_, known)| *known == link.location) {
                        targets.push((link.label, link.location));
                    }
                }
                None => groups.push((offset, link.kind, vec![(link.label, link.location)])),
            }
        }
        for (offset, (singular, plural), targets) in groups {
            let line = index.line_of(offset as usize);
            let position = Position {
                line: line as u32,
                character: line_indent(index, line),
            };
            let title = match targets.as_slice() {
                [(label, _)] => format!("{singular}: {label}"),
                _ => format!("{} {plural}", targets.len()),
            };
            lenses.extend(self.targets_lens(uri, position, title, targets));
        }
    }
}

/// The title of the lens for a route that dispatches to a controller
/// method: its verbs, its URI and its name, as far as they are known
/// (`GET /orders/{order} · orders.show`).
fn route_lens_title(action: &RouteAction) -> String {
    let mut title = action.verbs.clone();
    if !action.uri.is_empty() {
        if !title.is_empty() {
            title.push(' ');
        }
        if !action.uri.starts_with('/') {
            title.push('/');
        }
        title.push_str(&action.uri);
    }
    if let Some(name) = &action.name {
        if !title.is_empty() {
            title.push_str(" · ");
        }
        title.push_str(name);
    }
    if title.is_empty() {
        title.push_str("Route");
    }
    title
}
