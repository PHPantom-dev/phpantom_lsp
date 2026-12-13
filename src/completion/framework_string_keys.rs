//! The names a framework reads from a string, completed where the string
//! is being typed: a service ID, container parameter, route name,
//! translation key, template, event or bus, a Drupal hook, permission,
//! plugin or configuration name, a Yii route argument or message, a
//! Magento name.
//!
//! In PHP the cursor's call is read from the raw buffer, which is mid-edit
//! and usually does not parse, and is judged by the same predicates the
//! symbol map uses (`receiver_method`, the configurator functions,
//! and the attributes), so completion and navigation agree on which strings
//! name what.  A method call's receiver is resolved by the type engine, as
//! the symbol map's is.
//!
//! What only Symfony reads (a form field, a form option, a serializer group,
//! an `%env()%` placeholder, and the names in its YAML and XML
//! configuration) is completed by its facade (see
//! [`crate::symfony::completion`]), and a Twig template's names by Twig's.

#[cfg(feature = "symfony")]
use tower_lsp_server::gen_lsp_types::CompletionItemKind;
use tower_lsp_server::gen_lsp_types::{CompletionResponse, Position};

use crate::Backend;
use crate::completion::source::code_context::CodeContext;
use crate::completion::source::string_call::detect_string_call_context;
use crate::completion::string_keys::{
    ArgumentSlot, attribute_class_start, scalar_argument_at, string_key_item_kind,
    string_key_response,
};
use crate::symbol_map::StringKeyKind;
use crate::symbol_map::extraction::receiver_method;
use crate::text_position::position_to_offset;
use crate::types::{AccessKind, FileContext};

impl Backend {
    /// Complete the service ID, parameter, route name, translation key or
    /// domain, or template a PHP string literal is being typed as.
    pub(crate) fn try_framework_string_key_completion(
        &self,
        uri: &str,
        content: &str,
        position: Position,
        code: &CodeContext<'_>,
        ctx: &FileContext,
    ) -> Option<CompletionResponse> {
        let cursor = position_to_offset(content, position) as usize;
        let (quote, _) = code.open_string?;
        let literal_start = quote + 1;
        let literal = content.get(literal_start..cursor)?;

        if let Some(response) =
            self.symfony_php_string_completion(uri, content, literal_start, position, code, ctx)
        {
            return Some(response);
        }

        let mut receiver_type = None;
        let (kind, prefix_start) = self
            .call_key(content, cursor, code, ctx, &mut receiver_type)
            .map(|kind| (kind, literal_start))
            .or_else(|| {
                attribute_key(
                    content,
                    code,
                    literal,
                    literal_start,
                    ctx,
                    self.is_symfony_project(),
                )
            })
            .filter(|(kind, _)| self.string_key_kind_enabled(*kind))?;
        // A config object's `get()`: its keys come from the name its type,
        // resolved once above, carries.
        if kind == StringKeyKind::DrupalConfigKey {
            let names = self.drupal_config_names_of(
                receiver_type.as_ref()?,
                false,
                self.file_loaders(ctx).resolved_class_loader(),
            );
            return self.drupal_config_key_response(&names, content, prefix_start, position);
        }
        // A field name: one of the fields of the entity types the
        // receiver's type may hold.
        if kind == StringKeyKind::DrupalFieldName {
            let names = self.drupal_receiver_field_names(
                receiver_type.as_ref()?,
                self.file_loaders(ctx).resolved_class_loader(),
            );
            return self.string_key_names_response(
                kind,
                names,
                content,
                prefix_start,
                cursor,
                position,
            );
        }
        // A column of the table the resource model's `_init()` names first.
        if kind == StringKeyKind::MagentoTableColumn {
            return self.magento_column_completion(content, prefix_start, cursor, position);
        }
        // A plugin ID: the manager's, which the receiver's type is, or the
        // one the call always looks it up in.
        if kind == StringKeyKind::DrupalPlugin {
            let call = detect_string_call_context(content, cursor, code)?;
            let manager = if call.is_static {
                let class = ctx.resolve_name_at(call.subject.as_deref()?, cursor as u32);
                crate::atom::atom(crate::drupal::plugins::static_call_manager(
                    &class,
                    &call.method_name,
                )?)
            } else if call.method_name.eq_ignore_ascii_case("addConstraint") {
                crate::atom::atom(crate::drupal::plugins::CONSTRAINTS)
            } else {
                self.drupal_plugin_manager_of(
                    &receiver_type.as_ref()?.top_level_class_names(),
                    self.file_loaders(ctx).resolved_class_loader(),
                )?
            };
            return self.string_key_names_response(
                kind,
                self.drupal_plugin_ids(&manager),
                content,
                prefix_start,
                cursor,
                position,
            );
        }
        if kind == StringKeyKind::YiiRouteArgument {
            let arguments = handler_at(ctx, literal_start as u32)
                .and_then(|handler| self.yii_handler_arguments(&handler))
                .unwrap_or_default();
            return self.string_key_names_response(
                kind,
                arguments,
                content,
                prefix_start,
                cursor,
                position,
            );
        }
        if kind == StringKeyKind::DrupalHook {
            // An alter call names its hook without the `_alter`.
            let alter = detect_string_call_context(content, cursor, code)
                .and_then(|call| crate::drupal::hook_invocation(&call.method_name, call.arg_index))
                .is_some_and(|(_, alter)| alter);
            let hooks = self
                .drupal_documented_hooks()
                .into_iter()
                .filter_map(|hook| {
                    if alter {
                        hook.strip_suffix("_alter").map(str::to_string)
                    } else {
                        Some(hook)
                    }
                })
                .collect();
            return self.string_key_names_response(
                kind,
                hooks,
                content,
                prefix_start,
                cursor,
                position,
            );
        }
        if kind == StringKeyKind::SymfonyTranslation {
            let messages = self.symfony_translation_messages_at(uri, content, literal_start);
            return self.string_key_names_response(
                kind,
                messages,
                content,
                prefix_start,
                cursor,
                position,
            );
        }
        if kind == StringKeyKind::YiiTranslation {
            let category = self.yii_translation_category_at(uri, content, literal_start);
            let ids = self.yii_message_ids(category.as_deref());
            return self.string_key_names_response(
                kind,
                ids,
                content,
                prefix_start,
                cursor,
                position,
            );
        }
        self.declared_key_response(uri, kind, content, prefix_start, cursor, position)
    }

