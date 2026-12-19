//! Typed Laravel connection completion, and the template a `$view` property
//! default names, sharing the indexed receiver checks.

use super::*;
use crate::completion::source::string_call::{
    extract_identifier_backwards, extract_receiver_subject,
};
use crate::laravel::symbol_map::extraction::laravel_selection_method;
use crate::symbol_map::ReceiverClass;
use crate::types::AccessKind;

impl Backend {
    /// Complete a queue name or connection selected by a typed call or
    /// property value, or the template a `$view` property default names.
    pub(super) fn try_laravel_selection_completion(
        &self,
        content: &str,
        position: Position,
        code: &CodeContext<'_>,
        ctx: &FileContext,
    ) -> Option<CompletionResponse> {
        let cursor = crate::text_position::position_to_offset(content, position) as usize;
        let (quote, delimiter) = code.open_string?;
        let kind = if let Some((callable, slot)) = scalar_argument_at(content, code) {
            let (method, _) = extract_identifier_backwards(callable)?;
            let (receiver, parameter) = laravel_selection_method(method)?;
            if !slot.is_first_or_named(parameter) {
                return None;
            }
            let operator = code.enclosing_paren()?.callee_operator?;
            if operator.is_static {
                return None;
            }
            let subject = extract_receiver_subject(content, &operator)?;
            self.typed_laravel_subject_kind(&subject, receiver, content, cursor, ctx)?
        } else {
            let lhs = code.code_before.strip_suffix('=')?.trim_end();
            let (property, before) = extract_identifier_backwards(lhs)?;
            // Filament 3 declares `$view` static, while a static
            // `$connection` selects nothing.
            let (receiver, allows_static) = match property {
                "connection" => (ReceiverClass::LaravelConnectionProperty, false),
                "view" => (ReceiverClass::ViewProperty, true),
                _ => return None,
            };
            if before.ends_with('$') {
                let name_offset = before.len() as u32 - 1;
                let loaders = self.file_loaders(ctx);
                let class =
                    self.declared_property_class(content, code, ctx, name_offset, allows_static)?;
                let class_loader = |name: crate::Fqn<'_>| {
                    if name.as_str().eq_ignore_ascii_case(&class.fqn()) {
                        Some(Arc::clone(&class))
                    } else {
                        loaders.resolved_class_loader()(name)
                    }
                };
                self.typed_receiver_key_kind(
                    &crate::php_type::PhpType::named(class.fqn()),
                    "",
                    0,
                    receiver,
                    &class_loader,
                )?
            } else if receiver != ReceiverClass::LaravelConnectionProperty {
                return None;
            } else {
                let chars: Vec<char> = lhs.chars().collect();
                let (subject, access) =
                    crate::type_engine::subject_extraction::detect_access_operator(
                        &chars,
                        chars.len(),
                    )?;
                if access != AccessKind::Arrow {
                    return None;
                }
                self.typed_laravel_subject_kind(
                    &subject,
                    ReceiverClass::LaravelConnectionProperty,
                    content,
                    cursor,
                    ctx,
                )?
            }
        };
        if kind == StringKeyKind::QueueName {
            return self.queue_name_completions(
                ctx.uri.as_deref(),
                content,
                quote + 1,
                cursor,
                delimiter,
            );
        }
        self.laravel_string_key_response(
            content,
            position,
            LaravelStringKeyContext {
                kind,
                prefix: &content[quote + 1..cursor],
                content_start_offset: quote + 1,
            },
        )
    }

    /// A queue has no declaration. Only literals used at another confirmed
    /// Laravel call site are candidates, even while editing a valid string.
    fn queue_name_completions(
        &self,
        editing_uri: Option<&str>,
        content: &str,
        start: usize,
        cursor: usize,
        quote: char,
    ) -> Option<CompletionResponse> {
        use crate::reference_index::ReferenceIndexKey;
        use crate::symbol_map::SymbolKind;

        let prefix =
            crate::text_scan::decode_php_string_contents(&content[start..cursor], quote == '"')?;
        let matches_prefix = |key: &str| {
            key.as_bytes()
                .get(..prefix.len())
                .is_some_and(|part| part.eq_ignore_ascii_case(prefix.as_bytes()))
        };
        let scope = editing_uri.and_then(|uri| self.project_scope_for(uri));
        // Replace through the closing quote on the cursor's line. The parsed
        // literal can end lines away while the quote is still unclosed.
        let bytes = content.as_bytes();
        let end = (cursor..bytes.len())
            .take_while(|&i| !matches!(bytes[i], b'\n' | b'\r'))
            .find(|&i| bytes[i] == quote as u8 && !crate::text_scan::is_escaped(bytes, i))
            .unwrap_or(cursor);
        let maps = self.user_file_symbol_maps_for_reference_keys_nonblocking(&[
            ReferenceIndexKey::QueueNameSites,
        ]);
        let mut names = std::collections::BTreeSet::new();
        for (uri, map) in maps {
            if scope.as_ref().is_some_and(|scope| !scope.sees(&uri))
                || !map.typed_receiver_sites.iter().any(|site| {
                    site.receiver == ReceiverClass::LaravelQueueName && matches_prefix(&site.key)
                })
            {
                continue;
            }
            for span in self.typed_receiver_spans_for(&uri, &map).iter() {
                let SymbolKind::StringKey {
                    kind: StringKeyKind::QueueName,
                    key,
                    ..
                } = &span.kind
                else {
                    continue;
                };
                if (editing_uri != Some(uri.as_str()) || span.start as usize != start)
                    && matches_prefix(key)
                    && !names.contains(key)
                {
                    names.insert(key.clone());
                }
            }
        }
        let range = Range::new(
            crate::text_position::offset_to_position(content, start),
            crate::text_position::offset_to_position(content, end),
        );
        let items = names
            .into_iter()
            .map(|name| {
                let new_text = crate::text_scan::escape_literal_value(&name, quote);
                CompletionItem {
                    label: name,
                    kind: Some(string_key_item_kind(&StringKeyKind::QueueName)),
                    filter_text: Some(new_text.clone()),
                    text_edit: Some(CompletionItemTextEdit::TextEdit(TextEdit {
                        range,
                        new_text,
                    })),
                    ..Default::default()
                }
            })
            .collect();
        Some(CompletionResponse::CompletionItemList(items))
    }

    /// Recover the declaration when an unfinished string prevents the
    /// normal parse from recording the property being edited.
    fn declared_property_class(
        &self,
        content: &str,
        code: &CodeContext<'_>,
        ctx: &FileContext,
        offset: u32,
        allows_static: bool,
    ) -> Option<Arc<crate::types::ClassInfo>> {
        let declares = |class: &crate::types::ClassInfo| {
            class.properties.iter().any(|property| {
                property.name_offset == offset && (allows_static || !property.is_static)
            })
        };
        if let Some(class) = crate::class_lookup::find_shared_class_at_offset(&ctx.classes, offset)
            && declares(class)
        {
            return Some(Arc::clone(class));
        }
        if !follows_property_modifier(&content[..offset as usize]) {
            return None;
        }
        let (quote, _) = code.open_string?;
        let mut patched = content[..quote].to_string();
        patched.push_str("'';");
        for bracket in code.open_brackets.iter().rev() {
            patched.push(match bracket.byte {
                b'(' => ')',
                b'[' => ']',
                _ => '}',
            });
        }
        patched.push(';');
        self.parse_php_resolved(&patched)
            .into_iter()
            .find(declares)
            .map(Arc::new)
    }
}

/// Whether the text before a `$name` ends in a property modifier, optionally
/// followed by a type, as in `protected ?string `.  A property declaration
/// always carries one, while a local assignment follows `;`, `{` or an
/// expression, so this keeps a local `$connection = '` from paying for the
/// reparse in `Backend::declared_property_class`.
fn follows_property_modifier(before: &str) -> bool {
    let is_type_char = |c: char| {
        c.is_ascii_alphanumeric() || matches!(c, '_' | '\\' | '?' | '|' | '&' | '(' | ')')
    };
    let mut rest = before.trim_end();
    loop {
        let word_start = rest
            .char_indices()
            .rev()
            .find(|&(_, c)| !is_type_char(c))
            .map_or(0, |(i, c)| i + c.len_utf8());
        let word = &rest[word_start..];
        if word.is_empty() {
            return false;
        }
        if [
            "public",
            "protected",
            "private",
            "var",
            "readonly",
            "final",
            "abstract",
        ]
        .iter()
        .any(|modifier| word.eq_ignore_ascii_case(modifier))
        {
            return true;
        }
        rest = rest[..word_start].trim_end();
    }
}
