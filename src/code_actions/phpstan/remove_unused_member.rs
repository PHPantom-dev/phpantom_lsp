//! "Remove unused member" code action for PHPStan `property.unused`,
//! `method.unused` and `classConstant.unused`.
//!
//! PHPStan reports a private member nothing uses on the line its
//! declaration starts.  The action removes the declaration, docblock and
//! attributes included, the same way the quick fix of the native
//! unused-member diagnostics does.  A property a constructor promotes is
//! left alone, since only a rewrite of the constructor could remove it.
//!
//! **Code action kind:** `quickfix`.
//!
//! ## Two-phase resolve
//!
//! Phase 1 (`collect_remove_unused_member_phpstan_actions`) checks that
//! the member is still declared and emits a `CodeAction` with a `data`
//! payload but no `edit`.  Phase 2 (`resolve_remove_unused_member_phpstan`)
//! computes the edit when the user picks the action.
//!
//! The `fix` command applies the same removals through
//! [`fix_unused_members`].

use mago_span::HasSpan;
use mago_syntax::cst::*;
use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::atom::bytes_to_str;
use crate::code_actions::phpstan::{phpstan_identifier, phpstan_member_name};
use crate::code_actions::{CodeActionData, deferred_quickfix};
use crate::diagnostics::unused_private_members::{MemberKind, item_removal, line_removal};
use crate::symbol_map::docblock::get_docblock_text_with_offset;
use crate::text_position::{byte_range_to_lsp_range, line_start_byte_offset};

const ACTION_KIND: &str = "phpstan.removeUnusedMember";

/// The PHPStan identifiers this action fixes, and the kind of member each
/// reports.
pub(crate) const UNUSED_MEMBER_IDENTIFIERS: [(&str, MemberKind); 3] = [
    ("property.unused", MemberKind::Property),
    ("method.unused", MemberKind::Method),
    ("classConstant.unused", MemberKind::Constant),
];

fn member_kind(identifier: &str) -> Option<MemberKind> {
    UNUSED_MEMBER_IDENTIFIERS
        .iter()
        .find(|(id, _)| *id == identifier)
        .map(|(_, kind)| *kind)
}

/// A member a diagnostic names, as the source declares it.
#[derive(Debug, PartialEq, Eq)]
enum Declared {
    /// The byte range that removes its declaration.
    Removable(u32, u32),
    /// A property a constructor promotes.
    Promoted,
}

/// The member a PHPStan message names, as declared: without a
/// property's `$`.
fn reported_name(message: &str) -> Option<&str> {
    let name = phpstan_member_name(message)?;
    Some(name.strip_prefix('$').unwrap_or(name))
}

/// The member a PHPStan message names, the way the native unused-member
/// diagnostics label it: `Foo::$bar` for `App\Foo::$bar`, without the
/// class of an anonymous class.
fn reported_label(message: &str) -> Option<String> {
    let (message, _tip) = super::split_phpstan_tip(message);
    let reported = message.strip_suffix(" is unused.")?.rsplit(' ').next()?;
    let (class, member) = reported.rsplit_once("::")?;
    if class.contains('@') {
        return Some(member.to_string());
    }
    let short = class.rsplit('\\').next().unwrap_or(class);
    Some(format!("{short}::{member}"))
}

impl Backend {
    /// Collect "Remove unused member" code actions for the PHPStan
    /// diagnostics under the cursor.
    ///
    /// A diagnostic that repeats a native unused-member diagnostic in the
    /// request is left to that diagnostic's own quick fix, so the member
    /// is not offered for removal twice.
    pub(crate) fn collect_remove_unused_member_phpstan_actions(
        &self,
        uri: &str,
        content: &str,
        params: &CodeActionParams,
        out: &mut Vec<CodeActionResponse>,
    ) {
        for diag in self.phpstan_diags_overlapping(uri, &params.range) {
            let Some(kind) = phpstan_identifier(&diag).and_then(member_kind) else {
                continue;
            };
            if crate::diagnostics::phpstan_equivalents::repeats_native(
                &diag,
                &params.context.diagnostics,
            ) {
                continue;
            }
            let message = crate::util::message_text(&diag.message);
            let Some(name) = reported_name(message) else {
                continue;
            };
            let line = diag.range.start.line as usize;
            if !matches!(
                declared_at(content, line, kind, name),
                Some(Declared::Removable(..))
            ) {
                continue;
            }
            let what = match kind {
                MemberKind::Property => "property",
                MemberKind::Method => "method",
                MemberKind::Constant => "constant",
            };
            let title = match reported_label(message) {
                Some(label) => format!("Remove unused {what} {label}"),
                None => format!("Remove unused {what}"),
            };
            out.push(deferred_quickfix(
                title,
                ACTION_KIND,
                uri,
                &params.range,
                vec![diag],
                true,
                serde_json::Value::Null,
            ));
        }
    }