    /// The category the message ID whose string starts at `literal_start`
    /// is looked up in, as the file's symbol map recorded it, or the
    /// translator's default when the map has no record of the string.
    fn yii_translation_category_at(
        &self,
        uri: &str,
        content: &str,
        literal_start: usize,
    ) -> Option<String> {
        let start = literal_start as u32;
        let map = self
            .symbol_map_for(uri)
            .filter(|map| map.matches_source(content))?;
        let site = map.typed_receiver_sites.iter().find(|site| {
            site.start == start && site.receiver == crate::symbol_map::ReceiverClass::YiiTranslator
        })?;
        crate::yii::translations::split_message_key(&site.key)
            .0
            .map(str::to_string)
    }

    /// What a string passed straight to a method or function call names:
    /// a container lookup, a configurator call, or a translation on a
    /// receiver the type engine confirms, a configurator function, `t()`,
    /// or a `TranslatableMessage`.
    fn call_key(
        &self,
        content: &str,
        cursor: usize,
        code: &CodeContext<'_>,
        ctx: &FileContext,
        receiver_type: &mut Option<crate::php_type::PhpType>,
    ) -> Option<StringKeyKind> {
        // A name is the argument itself, not an element of an array one.
        if !matches!(code.last_code_byte(), Some(b'(' | b',')) {
            return None;
        }
        let call = detect_string_call_context(content, cursor, code)?;
        let Some(subject) = call.subject.as_deref() else {
            let paren = code.enclosing_paren()?;
            let written = trailing_name(&content[..paren.code_before]);
            let offset = (paren.code_before - written.len()) as u32;
            if !is_instantiation(&content[..offset as usize]) {
                let function = resolve_function_name(ctx, written, offset);
                return crate::symfony::function_argument_key(&function, call.arg_index);
            }
            let class = ctx.resolve_name_at(written, offset);
            if let Some(kind) = crate::symfony::instantiation_argument_key(&class, call.arg_index) {
                return Some(kind);
            }
            if call.arg_index == 0 && crate::drupal::is_url_class(&class) {
                return Some(StringKeyKind::DrupalRoute);
            }
            if call.arg_index == 0 && crate::drupal::is_config_target_class(&class) {
                return Some(StringKeyKind::DrupalConfigName);
            }
            return None;
        };
        if call.is_static {
            // `\Drupal::service('|')`, `\Drupal::hasService('|')`,
            // `\Drupal::entityQuery('|')`, `Url::fromRoute('|')`, and
            // `Link::createFromRoute('', '|')`.
            let class = ctx.resolve_name_at(subject, cursor as u32);
            if call.arg_index == 0 && self.is_drupal_project() {
                if crate::drupal::is_service_lookup(&class, &call.method_name) {
                    return Some(StringKeyKind::ServiceId);
                }
                if crate::drupal::is_entity_query(&class, &call.method_name) {
                    return Some(StringKeyKind::DrupalEntityType);
                }
                if crate::drupal::is_config_lookup(&class, &call.method_name) {
                    return Some(StringKeyKind::DrupalConfigName);
                }
                if crate::drupal::plugins::static_call_manager(&class, &call.method_name).is_some()
                {
                    return Some(StringKeyKind::DrupalPlugin);
                }
            }
            return (crate::drupal::static_route_argument(&class, &call.method_name)
                == Some(call.arg_index))
            .then_some(StringKeyKind::DrupalRoute);
        }
        if self.is_drupal_project()
            && let Some((receiver, _)) =
                crate::drupal::hook_invocation(&call.method_name, call.arg_index)
        {
            return self.receiver_key_for(
                subject,
                (receiver, &call.method_name, call.arg_index),
                content,
                cursor,
                ctx,
            );
        }
        // A fieldable entity's `get()` and `set()` are a container lookup's
        // and a configurator's too, and its `hasField()` is no one else's.
        let field_names = call.arg_index == 0
            && self.is_drupal_project()
            && crate::drupal::fields::field_name_call(&call.method_name).is_some();
        let receivers: Vec<crate::symbol_map::ReceiverClass> =
            receiver_method(&call.method_name, call.arg_index)
                .map(|(receiver, _)| receiver)
                .into_iter()
                .chain(field_names.then_some(crate::symbol_map::ReceiverClass::FieldableEntity))
                .collect();
        // The receiver's type is kept for what it carries besides its
        // class: a config object's name, or the entity types a fieldable
        // entity may be.
        let (kind, ty) = self.receivers_key_and_type(
            subject,
            (&receivers, &call.method_name, call.arg_index),
            content,
            cursor,
            ctx,
        )?;
        *receiver_type = Some(ty);
        Some(kind)
    }

