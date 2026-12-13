//! The lenses on the classes Magento wires up: the events an observer
//! observes, the plugins on a class and the types a plugin is on, and the
//! web API routes that serve a class's methods.

use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::code_lens::{MethodLens, line_indent};
use crate::text_position::LineIndex;
use crate::types::ClassInfo;

impl Backend {
    /// The lenses on a class an `events.xml` attaches as an observer, one
    /// per event it observes: to the places in the workspace that dispatch
    /// the event, or to the `events.xml` when none does.
    pub(crate) fn push_magento_observer_lenses(
        &self,
        uri: &str,
        class: &ClassInfo,
        index: &LineIndex,
        lenses: &mut Vec<CodeLens>,
    ) {
        if class.keyword_offset == 0 {
            return;
        }
        let observed = self.magento_events_observed_by(class.fqn().as_str());
        if observed.is_empty() {
            return;
        }
        let line = index.line_of(class.keyword_offset as usize);
        let position = Position {
            line: line as u32,
            character: line_indent(index, line),
        };
        for (event, declaration) in observed {
            let dispatches = self.magento_event_dispatch_locations(&event);
            let title = match dispatches.len() {
                0 => format!("Observes: {event}"),
                1 => format!("Dispatched: {event}"),
                count => format!("Dispatched: {event} ({count} places)"),
            };
            let targets: Vec<(String, Location)> = if dispatches.is_empty() {
                vec![(String::new(), declaration)]
            } else {
                dispatches
                    .into_iter()
                    .map(|location| (String::new(), location))
                    .collect()
            };
            lenses.extend(self.targets_lens(uri, position, title, targets));
        }
    }

    /// The lenses on a class Magento wires up: the plugins registered on
    /// it, the types its plugin class is registered on, and the web API
    /// routes that serve its methods.
    pub(crate) fn push_magento_class_lenses(
        &self,
        uri: &str,
        class: &ClassInfo,
        index: &LineIndex,
        lenses: &mut Vec<CodeLens>,
    ) {
        if class.keyword_offset == 0 {
            return;
        }
        let fqn = class.fqn();
        let mut plugin_classes: Vec<String> = Vec::new();
        let mut subjects: Vec<String> = Vec::new();
        {
            let config = self.magento_di();
            for plugin in config.plugins_on(fqn.as_str()) {
                if !plugin_classes.contains(&plugin.class) {
                    plugin_classes.push(plugin.class.clone());
                }
            }
            for plugin in config.plugins_of_class(fqn.as_str()) {
                if !config.is_virtual_type(&plugin.subject) && !subjects.contains(&plugin.subject) {
                    subjects.push(plugin.subject.clone());
                }
            }
        }
        let mut routes: Vec<Location> = Vec::new();
        self.for_each_magento_webapi_route_of(fqn.as_str(), |route| {
            if !routes.contains(&route.location) {
                routes.push(route.location.clone());
            }
        });
        let plugin_targets = self.magento_class_locations(&plugin_classes);
        let subject_targets = self.magento_class_locations(&subjects);
        if plugin_targets.is_empty() && subject_targets.is_empty() && routes.is_empty() {
            return;
        }
        let line = index.line_of(class.keyword_offset as usize);
        let position = Position {
            line: line as u32,
            character: line_indent(index, line),
        };
        let titled = [
            (plugin_targets, "1 plugin class", "plugin classes", ""),
            (subject_targets, "Plugin on 1 type", "types", "Plugin on "),
            (routes, "1 web API route", "web API routes", ""),
        ];
        for (locations, singular, plural, prefix) in titled {
            let title = match locations.len() {
                1 => singular.to_string(),
                count => format!("{prefix}{count} {plural}"),
            };
            let targets = locations
                .into_iter()
                .map(|location| (String::new(), location))
                .collect();
            lenses.extend(self.targets_lens(uri, position, title, targets));
        }
    }

    /// Where each of the classes `names` is declared, those that load.
    fn magento_class_locations(&self, names: &[String]) -> Vec<Location> {
        let mut locations: Vec<Location> = Vec::new();
        for name in names {
            if let Some(location) = self.class_declaration_location(name)
                && !locations.contains(&location)
            {
                locations.push(location);
            }
        }
        locations
    }

    /// The lenses on the methods of a class Magento wires up, by method: one
    /// to the plugin methods that intercept a method, and one per web API
    /// route that serves it, which goes to the route.
    pub(crate) fn magento_method_lenses(&self, class: &ClassInfo) -> Vec<MethodLens> {
        let mut out = Vec::new();
        for (method, count, locations) in self.magento_intercepted_methods(class) {
            let title = match count {
                1 => "1 plugin".to_string(),
                count => format!("{count} plugins"),
            };
            let targets = locations
                .into_iter()
                .map(|location| (String::new(), location))
                .collect();
            out.push(MethodLens {
                method,
                title,
                targets,
            });
        }
        self.for_each_magento_webapi_route_of(class.fqn().as_str(), |route| {
            if let Some(method) = class
                .methods
                .iter()
                .find(|method| method.name.eq_ignore_ascii_case(&route.method))
            {
                out.push(MethodLens {
                    method: method.name,
                    title: format!("{} {}", route.http_method, route.url),
                    targets: vec![(String::new(), route.location.clone())],
                });
            }
        });
        out
    }
}
