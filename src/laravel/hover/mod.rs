//! Hover for Laravel, Blade, and Symfony: the string keys a call names (routes,
//! config, views, translations, Artisan commands, gate abilities, container
//! bindings, morph aliases, middleware, `.env` names), Blade sections and stacks, an
//! Artisan command's own arguments and options, and the column a
//! `model-property<Model>` string names.

use tower_lsp_server::gen_lsp_types::*;

mod trans;
pub(crate) mod validation_strings;

use crate::Backend;
use crate::array_file::values::{ConfigNode, ConfigValue};
use crate::class_lookup::Fqn;
use crate::php_type::{PhpType, TypeKind};

use crate::hover::formatting::{inline_code, make_hover};

impl Backend {
    /// Where a Laravel string key resolves to, with the path shortened to
    /// start at the `dir` segment its kind is filed under.
    ///
    /// `config/app.php` reads better in a hover than the absolute path it
    /// sits at. A file outside that directory keeps its path whole rather
    /// than being cut at a segment it does not have.
    fn resolved_key_location(
        &self,
        kind: &crate::symbol_map::StringKeyKind,
        key: &str,
        uri: &str,
        dir: &str,
    ) -> Option<(Uri, String)> {
        let location = crate::definition::resolve_string_key(self, kind, key, uri)
            .into_iter()
            .next()?;
        let path = location.uri.path();
        let short_path = match path.rsplit_once(&format!("/{dir}/")) {
            Some((_, rest)) => format!("{dir}/{rest}"),
            None => path.to_string(),
        };
        Some((location.uri, short_path))
    }

    /// The label and detail of a middleware alias or group: the class an
    /// alias runs, with the parameters its `handle()` takes after the
    /// request and the next closure, or the members a group runs.
    fn middleware_hover(&self, name: &str) -> (&'static str, String) {
        enum Shown {
            Alias(Option<String>),
            Group(Vec<String>),
        }
        let (shown, uri) = {
            let index = self.laravel.middleware.read();
            match index.get(name) {
                Some(crate::laravel::virtual_members::MiddlewareTarget::Alias(alias)) => {
                    (Shown::Alias(alias.class.clone()), alias.uri.clone())
                }
                Some(crate::laravel::virtual_members::MiddlewareTarget::Group(group)) => {
                    (Shown::Group(group.members.clone()), group.uri.clone())
                }
                None => return ("Middleware", "Not a registered alias or group".to_string()),
            }
        };

        let mut parts = Vec::new();
        let label = match shown {
            Shown::Alias(class) => {
                if let Some(class) = class {
                    parts.push(format!("Runs `{class}`"));
                    if let Some(info) = self.find_or_load_class(&class)
                        && let Some(handle) = info.get_method("handle")
                        && handle.parameters.len() > 2
                    {
                        parts.push(format!(
                            "Parameters: `{}`",
                            crate::hover::formatting::format_native_params(&handle.parameters[2..])
                        ));
                    }
                }
                "Middleware"
            }
            Shown::Group(members) => {
                if !members.is_empty() {
                    let list: Vec<String> = members
                        .iter()
                        .map(|member| format!("- `{member}`"))
                        .collect();
                    parts.push(list.join("\n"));
                }
                "Middleware group"
            }
        };
        let registered = self
            .workspace_relative_path(&uri)
            .unwrap_or_else(|| uri.rsplit('/').next().unwrap_or(&uri).to_string());
        parts.push(format!("Registered in `{registered}`"));
        (label, parts.join("\n\n"))
    }

