//! Completion of the values a parameter's `#[ExpectedValues]` attribute
//! declares.
//!
//! phpstorm-stubs mark the flag and mode parameters of many functions
//! with the constants they take, `pathinfo($path, |)` asking for one of
//! the `PATHINFO_*` constants and `phpinfo(INFO_GENERAL | |)` for more
//! `INFO_*` flags.  Inside such an argument the declared values are
//! offered ahead of the other names, and a flag parameter keeps offering
//! the flags not yet combined into it after each `|`.  A value that is a
//! string literal is also offered inside the quotes.
//!
//! A parameter without the attribute offers the values its type allows
//! instead: the cases of an enum it takes, and the literals of a literal
//! union, the enum imported when the file does not name it yet.

use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::class_lookup::Fqn;
use crate::completion::eloquent_string::StringCallContext;
use crate::completion::named_args::NamedArgContext;
use crate::completion::use_edit::{build_use_edit, short_name_needs_import};
use crate::php_type::{PhpType, TypeKind};
use crate::types::{
    ClassLikeKind, ExpectedValues, ExpectedValuesSource, FileContext, ParameterInfo, Visibility,
};

/// How a file writes a class: the name, and the import edit it needs.
type ClassReference = (String, Option<Vec<TextEdit>>);

/// Where a value is being completed: the file it is written in, read at
/// the cursor.
pub(crate) struct ValueSite<'a> {
    pub uri: &'a str,
    pub content: &'a str,
    pub position: Position,
    pub ctx: &'a FileContext,
}

/// One value a type allows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TypeValue {
    /// A case of the enum with this FQN.
    Case { enum_fqn: String, case: String },
    /// A literal, spelled as PHP source (`'draft'`, `42`).
    Literal(String),
}

impl TypeValue {
    /// Whether the source text `written` (a `match` arm's condition) is
    /// this value.
    pub(crate) fn is_written_as(&self, written: &str) -> bool {
        let written = written.trim();
        match self {
            TypeValue::Case { case, .. } => written
                .rsplit_once("::")
                .is_some_and(|(_, name)| name.trim() == case),
            TypeValue::Literal(literal) => {
                let decode = crate::text_scan::decode_php_string_literal;
                match (decode(literal), decode(written)) {
                    (Some(a), Some(b)) => a == b,
                    (None, None) => literal.eq_ignore_ascii_case(written),
                    _ => false,
                }
            }
        }
    }
}

/// The argument the cursor is in, read from the text between the call's
/// `(` and the word being typed.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct CurrentArgument<'a> {
    /// The parameter a `name: value` argument names, without its `$`.
    pub name: Option<&'a str>,
    /// How many positional arguments come before it.
    pub index: usize,
    /// The argument's value up to the word being typed.
    pub value_before: &'a str,
}

/// Locate the argument being typed in `args_text`; see [`CurrentArgument`].
pub(crate) fn current_argument(args_text: &str) -> CurrentArgument<'_> {
    let (earlier, current) = match crate::text_scan::top_level_commas(args_text).last() {
        Some(comma) => (&args_text[..comma], &args_text[comma + 1..]),
        None => ("", args_text),
    };
    let index = crate::text_scan::split_top_level_commas(earlier)
        .iter()
        .filter(|arg| crate::completion::named_args::extract_named_arg_name(arg).is_none())
        .count();
    match split_named_argument(current) {
        Some((name, value_before)) => CurrentArgument {
            name: Some(name),
            index,
            value_before,
        },
        None => CurrentArgument {
            name: None,
            index,
            value_before: current,
        },
    }
}

/// Split `name: value` into the name and the value, or `None` for a
/// positional argument.
fn split_named_argument(arg: &str) -> Option<(&str, &str)> {
    let trimmed = arg.trim_start();
    let end = trimmed
        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
        .unwrap_or(trimmed.len());
    let (name, rest) = trimmed.split_at(end);
    if name.is_empty() || name.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let value = rest.trim_start().strip_prefix(':')?;
    if value.starts_with(':') {
        return None;
    }
    Some((name, value))
}

