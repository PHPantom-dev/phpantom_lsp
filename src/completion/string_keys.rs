//! What every string-key completion shares: where among a call's arguments
//! the literal being typed sits, and the response that offers the names.

use tower_lsp_server::gen_lsp_types::*;

use crate::completion::source::code_context::{CodeContext, OpenBracket};
use crate::symbol_map::StringKeyKind;
#[cfg(feature = "laravel")]
use crate::text_scan::scan_ident_backward;
use crate::text_scan::{CodeOffsets, is_escaped};

/// The icon an editor shows beside a completed string key: whatever the key
/// names is what it should look like.
pub(crate) fn string_key_item_kind(kind: &StringKeyKind) -> CompletionItemKind {
    match kind {
        StringKeyKind::Config | StringKeyKind::ConfigResource(_) | StringKeyKind::YiiParam => {
            CompletionItemKind::Property
        }
        StringKeyKind::View
        | StringKeyKind::TempestView { .. }
        | StringKeyKind::TwigTemplate
        | StringKeyKind::YiiView
        | StringKeyKind::MagentoTemplate
        | StringKeyKind::MagentoUiComponent
        | StringKeyKind::MagentoAsset
        | StringKeyKind::MagentoEmailTemplate
        | StringKeyKind::MagentoDataFixture
        | StringKeyKind::YiiAssetFile
        | StringKeyKind::Asset
        | StringKeyKind::MixAsset
        | StringKeyKind::ViteAsset
        | StringKeyKind::InertiaPage => CompletionItemKind::File,
        StringKeyKind::Trans
        | StringKeyKind::SymfonyTranslation
        | StringKeyKind::YiiTranslation => CompletionItemKind::Text,
        StringKeyKind::DrupalPermission
        | StringKeyKind::MagentoAclResource
        | StringKeyKind::MagentoMenuItem => CompletionItemKind::Constant,
        StringKeyKind::DrupalConfigName => CompletionItemKind::File,
        StringKeyKind::DrupalConfigKey
        | StringKeyKind::DrupalFieldName
        | StringKeyKind::MagentoTableColumn => CompletionItemKind::Field,
        StringKeyKind::MagentoTable => CompletionItemKind::Struct,
        StringKeyKind::MagentoPlugin | StringKeyKind::MagentoObserver => {
            CompletionItemKind::Reference
        }
        StringKeyKind::TranslationDomain | StringKeyKind::MagentoModule => {
            CompletionItemKind::Module
        }
        StringKeyKind::MorphAlias => CompletionItemKind::EnumMember,
        StringKeyKind::Middleware
        | StringKeyKind::MagentoObjectType
        | StringKeyKind::LivewireComponent => CompletionItemKind::Class,
        StringKeyKind::GateAbility => CompletionItemKind::Method,
        StringKeyKind::RateLimiter | StringKeyKind::QueueName => CompletionItemKind::Value,
        StringKeyKind::Env => CompletionItemKind::Constant,
        StringKeyKind::ServiceId => CompletionItemKind::Reference,
        StringKeyKind::DrupalEntityType
        | StringKeyKind::DrupalRenderElement
        | StringKeyKind::DrupalPlugin => CompletionItemKind::Class,
        StringKeyKind::ContainerParameter => CompletionItemKind::Property,
        StringKeyKind::SymfonyConfigKey | StringKeyKind::MagentoConfigPath => {
            CompletionItemKind::Field
        }
        StringKeyKind::MagentoUrlPath
        | StringKeyKind::MagentoBlock
        | StringKeyKind::MagentoBlockAlias => CompletionItemKind::Reference,
        StringKeyKind::MagentoLayoutHandle => CompletionItemKind::File,
        StringKeyKind::SymfonyEvent
        | StringKeyKind::WordPressHook
        | StringKeyKind::DrupalHook
        | StringKeyKind::MagentoEvent => CompletionItemKind::Event,
        StringKeyKind::MessengerBus => CompletionItemKind::Reference,
        StringKeyKind::SerializerGroup => CompletionItemKind::EnumMember,
        StringKeyKind::YiiRouteArgument
        | StringKeyKind::YiiUrlArgument
        | StringKeyKind::YiiViewParameter
        | StringKeyKind::DrupalRouteParameter
        | StringKeyKind::DrupalThemeHookVariable => CompletionItemKind::Field,
        StringKeyKind::YiiDefinitionArgument => CompletionItemKind::Variable,
        StringKeyKind::TwigFilter | StringKeyKind::TwigFunction => CompletionItemKind::Function,
        StringKeyKind::TwigVariable => CompletionItemKind::Variable,
        StringKeyKind::Route
        | StringKeyKind::SymfonyRoute
        | StringKeyKind::YiiRoute
        | StringKeyKind::YiiAlias
        | StringKeyKind::DrupalRoute
        | StringKeyKind::DrupalThemeHook
        | StringKeyKind::DrupalLibrary
        | StringKeyKind::Command
        | StringKeyKind::Section
        | StringKeyKind::Stack
        | StringKeyKind::TwigBlock
        | StringKeyKind::ContainerBinding => CompletionItemKind::Value,
        StringKeyKind::YiiViewPath => CompletionItemKind::Folder,
        StringKeyKind::CssClass => CompletionItemKind::Constant,
    }
}