    /// What the argument `index` of a call of `method` on `subject`, written
    /// at `cursor`, names, by the receiver the type engine resolves it to.
    #[cfg(any(feature = "drupal", feature = "yii"))]
    pub(crate) fn receiver_call_key(
        &self,
        subject: &str,
        method: &str,
        index: usize,
        content: &str,
        cursor: usize,
        ctx: &FileContext,
    ) -> Option<StringKeyKind> {
        let (receiver, _) = receiver_method(method, index)?;
        self.receiver_key_for(subject, (receiver, method, index), content, cursor, ctx)
    }

    /// What the argument `index` of a call of `method` on `subject` names
    /// when the type engine confirms the subject is a `receiver`.
    pub(crate) fn receiver_key_for(
        &self,
        subject: &str,
        (receiver, method, index): (crate::symbol_map::ReceiverClass, &str, usize),
        content: &str,
        cursor: usize,
        ctx: &FileContext,
    ) -> Option<StringKeyKind> {
        self.receiver_key_and_type(subject, (receiver, method, index), content, cursor, ctx)
            .map(|(kind, _)| kind)
    }

    /// [`Self::receiver_key_for`], with the type the receiver resolved to.
    fn receiver_key_and_type(
        &self,
        subject: &str,
        (receiver, method, index): (crate::symbol_map::ReceiverClass, &str, usize),
        content: &str,
        cursor: usize,
        ctx: &FileContext,
    ) -> Option<(StringKeyKind, crate::php_type::PhpType)> {
        self.receivers_key_and_type(subject, (&[receiver], method, index), content, cursor, ctx)
    }

    /// [`Self::receiver_key_and_type`] for a call several receivers may
    /// take, the first that the subject is confirmed to be, resolving the
    /// subject once for all of them.
    fn receivers_key_and_type(
        &self,
        subject: &str,
        (receivers, method, index): (&[crate::symbol_map::ReceiverClass], &str, usize),
        content: &str,
        cursor: usize,
        ctx: &FileContext,
    ) -> Option<(StringKeyKind, crate::php_type::PhpType)> {
        // Resolving the receiver is the costly part, and is wasted on a
        // call whose every kind of key the project does not read.
        let receivers: Vec<_> = receivers
            .iter()
            .copied()
            .filter(|receiver| receiver.names_any(|kind| self.string_key_kind_enabled(kind)))
            .collect();
        if receivers.is_empty() {
            return None;
        }
        let loaders = self.file_loaders(ctx);
        let class_loader = loaders.resolved_class_loader();
        let rctx = loaders.resolution_ctx_at(content, cursor as u32);
        crate::type_engine::resolver::resolve_target_classes(subject, AccessKind::Arrow, &rctx)
            .into_iter()
            .find_map(|resolved| {
                let class = resolved.class_info?;
                let ty = crate::php_type::PhpType::named(class.fqn());
                receivers
                    .iter()
                    .find_map(|receiver| {
                        self.typed_receiver_key_kind(&ty, method, index, *receiver, class_loader)
                    })
                    .map(|kind| (kind, resolved.type_string))
            })
    }