    /// Resolve the "Remove unused member" code action into its edit.
    pub(crate) fn resolve_remove_unused_member_phpstan(
        &self,
        data: &CodeActionData,
        content: &str,
    ) -> Option<WorkspaceEdit> {
        let line = data.extra.get("diagnostic_line")?.as_u64()? as usize;
        let identifier = data.extra.get("diagnostic_code")?.as_str()?;
        let message = data.extra.get("diagnostic_message")?.as_str()?;
        let edit = removal_edit(content, line, identifier, message)?;
        let doc_uri: Uri = data.uri.parse().ok()?;
        Some(crate::code_actions::single_file_edit(doc_uri, vec![edit]))
    }
}

/// The edit that removes the member an unused-member diagnostic with
/// `identifier` and `message` reports on `line`.
fn removal_edit(content: &str, line: usize, identifier: &str, message: &str) -> Option<TextEdit> {
    let kind = member_kind(identifier)?;
    let name = reported_name(message)?;
    let Declared::Removable(from, to) = declared_at(content, line, kind, name)? else {
        return None;
    };
    Some(TextEdit {
        range: byte_range_to_lsp_range(content, from as usize, to as usize),
        new_text: String::new(),
    })
}

/// The member `name` of `kind` whose declaration covers `line`.
fn declared_at(content: &str, line: usize, kind: MemberKind, name: &str) -> Option<Declared> {
    let line_start = line_start_byte_offset(content, line);
    let text = content.get(line_start..)?.lines().next()?;
    let offset = (line_start + text.len() - text.trim_start().len()) as u32;
    crate::parser::with_parsed_program(content, "phpstan_unused_member", |program, content| {
        let trivia = program.trivia.as_slice();
        crate::code_actions::cursor_context::innermost_at(program, offset, |node| {
            declaration_of(node, kind, name, trivia, content)
        })
    })
}