/// Offer `names` as replacements for the string the cursor is typing.
///
/// Each item replaces the whole literal from `content_start` to the cursor
/// rather than inserting at it, so a dotted name is not mangled by the
/// editor's word-based filtering (which treats `.` as a boundary and would
/// otherwise leave `users.users.profile` behind).
pub(crate) fn string_key_response(
    names: Vec<String>,
    kind: CompletionItemKind,
    content: &str,
    content_start: usize,
    position: Position,
) -> Option<CompletionResponse> {
    if names.is_empty() {
        return None;
    }
    let edit_range = Range {
        start: crate::text_position::offset_to_position(content, content_start),
        end: position,
    };
    let items: Vec<CompletionItem> = names
        .into_iter()
        .enumerate()
        .map(|(i, name)| CompletionItem {
            label: name.clone(),
            kind: Some(kind),
            sort_text: Some(format!("{:05}", i)),
            filter_text: Some(name.clone()),
            text_edit: Some(CompletionItemTextEdit::TextEdit(TextEdit {
                range: edit_range,
                new_text: name,
            })),
            ..Default::default()
        })
        .collect();
    Some(CompletionResponse::CompletionItemList(items))
}

/// Where a string literal sits among the arguments of the call it is
/// passed to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ArgumentSlot<'a> {
    /// The positional argument at this index.
    Positional(usize),
    /// The argument passed by this name.
    Named(&'a str),
}

impl ArgumentSlot<'_> {
    /// Whether this is the first positional argument, or the one named
    /// `name`.
    #[cfg(feature = "laravel")]
    pub(crate) fn is_first_or_named(self, name: &str) -> bool {
        match self {
            Self::Positional(index) => index == 0,
            Self::Named(named) => named == name,
        }
    }
}

/// The callable whose argument list `paren` opens, and where among its
/// arguments the value preceded by the code `before_value` sits.
///
/// `before_value` is code with comments and trailing whitespace cut off
/// (see [`CodeContext::code_before`]), and everything nested inside
/// `paren` before the value is closed, so a `(` or `,` it ends with is
/// `paren`'s own.
fn argument_slot<'a>(
    content: &'a str,
    paren: &OpenBracket,
    before_value: &'a str,
) -> Option<(&'a str, ArgumentSlot<'a>)> {
    let callable = &content[..paren.code_before];
    if before_value.ends_with(['(', ',']) {
        return Some((callable, ArgumentSlot::Positional(paren.commas)));
    }
    let before_label = before_value.strip_suffix(':')?.trim_end();
    // Scanned by byte, the way PHP's lexer reads a label: every byte from
    // 0x80 up is a label byte, so a non-ASCII name (`prénom:`) is read
    // whole and the start always lands on a character boundary.
    let label_start = before_label
        .bytes()
        .rposition(|b| !(b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80))
        .map_or(0, |index| index + 1);
    if label_start == before_label.len() {
        return None;
    }
    Some((callable, ArgumentSlot::Named(&before_label[label_start..])))
}

