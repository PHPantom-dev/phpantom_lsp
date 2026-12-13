//! Go-to-definition for the string keys Laravel declares.
//!
//! Laravel encodes several kinds of navigable references as plain string
//! literals: `config('app.name')`, `view('emails.welcome')`,
//! `route('users.index')`, `__('messages.saved')`.  The dispatch over every
//! kind is [`crate::definition::resolve_string_key`] and
//! [`crate::references::find_string_key_references`]; this module answers
//! the kinds only Laravel's own files declare.

use super::{resolve_config_key_declaration, resolve_config_key_declaration_exact};
use super::{route_names, trans_keys, view_names};

use tower_lsp_server::gen_lsp_types::Location;

/// Go-to-definition for the string keys Laravel itself declares: config
/// keys, views, routes, translations, commands and the other names its
/// providers register.  Empty for any other kind; [`crate::definition::resolve_string_key`]
/// dispatches every kind and hands the Laravel ones here.
pub(crate) fn resolve_laravel_string_key(
    backend: &crate::Backend,
    kind: &crate::symbol_map::StringKeyKind,
    key: &str,
    uri: &str,
) -> Vec<Location> {
    use crate::symbol_map::StringKeyKind;
    match kind {
        StringKeyKind::Config => {
            if crate::laravel::symbol_map::resources::resource_from_config_key(key).is_some() {
                resolve_config_key_declaration_exact(backend, key)
                    .into_iter()
                    .collect()
            } else {
                resolve_config_key_declaration(backend, key)
                    .into_iter()
                    .collect()
            }
        }
        StringKeyKind::ConfigResource(resource) => {
            let config_key = crate::laravel::symbol_map::resources::config_key(*resource, key);
            resolve_config_key_declaration_exact(backend, &config_key)
                .into_iter()
                .collect()
        }
        StringKeyKind::View => view_names::resolve_view_definitions(backend, key),
        StringKeyKind::Route => route_names::resolve_route_definitions(backend, key),
        StringKeyKind::Trans => trans_keys::resolve_trans_definitions(backend, key),
        StringKeyKind::Command => resolve_command_definition(backend, key)
            .into_iter()
            .collect(),
        StringKeyKind::MorphAlias => resolve_morph_alias_definitions(backend, key),
        StringKeyKind::GateAbility => resolve_gate_ability_definitions(backend, key),
        StringKeyKind::QueueName => {
            let index_key = crate::reference_index::string_key_reference_key(*kind, key);
            let snapshot = backend.user_file_symbol_maps_for_reference_keys(&[index_key]);
            queue_name_usages(backend, uri, key, &snapshot)
        }
        StringKeyKind::Middleware => resolve_middleware_definitions(backend, key),
        StringKeyKind::ContainerBinding => resolve_container_binding_definitions(backend, key),
        StringKeyKind::Asset
        | StringKeyKind::MixAsset
        | StringKeyKind::ViteAsset
        | StringKeyKind::InertiaPage => super::resolve_asset_definitions(backend, *kind, key),
        _ => Vec::new(),
    }
}

/// Resolve a container binding key to the service-provider registration that
/// bound it and to the class it resolves to.
///
/// The registration comes first, matching every other string kind: a config
/// key jumps to the config file, a morph alias to its `morphMap()` entry.  A
/// core alias the framework declares has no registration of its own, so the
/// bound class is the only answer it has.
fn resolve_container_binding_definitions(backend: &crate::Backend, key: &str) -> Vec<Location> {
    let Some(target) = backend.container_binding_target(key) else {
        return Vec::new();
    };

    let mut locations = Vec::new();
    if let Some(site) = target.site
        && let Some(parsed_uri) = crate::util::parse_url(&site.uri)
        && let Some(content) = backend.get_file_content(&site.uri)
    {
        let position = crate::text_position::offset_to_position(&content, site.offset as usize);
        locations.push(crate::definition::point_location(parsed_uri, position));
    }
    if let Some(location) = backend.class_declaration_location(&target.fqn) {
        locations.push(location);
    }
    locations
}