    /// The label and detail of the hover on a Laravel or Blade string key
    /// (a route's config key, view, translation, Artisan command, gate
    /// ability, container binding, morph alias, middleware, …), or `None`
    /// for a key of another kind.
    pub(crate) fn laravel_string_key_hover(
        &self,
        kind: &crate::symbol_map::StringKeyKind,
        key: &str,
        uri: &str,
    ) -> Option<(&'static str, String)> {
        use crate::symbol_map::StringKeyKind;

        Some(match kind {
            StringKeyKind::Section => ("Section", self.blade_block_detail(uri, kind, key)),
            StringKeyKind::Stack => ("Stack", self.blade_block_detail(uri, kind, key)),
            StringKeyKind::Config => {
                let location = match self.resolved_key_location(kind, key, uri, "config") {
                    Some((_, short_path)) => format!("Defined in `{short_path}`"),
                    None => "Config key".to_string(),
                };
                let detail = match self.with_config_node(key, |node| self.config_value_detail(node))
                {
                    Some(Some(value)) => format!("{value}\n\n{location}"),
                    _ => location,
                };
                ("Config", detail)
            }
            StringKeyKind::ConfigResource(resource) => {
                let descriptor = crate::laravel::symbol_map::resources::descriptor(*resource);
                let locations = crate::definition::resolve_string_key(self, kind, key, uri);
                let detail = locations
                    .first()
                    .and_then(|location| self.workspace_relative_path(location.uri.as_str()))
                    .map_or_else(
                        || format!("Laravel {}", descriptor.label),
                        |path| format!("Defined in `{path}`"),
                    );
                (descriptor.hover_label, detail)
            }
            StringKeyKind::Asset
            | StringKeyKind::MixAsset
            | StringKeyKind::ViteAsset
            | StringKeyKind::InertiaPage => {
                let (label, missing) = match kind {
                    StringKeyKind::Asset => ("Asset", "Not found under `public/`"),
                    StringKeyKind::MixAsset => ("Mix asset", "Not in `public/mix-manifest.json`"),
                    StringKeyKind::ViteAsset => ("Vite asset", "Not found in the project"),
                    _ => ("Inertia page", "Not found in the page directories"),
                };
                let detail = self
                    .asset_file(*kind, key)
                    .and_then(|file| self.workspace_relative_path(&crate::util::path_to_uri(&file)))
                    .map_or_else(|| missing.to_string(), |path| format!("`{path}`"));
                (label, detail)
            }
            StringKeyKind::LivewireComponent => {
                use crate::blade::discovery::LivewireTarget;
                let detail = match self.livewire_component_target(key) {
                    Some(LivewireTarget::Class(fqn)) => {
                        format!("`\\{}`", fqn.trim_start_matches('\\'))
                    }
                    Some(LivewireTarget::File(path)) => self
                        .workspace_relative_path(&crate::util::path_to_uri(&path))
                        .map_or_else(|| path.display().to_string(), |path| format!("`{path}`")),
                    None => "Livewire component".to_string(),
                };
                ("Livewire component", detail)
            }
            StringKeyKind::Trans => ("Trans", self.translation_hover_detail(key)),
            StringKeyKind::Command => {
                let index = self.laravel.commands.read();
                let detail = if let Some(entry) = index.get(key) {
                    let mut parts = Vec::new();
                    if let Some(fqn) = &entry.fqn {
                        parts.push(format!("Defined by `{}`", fqn));
                    }
                    let sig = &entry.signature;
                    if !sig.arguments.is_empty() {
                        let args: Vec<String> =
                            sig.arguments.iter().map(|a| a.name.clone()).collect();
                        parts.push(format!("Arguments: `{}`", args.join("`, `")));
                    }
                    if !sig.options.is_empty() {
                        let opts: Vec<String> = sig
                            .options
                            .iter()
                            .map(|o| format!("--{}", o.name))
                            .collect();
                        parts.push(format!("Options: `{}`", opts.join("`, `")));
                    }
                    if parts.is_empty() {
                        "Artisan command".to_string()
                    } else {
                        parts.join("\n\n")
                    }
                } else {
                    "Artisan command".to_string()
                };
                ("Command", detail)
            }
            StringKeyKind::MorphAlias => {
                let index = self.laravel.morph_map.read();
                let detail = match index.get(key) {
                    Some(target) => {
                        let mut detail = format!("Maps to `{}`", target.fqn);
                        if let Some(rel) = self.workspace_relative_path(&target.uri) {
                            detail.push_str(&format!("\n\nRegistered in `{}`", rel));
                        }
                        detail
                    }
                    None if index.is_enforced() => "Not registered in the morph map".to_string(),
                    None => "Morph alias".to_string(),
                };
                ("Morph type", detail)
            }
            StringKeyKind::GateAbility => ("Ability", self.gate_ability_detail(key)),
            StringKeyKind::Middleware => self.middleware_hover(key),
            StringKeyKind::RateLimiter => {
                let detail = self
                    .cached_rate_limiters()
                    .location(key)
                    .and_then(|location| self.workspace_relative_path(location.uri.as_str()))
                    .map_or_else(
                        || "Rate limiter".to_string(),
                        |path| format!("Registered in `{path}`"),
                    );
                ("Rate limiter", detail)
            }
            StringKeyKind::ContainerBinding => {
                let detail = match self.container_binding_target(key) {
                    Some(target) => {
                        let mut detail = format!("Resolves to `{}`", target.fqn);
                        if let Some(rel) = target
                            .site
                            .and_then(|site| self.workspace_relative_path(&site.uri))
                        {
                            detail.push_str(&format!("\n\nRegistered in `{}`", rel));
                        }
                        detail
                    }
                    None => "Container binding".to_string(),
                };
                ("Container", detail)
            }
            _ => return None,
        })
    }