    pub(crate) fn declared_key_response(
        &self,
        uri: &str,
        kind: StringKeyKind,
        content: &str,
        prefix_start: usize,
        cursor: usize,
        position: Position,
    ) -> Option<CompletionResponse> {
        let names = if kind == StringKeyKind::Env {
            crate::dotenv::enumerate_env_keys(self)
        } else {
            self.declared_names_except(kind, Some((uri, prefix_start as u32)))
        };
        self.string_key_names_response(kind, names, content, prefix_start, cursor, position)
    }

    /// The completion response offering those of `names` that start with
    /// what is typed between `prefix_start` and `cursor`.
    pub(crate) fn string_key_names_response(
        &self,
        kind: StringKeyKind,
        names: Vec<String>,
        content: &str,
        prefix_start: usize,
        cursor: usize,
        position: Position,
    ) -> Option<CompletionResponse> {
        let prefix = content.get(prefix_start..cursor)?.as_bytes();
        let names: Vec<String> = names
            .into_iter()
            .filter(|name| {
                name.as_bytes()
                    .get(..prefix.len())
                    .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
            })
            .collect();
        string_key_response(
            names,
            string_key_item_kind(&kind),
            content,
            prefix_start,
            position,
        )
    }

    /// Complete a name in a resource document: a route name, translation
    /// key, template name, block name, filter, or function in a Twig
    /// template, a name in a Drupal declaration file, or a service
    /// reference, parameter placeholder, or other name in Symfony's
    /// configuration.
    pub(crate) fn try_resource_completion(
        &self,
        uri: &str,
        content: &str,
        position: Position,
    ) -> Option<CompletionResponse> {
        let cursor = position_to_offset(content, position) as usize;
        if self.is_twig_template_uri(uri) {
            return self.twig_template_completion(uri, content, cursor, position);
        }
        if !self.is_drupal_declaration_file(uri) {
            return self.symfony_resource_completion(uri, content, cursor, position);
        }
        let (kind, prefix_start) =
            match self.drupal_declaration_completion(uri, content, cursor, position)? {
                Ok(response) => return Some(response),
                Err(key) => key,
            };
        self.declared_key_response(uri, kind, content, prefix_start, cursor, position)
    }

    #[cfg(feature = "symfony")]
    /// The public instance methods of `classes` whose name starts with
    /// what is written between `start` and `cursor`.
    pub(crate) fn public_method_response(
        &self,
        classes: &[crate::atom::Atom],
        content: &str,
        start: usize,
        cursor: usize,
        position: Position,
        offered: OfferedMethods,
    ) -> Option<CompletionResponse> {
        let loader = self.resolved_class_loader_with(&[]);
        let classes: Vec<_> = classes
            .iter()
            .filter_map(|class| loader(crate::class_lookup::Fqn::new(class)))
            .collect();
        let names =
            self.public_method_names(&classes, &loader, content.get(start..cursor)?, offered);
        string_key_response(names, CompletionItemKind::Method, content, start, position)
    }

    #[cfg(feature = "symfony")]
    /// The names of the public methods of `classes` that start with
    /// `prefix`, ignoring case, leaving out magic methods.
    pub(crate) fn public_method_names(
        &self,
        classes: &[std::sync::Arc<crate::types::ClassInfo>],
        loader: &crate::class_lookup::ResolvedClassLoader<'_>,
        prefix: &str,
        offered: OfferedMethods,
    ) -> Vec<String> {
        let prefix = prefix.as_bytes();
        let mut names: Vec<String> = Vec::new();
        for class in classes {
            let class = crate::virtual_members::resolve_class_fully_cached(
                class,
                loader,
                &self.resolved_class_cache,
            );
            for method in &class.methods {
                let kept = match offered {
                    OfferedMethods::Instance => !method.is_static,
                    OfferedMethods::Any => true,
                    OfferedMethods::Static => method.is_static,
                };
                if kept
                    && method.visibility == crate::types::Visibility::Public
                    && !method.name.starts_with("__")
                    && method
                        .name
                        .as_bytes()
                        .get(..prefix.len())
                        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
                    && !names.iter().any(|name| name == method.name.as_str())
                {
                    names.push(method.name.to_string());
                }
            }
        }
        names
    }
}