/// The parameter `arg` fills: the one it names, else the one at its
/// position, else a trailing variadic one.
pub(crate) fn target_parameter<'p>(
    parameters: &'p [ParameterInfo],
    arg: &CurrentArgument<'_>,
) -> Option<&'p ParameterInfo> {
    match arg.name {
        Some(name) => parameters
            .iter()
            .find(|p| p.name.strip_prefix('$') == Some(name)),
        None => parameters
            .get(arg.index)
            .or_else(|| parameters.last().filter(|p| p.is_variadic)),
    }
}

/// Whether `value` (as [`ExpectedValuesSource::Listed`] spells it) names a
/// constant rather than being a literal.
fn is_constant_name(value: &str) -> bool {
    value.starts_with(|c: char| c.is_alphabetic() || c == '_' || c == '\\')
        && !["true", "false", "null"]
            .iter()
            .any(|kw| value.eq_ignore_ascii_case(kw))
}

/// How the file described by `ctx` can name the class `fqn`: by its short
/// name when an import or the namespace brings it into scope, otherwise
/// fully qualified.
fn class_spelling(fqn: &str, ctx: &FileContext) -> String {
    let fqn = fqn.trim_start_matches('\\');
    let (namespace, short) = match fqn.rsplit_once('\\') {
        Some((ns, short)) => (Some(ns), short),
        None => (None, fqn),
    };
    let in_scope = match ctx
        .use_map
        .iter()
        .find(|(alias, _)| alias.eq_ignore_ascii_case(short))
    {
        Some((_, imported)) => imported.trim_start_matches('\\').eq_ignore_ascii_case(fqn),
        None => match (namespace, ctx.namespace.as_deref()) {
            (None, None) => true,
            (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
            _ => false,
        },
    };
    if in_scope {
        short.to_string()
    } else {
        format!("\\{fqn}")
    }
}

impl Backend {
    /// The values `ty` allows when it is made of enums, enum cases and
    /// literals (`Genre`, `?Genre`, `Genre::Fiction|Genre::Poetry`,
    /// `'asc'|'desc'`), in the order the type and each enum list them.
    /// Other members (`null`, `int`, a class) add nothing.
    pub(crate) fn type_values(&self, ty: &PhpType, ctx: &FileContext) -> Vec<TypeValue> {
        let class_loader = self.resolved_class_loader(ctx);
        let mut values = Vec::new();
        let mut push = |value: TypeValue| {
            if !values.contains(&value) {
                values.push(value);
            }
        };
        let mut pending = vec![ty];
        while let Some(ty) = pending.pop() {
            if let TypeKind::Union(members) = ty.kind() {
                pending.extend(members.iter().rev());
                continue;
            }
            if let TypeKind::Nullable(inner) = ty.kind() {
                pending.push(inner);
                continue;
            }
            if let Some((enum_fqn, case)) = ty.as_enum_case() {
                push(TypeValue::Case {
                    enum_fqn: enum_fqn.trim_start_matches('\\').to_string(),
                    case: case.to_string(),
                });
            } else if ty.as_class_name_literal().is_some() {
                continue;
            } else if let Some(literal) = ty.as_literal() {
                push(TypeValue::Literal(literal.to_string()));
            } else if let Some(name) = ty.class_name()
                && let Some(class) = class_loader(Fqn::new(name))
                && class.kind == ClassLikeKind::Enum
            {
                let enum_fqn = class.fqn();
                for case in class.constants.iter().filter(|c| c.is_enum_case) {
                    push(TypeValue::Case {
                        enum_fqn: enum_fqn.to_string(),
                        case: case.name.to_string(),
                    });
                }
            }
        }
        values
    }

    /// Completion items for `values`, ranked ahead of every other name and
    /// described by `detail`.  An enum the file does not name yet is
    /// imported, or written fully qualified when its short name is taken.
    /// After a `\` the user typed, a case is inserted by its FQN without
    /// the leading `\`, and a literal is not offered.
    pub(crate) fn type_value_items(
        &self,
        values: &[TypeValue],
        site: &ValueSite<'_>,
        after_backslash: bool,
        detail: &str,
    ) -> Vec<CompletionItem> {
        let mut use_block = None;
        // Each enum's spelling, worked out once for all its cases.
        let mut references: Vec<(&str, ClassReference)> = Vec::new();
        values
            .iter()
            .filter(|value| !after_backslash || matches!(value, TypeValue::Case { .. }))
            .enumerate()
            .map(|(i, value)| {
                let (text, kind, import) = match value {
                    TypeValue::Case { enum_fqn, case } => {
                        let at = match references.iter().position(|(fqn, _)| fqn == enum_fqn) {
                            Some(at) => at,
                            None => {
                                let reference = self.class_reference(
                                    enum_fqn,
                                    site,
                                    after_backslash,
                                    &mut use_block,
                                );
                                references.push((enum_fqn, reference));
                                references.len() - 1
                            }
                        };
                        let (class, import) = &references[at].1;
                        (
                            format!("{class}::{case}"),
                            CompletionItemKind::EnumMember,
                            import.clone(),
                        )
                    }
                    TypeValue::Literal(literal) => {
                        (literal.clone(), CompletionItemKind::Value, None)
                    }
                };
                CompletionItem {
                    label: text.clone(),
                    kind: Some(kind),
                    detail: Some(detail.to_string()),
                    filter_text: Some(text.trim_start_matches('\\').to_string()),
                    insert_text: Some(text),
                    sort_text: Some(format!("00_{i:03}")),
                    additional_text_edits: import,
                    ..CompletionItem::default()
                }
            })
            .collect()
    }

    /// How the file at `site` writes the class `fqn`, with the import that
    /// lets it: the short name when it is in scope or can be imported,
    /// else the FQN.
    fn class_reference(
        &self,
        fqn: &str,
        site: &ValueSite<'_>,
        after_backslash: bool,
        use_block: &mut Option<crate::completion::use_edit::UseBlockInfo>,
    ) -> ClassReference {
        if after_backslash {
            return (fqn.to_string(), None);
        }
        let ctx = site.ctx;
        let short = crate::util::short_name(fqn);
        if !short_name_needs_import(fqn, &ctx.use_map, &ctx.namespace) {
            return (short.to_string(), None);
        }
        // An imported namespace the class is in (`use App\Models;` for
        // `App\Models\Genre`) names it without a new import.
        let through_namespace = ctx
            .use_map
            .iter()
            .filter_map(|(alias, imported)| {
                let imported = imported.trim_start_matches('\\');
                let rest = fqn.get(imported.len()..)?.strip_prefix('\\')?;
                fqn[..imported.len()]
                    .eq_ignore_ascii_case(imported)
                    .then_some((imported.len(), alias, rest))
            })
            .max_by_key(|(len, ..)| *len);
        if let Some((_, alias, rest)) = through_namespace {
            return (format!("{alias}\\{rest}"), None);
        }
        let alias_taken = ctx
            .use_map
            .keys()
            .any(|alias| alias.eq_ignore_ascii_case(short));
        let local = match &ctx.namespace {
            Some(ns) => format!("{ns}\\{short}"),
            None => short.to_string(),
        };
        if alias_taken || (self.resolved_class_loader(ctx))(Fqn::new(&local)).is_some() {
            return (format!("\\{fqn}"), None);
        }
        let use_block = use_block
            .get_or_insert_with(|| self.use_block_at(site.uri, site.content, site.position));
        (
            short.to_string(),
            build_use_edit(fqn, use_block, &ctx.namespace),
        )
    }

    /// The values `expected` declares, each spelled the way the file
    /// described by `ctx` writes it.
    fn expected_value_texts(&self, expected: &ExpectedValues, ctx: &FileContext) -> Vec<String> {
        match &expected.source {
            ExpectedValuesSource::Listed(values) => values
                .iter()
                .map(
                    |value| match value.strip_prefix('\\').and_then(|v| v.split_once("::")) {
                        Some((class, constant)) => {
                            format!("{}::{constant}", class_spelling(class, ctx))
                        }
                        None => value.clone(),
                    },
                )
                .collect(),
            ExpectedValuesSource::FromClass(fqn) => {
                let class_loader = self.resolved_class_loader(ctx);
                let Some(class) = class_loader(crate::class_lookup::Fqn::new(fqn)) else {
                    return Vec::new();
                };
                let resolved = crate::virtual_members::resolve_class_fully_cached(
                    &class,
                    &class_loader,
                    &self.resolved_class_cache,
                );
                let spelling = class_spelling(fqn, ctx);
                resolved
                    .constants
                    .iter()
                    .filter(|c| c.visibility == Visibility::Public)
                    .map(|c| format!("{spelling}::{}", c.name))
                    .collect()
            }
        }
    }

    /// Completion items for the values the parameter under the cursor
    /// expects, when the cursor is where one can be written: at the start
    /// of the argument, or after a `|` in a flag argument.  A parameter
    /// without `#[ExpectedValues]` offers the values its type allows.
    pub(crate) fn expected_value_items(
        &self,
        na_ctx: &NamedArgContext,
        parameters: &[ParameterInfo],
        site: &ValueSite<'_>,
    ) -> Vec<CompletionItem> {
        let ctx = site.ctx;
        let arg = current_argument(&na_ctx.args_text);
        let Some(param) = target_parameter(parameters, &arg) else {
            return Vec::new();
        };

        // A `\` the user typed before the word stays in the buffer, so
        // the inserted name must not repeat it.
        let mut before = arg.value_before.trim_end();
        let after_backslash = before.ends_with('\\');
        if after_backslash {
            before = before[..before.len() - 1].trim_end();
        }

        let Some(expected) = param.expected_values.as_deref() else {
            let Some(ty) = param.type_hint.as_ref().filter(|_| before.is_empty()) else {
                return Vec::new();
            };
            let values = self.type_values(ty, ctx);
            return self.type_value_items(&values, site, after_backslash, "Expected value");
        };
        let combined: Vec<&str> = if before.is_empty() {
            Vec::new()
        } else if expected.is_flags && before.ends_with('|') && !before.ends_with("||") {
            before
                .split('|')
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .collect()
        } else {
            return Vec::new();
        };

        let detail = if expected.is_flags {
            "Expected flag"
        } else {
            "Expected value"
        };
        self.expected_value_texts(expected, ctx)
            .into_iter()
            .filter(|value| !combined.contains(&value.as_str()))
            .filter(|value| !after_backslash || is_constant_name(value))
            .enumerate()
            .map(|(i, value)| {
                let bare = value.trim_start_matches('\\');
                let insert = if after_backslash {
                    bare
                } else {
                    value.as_str()
                };
                CompletionItem {
                    label: value.clone(),
                    kind: Some(if is_constant_name(&value) {
                        CompletionItemKind::Constant
                    } else {
                        CompletionItemKind::Value
                    }),
                    detail: Some(detail.to_string()),
                    insert_text: Some(insert.to_string()),
                    filter_text: Some(bare.to_string()),
                    // Ahead of the named arguments (`0_…`) and every name
                    // the other strategies offer.
                    sort_text: Some(format!("00_{i:03}")),
                    ..CompletionItem::default()
                }
            })
            .collect()
    }

    /// Completion of the string values the parameter a string argument
    /// fills expects, inside the quotes.
    pub(crate) fn expected_string_value_completion(
        &self,
        sc: &StringCallContext,
        param: &ParameterInfo,
        content: &str,
        position: Position,
    ) -> Option<CompletionResponse> {
        let ExpectedValuesSource::Listed(values) = &param.expected_values.as_deref()?.source else {
            return None;
        };
        let partial = sc.partial.to_lowercase();
        let strings: Vec<String> = values
            .iter()
            .filter_map(|v| crate::util::unescape_php_string_literal(v))
            .filter(|s| s.to_lowercase().starts_with(&partial))
            .collect();
        crate::completion::laravel_string_keys::string_key_response(
            strings,
            CompletionItemKind::Value,
            content,
            sc.string_content_start,
            position,
        )
    }
}