/// Resolve an authorization ability to every place it is declared: the
/// `Gate::define()` call that registers it, and the policy methods that
/// implement it.
///
/// A gate definition comes first — it applies to any model, so it is the
/// broadest answer — then the class method its callback names, when it names
/// one rather than being a closure, followed by each policy method, ordered by
/// policy FQN so the list is stable between requests.
fn resolve_gate_ability_definitions(backend: &crate::Backend, ability: &str) -> Vec<Location> {
    let mut locations = Vec::new();

    let definition = backend
        .laravel
        .gates
        .read()
        .definition(ability)
        .map(|target| (target.uri.clone(), target.offset, target.callback.clone()));
    if let Some((uri, offset, callback)) = definition {
        if let Some(parsed_uri) = crate::util::parse_url(&uri)
            && let Some(content) = backend.get_file_content(&uri)
        {
            let position = crate::text_position::offset_to_position(&content, offset as usize);
            locations.push(crate::definition::point_location(parsed_uri, position));
        }
        if let Some(callback) = callback
            && let Some((class, method)) = super::gates::gate_callback_method(backend, &callback)
            && let Some(location) = policy_method_location(backend, &class, &method)
        {
            locations.push(location);
        }
    }

    for (policy, method) in super::gates::policy_methods_named(backend, ability) {
        if let Some(location) = policy_method_location(backend, &policy, &method)
            && !locations
                .iter()
                .any(|l| l.uri == location.uri && l.range.start == location.range.start)
        {
            locations.push(location);
        }
    }

    locations
}

/// The [`Location`] of a policy method's name token.
///
/// `policy` is the class that *declares* the method, so its `name_offset`
/// indexes that class's own file.  A synthesized member — an `@method` tag —
/// has no offset at all, and there the policy's declaration is the closest
/// thing to a location the ability has.
fn policy_method_location(
    backend: &crate::Backend,
    policy: &crate::types::ClassInfo,
    method: &crate::types::MethodInfo,
) -> Option<Location> {
    let fqn = policy.fqn();
    let at_declaration = (method.name_offset != 0)
        .then(|| {
            let uri = backend
                .symbols
                .fqn_uri_index
                .read()
                .get(fqn.as_str())
                .cloned()?;
            let content = backend.get_file_content(&uri)?;
            let position =
                crate::text_position::offset_to_position(&content, method.name_offset as usize);
            Some(crate::definition::point_location(
                crate::util::parse_url(&uri)?,
                position,
            ))
        })
        .flatten();

    at_declaration.or_else(|| backend.class_declaration_location(&fqn))
}

/// Resolve a morph alias to its `Relation::morphMap()` registration and to the
/// model it maps to.
///
/// The registration comes first, matching every other string kind (a config key
/// jumps to the config file, a view name to the template).  The mapped model
/// follows so that go-to-definition also offers the class the alias stands for.
fn resolve_morph_alias_definitions(backend: &crate::Backend, alias: &str) -> Vec<Location> {
    let Some((fqn, uri, offset)) = backend
        .laravel
        .morph_map
        .read()
        .get(alias)
        .map(|target| (target.fqn.clone(), target.uri.clone(), target.offset))
    else {
        return Vec::new();
    };

    let mut locations = Vec::new();
    if let Some(parsed_uri) = crate::util::parse_url(&uri)
        && let Some(content) = backend.get_file_content(&uri)
    {
        let position = crate::text_position::offset_to_position(&content, offset as usize);
        locations.push(crate::definition::point_location(parsed_uri, position));
    }
    if let Some(location) = backend.class_declaration_location(&fqn) {
        locations.push(location);
    }
    locations
}