    /// What a config key holds, for its hover: the value as written, or for
    /// an `env()` read, the variable with its default and what `.env` sets
    /// it to.  `None` when the value is not one that can be read statically.
    fn config_value_detail(&self, node: &ConfigNode) -> Option<String> {
        let value = match node {
            ConfigNode::Array(entries) => {
                return Some(count_phrase("An array", entries.len(), "key", "keys"));
            }
            ConfigNode::List(items) => {
                return Some(count_phrase("A list", items.len(), "item", "items"));
            }
            ConfigNode::Leaf(value) => value,
        };
        let ConfigValue::Env {
            name: Some(name),
            default,
        } = value
        else {
            return describe_config_value(value).map(|value| format!("Value: {value}"));
        };
        let mut detail = format!("Environment variable {}", inline_code(name));
        if let Some(default) = default.as_deref().and_then(describe_config_value) {
            detail.push_str(&format!(", defaulting to {default}"));
        }
        if let Some(decl) = crate::dotenv::env_declaration(self, name) {
            let set_to = if crate::dotenv::env_name_is_sensitive(name) {
                "its value is hidden".to_string()
            } else if decl.value.is_empty() {
                "it is set to an empty value".to_string()
            } else {
                format!("it is set to {}", inline_code(&decl.value))
            };
            detail.push_str(&format!("\n\nIn `{}`, {set_to}", decl.file));
        }
        Some(detail)
    }

    /// Describe where the other half of a Blade section or stack name is:
    /// what renders the name a template fills, or what fills the name a
    /// layout renders.
    fn blade_block_detail(
        &self,
        uri: &str,
        kind: &crate::symbol_map::StringKeyKind,
        name: &str,
    ) -> String {
        use crate::blade::blocks::{BlockKind, BlockRole};
        use crate::symbol_map::StringKeyKind;

        let kind = match kind {
            StringKeyKind::Stack => BlockKind::Stack,
            _ => BlockKind::Section,
        };
        let (role, locations) = self.blade_block_pairing(uri, kind, name);
        let Some(first) = locations.first() else {
            return match role {
                BlockRole::Declare => "Nothing found that fills it".to_string(),
                BlockRole::Fill | BlockRole::Check => "Nothing found that renders it".to_string(),
            };
        };
        let path = self
            .workspace_relative_path(first.uri.as_str())
            .unwrap_or_else(|| first.uri.path().to_string());
        let opening = match role {
            BlockRole::Declare => "Filled by",
            BlockRole::Fill | BlockRole::Check => "Rendered by",
        };
        match locations.len() {
            1 => format!("{opening} `{path}`"),
            more => format!("{opening} `{path}` and {} more", more - 1),
        }
    }