#[cfg(feature = "symfony")]
/// Which of a class's public methods [`Backend::public_method_names`]
/// offers.
#[derive(Clone, Copy)]
pub(crate) enum OfferedMethods {
    Instance,
    Static,
    #[cfg_attr(
        not(feature = "drupal"),
        allow(dead_code, reason = "only Drupal support records one")
    )]
    Any,
}

/// What a string an attribute is given names, and where the name in it
/// starts: a Symfony attribute's (see
/// [`crate::symfony::attribute_argument_key`]), a Yii route argument's
/// `name:`, a Drupal `#[Hook]`'s hook, and an entity type's
/// `admin_permission:`.
fn attribute_key(
    content: &str,
    code: &CodeContext<'_>,
    literal: &str,
    literal_start: usize,
    ctx: &FileContext,
    is_symfony: bool,
) -> Option<(StringKeyKind, usize)> {
    let (callable, slot) = scalar_argument_at(content, code)?;
    let name_start = callable.len() - trailing_name(callable).len();
    let class_start = attribute_class_start(callable, name_start)?;
    let written = &callable[class_start..];
    let attribute = ctx.resolve_name_at(written, class_start as u32);
    if let Some(key) =
        crate::symfony::attribute_argument_key(&attribute, slot, literal, literal_start, is_symfony)
    {
        return key;
    }
    if crate::yii::routes::is_route_argument_attribute(&attribute) {
        return matches!(
            slot,
            ArgumentSlot::Named("name") | ArgumentSlot::Positional(0)
        )
        .then_some((StringKeyKind::YiiRouteArgument, literal_start));
    }
    if attribute.trim_start_matches('\\') == "Drupal\\Core\\Hook\\Attribute\\Hook" {
        return matches!(
            slot,
            ArgumentSlot::Named("hook") | ArgumentSlot::Positional(0)
        )
        .then_some((StringKeyKind::DrupalHook, literal_start));
    }
    if matches!(slot, ArgumentSlot::Named("admin_permission"))
        && crate::drupal::is_entity_type_attribute(&attribute)
    {
        return Some((StringKeyKind::DrupalPermission, literal_start));
    }
    None
}

/// The handler whose declaration `offset` is in, as a route argument's key
/// names it: the innermost class around it, and the last of its methods
/// whose name comes before it.
fn handler_at(ctx: &FileContext, offset: u32) -> Option<String> {
    let class = ctx
        .classes
        .iter()
        .filter(|class| class.start_offset <= offset && offset < class.end_offset)
        .min_by_key(|class| class.end_offset - class.start_offset)?;
    let method = class
        .methods
        .iter()
        .filter(|method| method.name_offset != 0 && method.name_offset < offset)
        .max_by_key(|method| method.name_offset)?;
    Some(crate::yii::routes::handler_key(&class.fqn(), &method.name))
}

/// Whether `before`, the text before a callee's name, ends with `new`.
pub(crate) fn is_instantiation(before: &str) -> bool {
    let before = before.trim_end();
    before.strip_suffix("new").is_some_and(|rest| {
        !rest
            .bytes()
            .next_back()
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$')
    })
}

/// The (possibly qualified) name `text` ends with.
pub(crate) fn trailing_name(text: &str) -> &str {
    let start = text
        .bytes()
        .rposition(|byte| !(byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'\\')))
        .map_or(0, |index| index + 1);
    &text[start..]
}

/// The function a call written as `written` at `offset` names, by PHP's
/// rule: a `use function` import, else the current namespace.  A name
/// resolved by the last parse is used as it is.
fn resolve_function_name(ctx: &FileContext, written: &str, offset: u32) -> String {
    if let Some(resolved) = ctx
        .resolved_names
        .as_deref()
        .and_then(|names| names.get(offset))
    {
        return resolved.to_string();
    }
    if let Some(qualified) = written.strip_prefix('\\') {
        return qualified.to_string();
    }
    let imports = &ctx.symbol_imports_at(offset).functions;
    if let Some(imported) = imports
        .iter()
        .find(|(alias, _)| alias.eq_ignore_ascii_case(written))
        .map(|(_, fqn)| fqn)
    {
        return imported.clone();
    }
    crate::util::build_fqn(written, ctx.namespace_at(offset).as_deref())
}