/// Resolve a middleware alias or group to where it is registered, and an
/// alias to the middleware class it runs as well.
fn resolve_middleware_definitions(backend: &crate::Backend, name: &str) -> Vec<Location> {
    let (site, class) = {
        let index = backend.laravel.middleware.read();
        match index.get(name) {
            Some(super::MiddlewareTarget::Alias(alias)) => {
                ((alias.uri.clone(), alias.offset), alias.class.clone())
            }
            Some(super::MiddlewareTarget::Group(group)) => {
                ((group.uri.clone(), group.offset), None)
            }
            None => return Vec::new(),
        }
    };

    let mut locations = Vec::new();
    let (uri, offset) = site;
    if let Some(parsed_uri) = crate::util::parse_url(&uri)
        && let Some(content) = backend.get_file_content(&uri)
    {
        let position = crate::text_position::offset_to_position(&content, offset as usize);
        locations.push(crate::definition::point_location(parsed_uri, position));
    }
    if let Some(class) = class
        && let Some(location) = backend.class_declaration_location(&class)
    {
        locations.push(location);
    }
    locations
}

/// Resolve an Artisan command name to the declaration site inside its
/// command class (the `$signature` / `$name` / `#[AsCommand]` literal).
fn resolve_command_definition(backend: &crate::Backend, name: &str) -> Option<Location> {
    let index = backend.laravel.commands.read();
    let entry = index.get(name)?;
    let uri = crate::util::parse_url(&entry.uri)?;
    let content = backend.get_file_content(&entry.uri)?;
    let position = crate::text_position::offset_to_position(&content, entry.name_offset as usize);
    Some(crate::definition::point_location(uri, position))
}

/// A queue name connects uses within the Composer application selecting it.
pub(crate) fn queue_name_usages(
    backend: &crate::Backend,
    uri: &str,
    key: &str,
    snapshot: &[(String, std::sync::Arc<crate::symbol_map::SymbolMap>)],
) -> Vec<Location> {
    let scope = backend.project_scope_for(uri);
    let visible = snapshot
        .iter()
        .filter(|(file, _)| scope.as_ref().is_none_or(|scope| scope.sees(file)));
    crate::references::find_string_key_usages(
        &crate::symbol_map::StringKeyKind::QueueName,
        key,
        backend,
        visible,
        false,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::symbol_map::{LaravelConfigResource, StringKeyKind};

    #[test]
    fn configured_resources_resolve_exact_entries_without_file_fallback() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config/cache.php");
        std::fs::create_dir_all(config.parent().unwrap()).unwrap();
        std::fs::write(
            &config,
            "<?php return ['stores' => ['redis' => ['driver' => 'redis']]];\n",
        )
        .unwrap();

        let backend = crate::Backend::new_test();
        *backend.workspace.workspace_root.write() = Some(dir.path().to_path_buf());
        let usage_uri = "file:///project/usage.php";
        let resource_kind = StringKeyKind::ConfigResource(LaravelConfigResource::CacheStore);

        let short = resolve_laravel_string_key(&backend, &resource_kind, "redis", usage_uri);
        let full = resolve_laravel_string_key(
            &backend,
            &StringKeyKind::Config,
            "cache.stores.redis",
            usage_uri,
        );
        assert_eq!(short, full);
        assert_eq!(short.len(), 1);

        assert!(
            resolve_laravel_string_key(&backend, &resource_kind, "missing", usage_uri).is_empty()
        );
        assert!(
            resolve_laravel_string_key(
                &backend,
                &StringKeyKind::Config,
                "cache.stores.missing",
                usage_uri,
            )
            .is_empty()
        );

        let generic = resolve_laravel_string_key(
            &backend,
            &StringKeyKind::Config,
            "cache.unlisted",
            usage_uri,
        );
        assert_eq!(generic.len(), 1);
        assert_eq!(
            generic[0].range.start,
            tower_lsp_server::gen_lsp_types::Position::new(0, 0)
        );
    }
}