    /// Describe where an authorization ability comes from: the
    /// `Gate::define()` call that registers it (with the callback's
    /// parameters) and every policy method that implements it.
    pub(crate) fn gate_ability_detail(&self, ability: &str) -> String {
        let mut parts = Vec::new();

        let definition = self.laravel.gates.read().definition(ability).map(|target| {
            (
                target.uri.clone(),
                target.signature.clone(),
                target.callback.clone(),
            )
        });
        if let Some((uri, signature, callback)) = definition {
            let mut line = match self.workspace_relative_path(&uri) {
                Some(rel) => format!("Defined by `Gate::define()` in `{rel}`"),
                None => "Defined by `Gate::define()`".to_string(),
            };
            if let Some(signature) = signature {
                line.push_str(&format!("\n\n```php\nfn ({signature})\n```"));
            }
            if let Some(callback) = callback {
                let handler =
                    crate::laravel::virtual_members::gates::gate_callback_method(self, &callback)
                        .map(|(class, method)| policy_method_signature(&class, &method))
                        .unwrap_or_else(|| format!("{}::{}", callback.class_fqn, callback.method));
                line.push_str(&format!("\n\nHandled by `{handler}`"));
            }
            parts.push(line);
        }

        let policies = crate::laravel::virtual_members::gates::policy_methods_named(self, ability);
        if !policies.is_empty() {
            let mut lines = vec!["Policy methods:".to_string()];
            for (policy, method) in policies {
                lines.push(format!("- `{}`", policy_method_signature(&policy, &method)));
            }
            parts.push(lines.join("\n"));
        }

        if parts.is_empty() {
            "Authorization ability".to_string()
        } else {
            parts.join("\n\n")
        }
    }

    /// Try hover for a string literal inside a `model-property<Model>`
    /// parameter context.  Shows the same property info as hovering
    /// over `$model->property`.
    pub(crate) fn try_model_property_hover(
        &self,
        uri: &str,
        content: &str,
        position: Position,
    ) -> Option<Hover> {
        let cursor_offset = crate::text_position::position_to_offset(content, position);
        let symbol_map = self.symbol_map_for(uri)?;
        let call = symbol_map.find_enclosing_call_site(cursor_offset)?;

        // The string literal the cursor is on, written as an argument of
        // that call itself.
        let (string_start, full_string) =
            crate::parser::with_parsed_program(content, "model_property_hover", |program, _| {
                crate::parser::innermost_node_at(
                    mago_syntax::cst::Node::Program(program),
                    cursor_offset,
                    |node| match node {
                        mago_syntax::cst::Node::LiteralString(string) => Some((
                            mago_span::HasSpan::span(string).start.offset,
                            crate::atom::literal_bytes_to_str(string.value?)?.to_string(),
                        )),
                        _ => None,
                    },
                )
            })?;
        if full_string.is_empty() {
            return None;
        }
        let arg_index = call
            .comma_offsets
            .iter()
            .filter(|&&comma| comma < string_start)
            .count();

        let ctx = self.file_context_at(uri, cursor_offset);
        let resolved =
            self.resolve_callable_target(call.call_expression, content, position, &ctx)?;
        let named = call
            .named_arg_indices
            .iter()
            .position(|&index| index as usize == arg_index)
            .and_then(|k| call.named_arg_names.get(k));
        // A positional argument is the literal itself; a named one starts at
        // its name, which the literal follows.
        if named.is_none() && call.arg_offsets.get(arg_index) != Some(&string_start) {
            return None;
        }
        let param = match named {
            Some(name) => resolved
                .parameters
                .iter()
                .find(|p| p.name.strip_prefix('$').unwrap_or(&p.name) == name)?,
            None => resolved.parameters.get(arg_index)?,
        };
        let param_type = param.type_hint.as_ref()?;

        let model_name = extract_model_name_from_model_property_type(param_type)?;

        let class_loader = self.resolved_class_loader(&ctx);

        let model_class = class_loader(Fqn::new(&model_name))?;
        let resolved_model = crate::virtual_members::resolve_class_fully_cached(
            &model_class,
            &class_loader,
            &self.resolved_class_cache,
        );

        let property = resolved_model
            .properties
            .iter()
            .find(|p| *p.name == full_string)?;

        Some(self.hover_for_property(property, &resolved_model, &class_loader))
    }
}

/// `App\Policies\PostPolicy::update(User $user, Post $post)`.
fn policy_method_signature(
    class: &crate::types::ClassInfo,
    method: &crate::types::MethodInfo,
) -> String {
    let parameters: Vec<String> = method
        .parameters
        .iter()
        .map(|param| match &param.type_hint {
            Some(ty) => format!("{} {}", ty, param.name),
            None => param.name.to_string(),
        })
        .collect();
    format!(
        "{}::{}({})",
        class.fqn(),
        method.name,
        parameters.join(", ")
    )
}