/// The callable a string literal the cursor is typing in is passed to as
/// an argument of its own, and where among its arguments it sits.
pub(crate) fn scalar_argument_at<'a>(
    content: &'a str,
    code: &CodeContext<'a>,
) -> Option<(&'a str, ArgumentSlot<'a>)> {
    let paren = code.open_brackets.last().filter(|b| b.byte == b'(')?;
    argument_slot(content, paren, code.code_before)
}

/// The callable an array literal is passed to, and where among its
/// arguments it sits, when `open` is the bracket that opens the array:
/// a `[`, or the `(` of the legacy `array(...)` spelling.
#[cfg(feature = "laravel")]
pub(crate) fn array_argument_at<'a>(
    content: &'a str,
    open: &OpenBracket,
    paren: &OpenBracket,
) -> Option<(&'a str, ArgumentSlot<'a>)> {
    let before_open = &content[..open.code_before];
    let before_array = match open.byte {
        b'[' => before_open,
        b'(' if open.callee_operator.is_none() => {
            let token_start = scan_ident_backward(before_open.as_bytes(), before_open.len());
            if !before_open[token_start..].eq_ignore_ascii_case("array") {
                return None;
            }
            before_open[..token_start].trim_end()
        }
        _ => return None,
    };
    if paren.byte != b'(' {
        return None;
    }
    argument_slot(content, paren, before_array)
}

/// Find the last syntactic PHP attribute opener before `end`.
/// Attribute-looking text inside strings and comments is deliberately ignored.
pub(crate) fn last_attribute_open_before(content: &str, end: usize) -> Option<usize> {
    let bytes = &content.as_bytes()[..end.min(content.len())];
    CodeOffsets::new(bytes)
        .filter(|&index| bytes[index..].starts_with(b"#["))
        .last()
}

/// Start of the class name for the attribute call ending at `name_start`.
///
/// Attribute groups may contain earlier attributes and arbitrary balanced
/// argument expressions. Only a class that starts a top-level group element
/// is accepted; a lookalike call nested inside another attribute is not.
pub(crate) fn attribute_class_start(before_paren: &str, name_start: usize) -> Option<usize> {
    let bytes = before_paren.as_bytes();
    let mut class_start = name_start;
    while class_start > 0
        && (bytes[class_start - 1].is_ascii_alphanumeric()
            || matches!(bytes[class_start - 1], b'_' | b'\\'))
    {
        class_start -= 1;
    }

    if !matches!(
        before_paren[..class_start].trim_end().as_bytes().last(),
        Some(b'[' | b',')
    ) {
        return None;
    }

    let open = last_attribute_open_before(before_paren, class_start)?;
    let between = &before_paren[open + 2..class_start];
    let bytes = between.as_bytes();
    let mut round = 0usize;
    let mut square = 0usize;
    let mut curly = 0usize;
    let mut quote = None;
    let mut element_start = 0usize;

    for (index, byte) in bytes.iter().copied().enumerate() {
        if let Some(active) = quote {
            if byte == active && !is_escaped(bytes, index) {
                quote = None;
            }
            continue;
        }
        match byte {
            b'\'' | b'"' => quote = Some(byte),
            b'(' => round += 1,
            b')' if round > 0 => round -= 1,
            b'[' => square += 1,
            b']' if square > 0 => square -= 1,
            b']' => return None,
            b'{' => curly += 1,
            b'}' if curly > 0 => curly -= 1,
            b',' if round == 0 && square == 0 && curly == 0 => element_start = index + 1,
            _ => {}
        }
    }

    (quote.is_none()
        && round == 0
        && square == 0
        && curly == 0
        && between[element_start..].trim().is_empty())
    .then_some(class_start)
}