/// Whether `node` declares the member `name` of `kind`, and how to remove
/// it.
fn declaration_of(
    node: Node<'_, '_>,
    kind: MemberKind,
    name: &str,
    trivia: &[Trivia<'_>],
    content: &str,
) -> Option<Declared> {
    match node {
        Node::Method(method) if kind == MemberKind::Method => {
            if !bytes_to_str(method.name.value).eq_ignore_ascii_case(name) {
                return None;
            }
            let start = declaration_start(trivia, content, method);
            let (from, to) = line_removal(content, start, method.span().end.offset);
            Some(Declared::Removable(from, to))
        }
        Node::ClassLikeConstant(constant) if kind == MemberKind::Constant => {
            let index = constant
                .items
                .iter()
                .position(|item| bytes_to_str(item.name.value) == name)?;
            let spans: Vec<(u32, u32)> = constant
                .items
                .iter()
                .map(|item| (item.span().start.offset, item.span().end.offset))
                .collect();
            let whole = (
                declaration_start(trivia, content, constant),
                constant.span().end.offset,
            );
            let (from, to) = item_removal(content, whole, &spans, index);
            Some(Declared::Removable(from, to))
        }
        Node::PlainProperty(plain) if kind == MemberKind::Property => {
            let items: Vec<&PropertyItem<'_>> = plain.items.iter().collect();
            property_removal(&items, plain, name, trivia, content)
        }
        Node::HookedProperty(hooked) if kind == MemberKind::Property => {
            property_removal(&[&hooked.item], hooked, name, trivia, content)
        }
        Node::FunctionLikeParameter(param)
            if kind == MemberKind::Property
                && param.is_promoted_property()
                && property_name(param.variable.name) == name =>
        {
            Some(Declared::Promoted)
        }
        _ => None,
    }
}

fn property_removal(
    items: &[&PropertyItem<'_>],
    declaration: &impl HasSpan,
    name: &str,
    trivia: &[Trivia<'_>],
    content: &str,
) -> Option<Declared> {
    let index = items
        .iter()
        .position(|item| property_name(item.variable().name) == name)?;
    let spans: Vec<(u32, u32)> = items
        .iter()
        .map(|item| (item.span().start.offset, item.span().end.offset))
        .collect();
    let whole = (
        declaration_start(trivia, content, declaration),
        declaration.span().end.offset,
    );
    let (from, to) = item_removal(content, whole, &spans, index);
    Some(Declared::Removable(from, to))
}

/// Where a declaration starts once its docblock is counted in.
fn declaration_start(trivia: &[Trivia<'_>], content: &str, node: &impl HasSpan) -> u32 {
    get_docblock_text_with_offset(trivia, content, node)
        .map_or(node.span().start.offset, |(_, offset)| offset)
}

fn property_name(variable: &[u8]) -> &str {
    let raw = bytes_to_str(variable);
    raw.strip_prefix('$').unwrap_or(raw)
}

/// Whether the file declares the member `name` of `kind` in any class,
/// interface, trait or enum written at statement level.
///
/// Removing one member moves the lines of the ones below it, so a
/// diagnostic whose member is no longer on its line may still name one
/// that is declared.
fn declared_anywhere(content: &str, kind: MemberKind, name: &str) -> bool {
    crate::parser::with_parsed_program(content, "phpstan_unused_member", |program, content| {
        let trivia = program.trivia.as_slice();
        let mut pending = vec![Node::Program(program)];
        while let Some(node) = pending.pop() {
            if declaration_of(node, kind, name, trivia, content).is_some() {
                return true;
            }
            if matches!(
                node,
                Node::Program(_)
                    | Node::Statement(_)
                    | Node::Namespace(_)
                    | Node::NamespaceBody(_)
                    | Node::NamespaceImplicitBody(_)
                    | Node::Block(_)
                    | Node::Class(_)
                    | Node::Interface(_)
                    | Node::Trait(_)
                    | Node::Enum(_)
                    | Node::ClassLikeMember(_)
                    | Node::Property(_)
                    | Node::Method(_)
                    | Node::FunctionLikeParameterList(_)
            ) {
                node.visit_children(|child| pending.push(child));
            }
        }
        false
    })
}

/// Whether an unused-member diagnostic is stale: the file no longer
/// declares the member it names.
pub(crate) fn is_remove_unused_member_stale(
    content: &str,
    line: usize,
    identifier: &str,
    message: &str,
) -> bool {
    let (Some(kind), Some(name)) = (member_kind(identifier), reported_name(message)) else {
        return false;
    };
    declared_at(content, line, kind, name).is_none() && !declared_anywhere(content, kind, name)
}

/// Remove every member an unused-member diagnostic among `diagnostics`
/// reports, for the `fix` command.  Only diagnostics whose identifier is
/// in `identifiers` count.
///
/// Returns the new text and, for each diagnostic that changed it, its
/// 0-based line, identifier and message.  The diagnostics are applied bottom to top,
/// each against the text the ones below it left, so a removal never moves
/// a line a later one reads, and a second member of one declaration
/// (`private $a, $b;`) sees the first one gone.
pub(crate) fn fix_unused_members<'a>(
    content: &str,
    diagnostics: &'a [Diagnostic],
    identifiers: &[&str],
) -> (String, Vec<(u32, &'a str, &'a str)>) {
    let mut found: Vec<(u32, &'a str, &'a str)> = diagnostics
        .iter()
        .filter_map(|diag| {
            let identifier = phpstan_identifier(diag)?;
            identifiers.contains(&identifier).then(|| {
                (
                    diag.range.start.line,
                    identifier,
                    crate::util::message_text(&diag.message),
                )
            })
        })
        .collect();
    found.sort_by_key(|(line, _, _)| std::cmp::Reverse(*line));

    let mut current = content.to_string();
    let mut applied = Vec::new();
    for (line, identifier, message) in found {
        let Some(edit) = removal_edit(&current, line as usize, identifier, message) else {
            continue;
        };
        current = crate::text_position::apply_text_edits(&current, &[edit]);
        applied.push((line, identifier, message));
    }
    applied.reverse();
    (current, applied)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diag(line: u32, identifier: &str, message: &str) -> Diagnostic {
        Diagnostic {
            range: Range {
                start: Position { line, character: 0 },
                end: Position {
                    line,
                    character: 200,
                },
            },
            code: Some(Code::String(identifier.to_string())),
            source: Some("PHPStan".to_string()),
            message: message.to_string().into(),
            ..Default::default()
        }
    }

    fn removed(content: &str, line: u32, identifier: &str, message: &str) -> String {
        let diags = [diag(line, identifier, message)];
        let (fixed, applied) = fix_unused_members(content, &diags, &[identifier]);
        assert_eq!(applied.len(), 1, "nothing removed from:\n{content}");
        fixed
    }

    #[test]
    fn removes_a_method_with_its_docblock_and_attributes() {
        let content = "<?php\nclass Foo\n{\n    public function keep(): void {}\n\n    /**\n     * Old.\n     */\n    #[\\Deprecated]\n    private static function old(): void\n    {\n    }\n}\n";
        assert_eq!(
            removed(
                content,
                8,
                "method.unused",
                "Static method App\\Foo::old() is unused."
            ),
            "<?php\nclass Foo\n{\n    public function keep(): void {}\n}\n"
        );
    }

    #[test]
    fn removes_a_property() {
        let content = "<?php\nclass Foo\n{\n    /** @var int */\n    private int $count = 0;\n    public $keep;\n}\n";
        assert_eq!(
            removed(
                content,
                4,
                "property.unused",
                "Property App\\Foo::$count is unused."
            ),
            "<?php\nclass Foo\n{\n    public $keep;\n}\n"
        );
    }

    #[test]
    fn removes_one_item_of_a_declaration() {
        let content = "<?php\nclass Foo\n{\n    private const A = 1, B = 2;\n}\n";
        assert_eq!(
            removed(
                content,
                3,
                "classConstant.unused",
                "Constant App\\Foo::B is unused."
            ),
            "<?php\nclass Foo\n{\n    private const A = 1;\n}\n"
        );
    }

    #[test]
    fn removes_every_reported_member_in_one_pass() {
        let content = "<?php\nclass Foo\n{\n    private $a, $b;\n\n    private function one(): void {}\n\n    private function two(): void {}\n\n    public function keep(): void {}\n}\n";
        let diags = [
            diag(3, "property.unused", "Property Foo::$a is unused."),
            diag(3, "property.unused", "Property Foo::$b is unused."),
            diag(5, "method.unused", "Method Foo::one() is unused."),
            diag(7, "method.unused", "Method Foo::two() is unused."),
        ];
        let (fixed, applied) =
            fix_unused_members(content, &diags, &["property.unused", "method.unused"]);
        assert_eq!(applied.len(), 4);
        assert_eq!(
            fixed,
            "<?php\nclass Foo\n{\n    public function keep(): void {}\n}\n"
        );
        // Run again on the result, nothing is left to remove.
        let (again, applied) =
            fix_unused_members(&fixed, &diags, &["property.unused", "method.unused"]);
        assert!(applied.is_empty());
        assert_eq!(again, fixed);
    }

    #[test]
    fn only_the_requested_identifiers_are_fixed() {
        let content = "<?php\nclass Foo\n{\n    private const A = 1;\n    private function one(): void {}\n}\n";
        let diags = [
            diag(3, "classConstant.unused", "Constant Foo::A is unused."),
            diag(4, "method.unused", "Method Foo::one() is unused."),
        ];
        let (fixed, applied) = fix_unused_members(content, &diags, &["method.unused"]);
        assert_eq!(applied.len(), 1);
        assert_eq!(fixed, "<?php\nclass Foo\n{\n    private const A = 1;\n}\n");
    }

    #[test]
    fn a_promoted_property_is_left_alone() {
        let content = "<?php\nclass Foo\n{\n    public function __construct(\n        private int $id,\n    ) {}\n}\n";
        let diags = [diag(4, "property.unused", "Property Foo::$id is unused.")];
        let (fixed, applied) = fix_unused_members(content, &diags, &["property.unused"]);
        assert!(applied.is_empty());
        assert_eq!(fixed, content);
        assert!(!is_remove_unused_member_stale(
            content,
            4,
            "property.unused",
            "Property Foo::$id is unused."
        ));
    }

    #[test]
    fn labels_the_member_like_the_native_diagnostics() {
        for (message, label) in [
            ("Method App\\Foo::bar() is unused.", Some("Foo::bar()")),
            (
                "Static property Foo::$bar is unused.\nSee: https://phpstan.org/",
                Some("Foo::$bar"),
            ),
            ("Constant App\\Foo::BAR is unused.", Some("Foo::BAR")),
            (
                "Method class@anonymous/src/a.php:3::bar() is unused.",
                Some("bar()"),
            ),
            ("Property Foo::$bar is never read, only written.", None),
        ] {
            assert_eq!(reported_label(message).as_deref(), label, "{message}");
        }
    }

    #[test]
    fn stale_once_the_member_is_gone() {
        let message = "Method App\\Foo::old() is unused.";
        let with = "<?php\nclass Foo\n{\n    private function old(): void {}\n}\n";
        assert!(!is_remove_unused_member_stale(
            with,
            3,
            "method.unused",
            message
        ));
        let without = "<?php\nclass Foo\n{\n    public function other(): void {}\n}\n";
        assert!(is_remove_unused_member_stale(
            without,
            3,
            "method.unused",
            message
        ));
    }

    #[test]
    fn not_stale_when_the_member_moved_to_another_line() {
        let content = "<?php\nnamespace App;\n\nclass Foo\n{\n    private const KEEP = 1;\n}\n";
        assert!(!is_remove_unused_member_stale(
            content,
            9,
            "classConstant.unused",
            "Constant App\\Foo::KEEP is unused."
        ));
    }
}