/// "An array of 3 keys", with the noun agreeing with the count.
fn count_phrase(container: &str, count: usize, one: &str, many: &str) -> String {
    let noun = if count == 1 { one } else { many };
    format!("{container} of {count} {noun}")
}

/// A config value as an inline phrase: a literal as PHP spells it, a
/// `::class` as the class, and a ternary as its arms.  `None` when any part
/// of it is not statically known.
fn describe_config_value(value: &ConfigValue) -> Option<String> {
    Some(match value {
        ConfigValue::Str(text) => inline_code(&format!(
            "'{}'",
            text.replace('\\', "\\\\").replace('\'', "\\'")
        )),
        ConfigValue::Int(text) | ConfigValue::Float(text) => inline_code(text),
        ConfigValue::Bool(true) => "`true`".to_string(),
        ConfigValue::Bool(false) => "`false`".to_string(),
        ConfigValue::Null => "`null`".to_string(),
        ConfigValue::ClassString(name) => inline_code(&format!("{name}::class")),
        ConfigValue::OneOf(arms) => {
            let arms = arms
                .iter()
                .map(describe_config_value)
                .collect::<Option<Vec<_>>>()?;
            match arms.split_last() {
                Some((last, rest)) if !rest.is_empty() => {
                    format!("one of {} or {last}", rest.join(", "))
                }
                _ => return None,
            }
        }
        ConfigValue::Env {
            name: Some(name),
            default,
        } => {
            let mut phrase = format!("the {} environment variable", inline_code(name));
            if let Some(default) = default.as_deref().and_then(describe_config_value) {
                phrase.push_str(&format!(" (default {default})"));
            }
            phrase
        }
        ConfigValue::Env { name: None, .. } | ConfigValue::Dynamic => return None,
    })
}

/// Hover for `$this->argument('user')` / `$this->option('queue')`: resolve
/// the parameter against the enclosing command's parsed `$signature` and show
/// its description and shape.
pub(crate) fn hover_command_own_param(
    content: &str,
    offset: usize,
    name: &str,
    is_option: bool,
) -> Option<Hover> {
    let signature = crate::laravel::virtual_members::command_signature_at_offset(content, offset)?;
    let param = if is_option {
        signature.option(name)
    } else {
        signature.argument(name)
    }?;

    let kind = if is_option { "Option" } else { "Argument" };
    let display = if is_option {
        format!("--{}", param.name)
    } else {
        param.name.clone()
    };

    let mut lines = vec![format!("**{} `{}`**", kind, display)];
    if let Some(desc) = &param.description {
        lines.push(desc.clone());
    }
    let mut traits: Vec<String> = Vec::new();
    if param.is_array {
        traits.push("array".to_string());
    }
    if !is_option && param.optional {
        traits.push("optional".to_string());
    }
    if is_option && param.takes_value {
        traits.push("takes a value".to_string());
    }
    if let Some(shortcut) = &param.shortcut {
        traits.push(format!("shortcut -{}", shortcut));
    }
    if let Some(default) = &param.default {
        traits.push(format!("default `{}`", default));
    }
    if !traits.is_empty() {
        lines.push(format!("_{}_", traits.join(", ")));
    }

    Some(make_hover(lines.join("\n\n")))
}

/// Extract a model name from a `model-property<Model>` type, including
/// when nested inside array/list generic arguments.
fn extract_model_name_from_model_property_type(ty: &PhpType) -> Option<String> {
    if let TypeKind::Generic(g) = ty.kind()
        && g.name.eq_ignore_ascii_case("model-property")
        && g.args.len() == 1
    {
        return g.args[0].base_name().map(|s| s.to_string());
    }
    if let TypeKind::Generic(g) = ty.kind()
        && (crate::php_type::is_array_like_name(&g.name) || g.name.eq_ignore_ascii_case("list"))
    {
        for arg in &g.args {
            if let TypeKind::Generic(inner) = arg.kind()
                && inner.name.eq_ignore_ascii_case("model-property")
                && inner.args.len() == 1
            {
                return inner.args[0].base_name().map(|s| s.to_string());
            }
        }
    }
    None
}
