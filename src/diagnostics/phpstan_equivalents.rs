//! Native diagnostics PHPStan reports too.
//!
//! Each native identifier here maps to the PHPStan error identifiers that
//! report the same finding.  Two things read the table:
//!
//! - an `@phpstan-ignore` comment silences the native diagnostics that
//!   correspond to an identifier it lists, so a line a project already
//!   told PHPStan to accept is not flagged again by PHPantom;
//! - with the PHPStan proxy on, a PHPStan finding is dropped when a native
//!   diagnostic on the same line reports the same thing
//!   ([`drop_phpstan_duplicates`]).

use tower_lsp_server::gen_lsp_types::*;

/// What a PHPStan message must share with the native one for the two to
/// count as one finding, beyond sitting on the same line and having
/// mapped identifiers.
#[derive(Clone, Copy)]
enum SameFinding {
    /// Every name the native message spells (`$variable`, `function()`,
    /// `Owner::CONSTANT`, the class of "Class X not found") appears in
    /// PHPStan's message.  A native message that spells no name never
    /// matches.
    Names,
    /// The argument count the native message gives ("got N") is the one
    /// PHPStan's names ("invoked with N parameter").
    ArgumentCount,
    /// Nothing beyond the line: the finding names no symbol both tools
    /// spell alike, and a line rarely holds two of them.
    Line,
}

/// Native identifier → the PHPStan identifiers reporting the same finding.
const EQUIVALENTS: &[(&str, &[&str], SameFinding)] = &[
    (
        "unknown_class",
        &["class.notFound", "interface.notFound", "trait.notFound"],
        SameFinding::Names,
    ),
    (
        "unknown_function",
        &["function.notFound"],
        SameFinding::Names,
    ),
    ("unknown_member", MEMBER_NOT_FOUND, SameFinding::Names),
    ("subtype_member", MEMBER_NOT_FOUND, SameFinding::Names),
    ("partial_union_member", MEMBER_NOT_FOUND, SameFinding::Names),
    (
        "scalar_member_access",
        &[
            "method.nonObject",
            "staticMethod.nonObject",
            "property.nonObject",
            "staticProperty.nonObject",
            "classConstant.nonObject",
        ],
        SameFinding::Names,
    ),
    (
        "inaccessible_member",
        &[
            "method.private",
            "method.protected",
            "staticMethod.private",
            "staticMethod.protected",
            "property.private",
            "property.protected",
            "staticProperty.private",
            "staticProperty.protected",
            "classConstant.private",
            "classConstant.protected",
            "staticClassAccess.privateMethod",
            "staticClassAccess.privateProperty",
            "staticClassAccess.privateConstant",
            "assign.propertyProtectedSet",
            "assign.propertyPrivateSet",
            "assign.staticPropertyProtectedSet",
            "assign.staticPropertyPrivateSet",
        ],
        SameFinding::Names,
    ),
    (
        "unknown_variable",
        &["variable.undefined"],
        SameFinding::Names,
    ),
    (
        "unknown_offset",
        &["offsetAccess.notFound"],
        SameFinding::Line,
    ),
    (
        "argument_count_mismatch",
        &["arguments.count"],
        SameFinding::ArgumentCount,
    ),
    (
        "unknown_named_argument",
        &["argument.unknown"],
        SameFinding::Names,
    ),
    (
        "type_mismatch_argument",
        &["argument.type"],
        SameFinding::Names,
    ),
    ("type_mismatch_return", &["return.type"], SameFinding::Line),
    (
        "type_mismatch_property",
        &["assign.propertyType"],
        SameFinding::Names,
    ),
    (
        "invalid_readonly_write",
        &[
            "property.readOnlyAssignOutOfClass",
            "property.readOnlyAssignNotInConstructor",
            "property.readOnlyAssignNotOnThis",
            "property.readOnlyByPhpDocAssignOutOfClass",
            "property.readOnlyByPhpDocAssignNotInConstructor",
            "property.readOnlyByPhpDocAssignNotOnThis",
            "assign.readOnlyProperty",
            "assign.readOnlyPropertyByPhpDoc",
            "assign.propertyReadOnly",
            "assign.propertyProtectedSet",
            "assign.propertyPrivateSet",
        ],
        SameFinding::Names,
    ),
    (
        "uninitialized_property",
        &[
            "property.uninitialized",
            "property.uninitializedReadonly",
            "property.uninitializedReadonlyByPhpDoc",
        ],
        SameFinding::Names,
    ),
    ("missing_return", &["return.missing"], SameFinding::Names),
    (
        "used_void_result",
        &[
            "function.void",
            "method.void",
            "staticMethod.void",
            "callable.void",
        ],
        SameFinding::Names,
    ),
    (
        "discarded_return_value",
        &[
            "function.resultDiscarded",
            "method.resultDiscarded",
            "staticMethod.resultDiscarded",
            "callable.resultDiscarded",
        ],
        SameFinding::Names,
    ),
    ("unhandled_match", &["match.unhandled"], SameFinding::Line),
    (
        "unreachable_match_arm",
        &["match.alwaysFalse"],
        SameFinding::Line,
    ),
    (
        "missing_implementation",
        &["method.abstract"],
        SameFinding::Line,
    ),
    (
        "invalid_override_attribute",
        &["method.override", "property.override"],
        SameFinding::Names,
    ),
    (
        "unhandled_exception",
        &["missingType.checkedException"],
        SameFinding::Line,
    ),
    ("dead_catch", &["catch.neverThrown"], SameFinding::Line),
    (
        "deprecated_usage",
        &[
            "function.deprecated",
            "method.deprecated",
            "staticMethod.deprecated",
            "property.deprecated",
            "staticProperty.deprecated",
            "classConstant.deprecated",
            "constant.deprecated",
        ],
        SameFinding::Names,
    ),
    ("unused_method", &["method.unused"], SameFinding::Names),
    (
        "unused_property",
        &["property.unused", "property.onlyWritten"],
        SameFinding::Names,
    ),
    (
        "unused_constant",
        &["classConstant.unused"],
        SameFinding::Names,
    ),
    (
        "unwritten_property",
        &["property.onlyRead"],
        SameFinding::Names,
    ),
    (
        "unreachable_code",
        &["deadCode.unreachable"],
        SameFinding::Line,
    ),
    (
        "class_case_mismatch",
        &[
            "class.nameCase",
            "interface.nameCase",
            "trait.nameCase",
            "enum.nameCase",
        ],
        SameFinding::Names,
    ),
];

const MEMBER_NOT_FOUND: &[&str] = &[
    "method.notFound",
    "staticMethod.notFound",
    "property.notFound",
    "staticProperty.notFound",
    "classConstant.notFound",
];

fn entry(native: &str) -> Option<&'static (&'static str, &'static [&'static str], SameFinding)> {
    EQUIVALENTS.iter().find(|(id, _, _)| *id == native)
}

/// Whether PHPStan reports the finding of the native identifier `native`
/// under some identifier.
pub(crate) fn has_phpstan_equivalent(native: &str) -> bool {
    entry(native).is_some()
}

/// Whether the native identifier `native` reports what PHPStan reports
/// as `phpstan`.
pub(crate) fn is_phpstan_equivalent(native: &str, phpstan: &str) -> bool {
    entry(native).is_some_and(|(_, ids, _)| ids.contains(&phpstan))
}

fn string_code(d: &Diagnostic) -> Option<&str> {
    match d.code.as_ref()? {
        Code::String(s) => Some(s.as_str()),
        _ => None,
    }
}

fn message_text(d: &Diagnostic) -> &str {
    match &d.message {
        Message::String(text) => text,
        Message::MarkupContent(markup) => &markup.value,
    }
}

fn is_phpstan(d: &Diagnostic) -> bool {
    d.source
        .as_deref()
        .is_some_and(|s| s.eq_ignore_ascii_case("phpstan"))
}

fn is_native(d: &Diagnostic) -> bool {
    d.source.as_deref() == Some("phpantom")
}

/// Ranks a severity, most severe first; a missing one ranks last.
fn severity_rank(severity: Option<DiagnosticSeverity>) -> u8 {
    match severity {
        Some(DiagnosticSeverity::Error) => 0,
        Some(DiagnosticSeverity::Warning) => 1,
        Some(DiagnosticSeverity::Information) => 2,
        Some(DiagnosticSeverity::Hint) => 3,
        _ => 4,
    }
}

/// Drop each PHPStan diagnostic that repeats a native one.
///
/// A PHPStan finding repeats a native diagnostic when the native one
/// points to the line PHPStan reports, its identifier maps to PHPStan's,
/// and the two messages name the same symbol (see [`SameFinding`]), so a
/// second, different problem on that line keeps its PHPStan report.
///
/// PHPStan reports every finding as an error, which is what fails the
/// project's PHPStan run.  When the native diagnostic is less severe, it
/// takes PHPStan's severity, so the finding is shown once without being
/// played down.
///
/// Run this after `@phpantom-ignore` comments and `[[diagnostics.ignore]]`
/// rules have filtered the set: a native diagnostic the user silenced, or
/// switched off, must not take PHPStan's report with it.
pub(crate) fn drop_phpstan_duplicates(diagnostics: &mut Vec<Diagnostic>) {
    if !diagnostics.iter().any(is_phpstan) {
        return;
    }

    let mut drop = vec![false; diagnostics.len()];
    let mut promote: Vec<(usize, DiagnosticSeverity)> = Vec::new();
    for (pi, phpstan) in diagnostics.iter().enumerate() {
        if !is_phpstan(phpstan) {
            continue;
        }
        let Some(identifier) = string_code(phpstan) else {
            continue;
        };
        let duplicate = diagnostics
            .iter()
            .position(|native| repeats(phpstan, identifier, native));
        if let Some(ni) = duplicate {
            drop[pi] = true;
            if severity_rank(phpstan.severity) < severity_rank(diagnostics[ni].severity)
                && let Some(severity) = phpstan.severity
            {
                promote.push((ni, severity));
            }
        }
    }

    let promoted = !promote.is_empty();
    for (ni, severity) in promote {
        diagnostics[ni].severity = Some(severity);
    }
    let mut index = 0;
    diagnostics.retain(|_| {
        let keep = !drop[index];
        index += 1;
        keep
    });
    // A promoted diagnostic may now outrank its neighbours on the line.
    if promoted {
        super::suppression::order_for_display(diagnostics);
    }
}

/// Whether the PHPStan diagnostic `phpstan` repeats a native diagnostic
/// among `natives`, the way [`drop_phpstan_duplicates`] judges it.
pub(crate) fn repeats_native(phpstan: &Diagnostic, natives: &[Diagnostic]) -> bool {
    string_code(phpstan).is_some_and(|identifier| {
        natives
            .iter()
            .any(|native| repeats(phpstan, identifier, native))
    })
}

/// Whether `native` reports on PHPStan's line what `phpstan`, whose
/// identifier is `identifier`, reports.
fn repeats(phpstan: &Diagnostic, identifier: &str, native: &Diagnostic) -> bool {
    super::return_expression_line(native).unwrap_or(native.range.start.line)
        == phpstan.range.start.line
        && is_native(native)
        && string_code(native).is_some_and(|code| {
            entry(code).is_some_and(|(_, ids, same)| {
                ids.contains(&identifier)
                    && same_finding(*same, message_text(native), message_text(phpstan))
            })
        })
}

fn same_finding(same: SameFinding, native: &str, phpstan: &str) -> bool {
    match same {
        SameFinding::Line => true,
        SameFinding::ArgumentCount => argument_count(native).is_some_and(|count| {
            phpstan.split("invoked with ").nth(1).is_some_and(|rest| {
                let mut words = rest.split_whitespace();
                words.next() == Some(count)
                    && words.next().is_some_and(|w| w.starts_with("parameter"))
            })
        }),
        SameFinding::Names => {
            let names = spelled_names(native);
            !names.is_empty() && names.iter().all(|name| contains_word(phpstan, name))
        }
    }
}

/// The count in a native argument-count message ("…, got 3").
fn argument_count(message: &str) -> Option<&str> {
    let after = &message[message.rfind("got ")? + "got ".len()..];
    let end = after
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(after.len());
    (end > 0).then(|| &after[..end])
}

fn is_name_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The names a native message spells: `$name` variables, parameters and
/// properties, the last segment of a `name()` function or method, the
/// `CONSTANT` of `Owner::CONSTANT`, and the class of "Class X not found".
fn spelled_names(message: &str) -> Vec<&str> {
    let mut names = Vec::new();
    if let Some(rest) = message.strip_prefix("Class ")
        && let Some(class) = rest.split_whitespace().next()
    {
        names.push(class.trim_start_matches('\\'));
    }

    let mut i = 0;
    while let Some(c) = message[i..].chars().next() {
        let (start, end) = if c == '$' {
            (i, name_end(message, i + 1))
        } else if is_name_char(c) {
            (i, name_end(message, i))
        } else {
            i += c.len_utf8();
            continue;
        };
        let name = &message[start..end];
        let after = &message[end..];
        if c == '$' {
            if name.len() > 1 {
                names.push(name);
            }
        } else if after.starts_with("()")
            || (message[..start].ends_with("::") && !after.starts_with('('))
        {
            names.push(name);
        }
        i = end.max(i + c.len_utf8());
    }
    names
}

fn name_end(message: &str, start: usize) -> usize {
    message[start..]
        .find(|c: char| !is_name_char(c))
        .map_or(message.len(), |offset| start + offset)
}

/// Whether `name` appears in `text` as a whole name: not inside a longer
/// name, and (unless it is a `$variable` itself) not as a `$variable`.
fn contains_word(text: &str, name: &str) -> bool {
    text.match_indices(name).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + name.len()..].chars().next();
        let first = name.chars().next().unwrap_or(' ');
        let last = name.chars().next_back().unwrap_or(' ');
        !(is_name_char(first) && before.is_some_and(|c| is_name_char(c) || c == '$'))
            && !(is_name_char(last) && after.is_some_and(is_name_char))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diagnostic(
        line: u32,
        source: &str,
        code: &str,
        severity: DiagnosticSeverity,
        message: &str,
    ) -> Diagnostic {
        let full_line = source == "phpstan";
        Diagnostic {
            range: Range {
                start: Position {
                    line,
                    character: if full_line { 0 } else { 4 },
                },
                end: Position {
                    line,
                    character: if full_line { 1000 } else { 10 },
                },
            },
            severity: Some(severity),
            code: Some(Code::String(code.to_string())),
            source: Some(source.to_string()),
            message: message.to_string().into(),
            ..Default::default()
        }
    }

    fn native(line: u32, code: &str, severity: DiagnosticSeverity, message: &str) -> Diagnostic {
        diagnostic(line, "phpantom", code, severity, message)
    }

    fn phpstan(line: u32, code: &str, message: &str) -> Diagnostic {
        diagnostic(line, "phpstan", code, DiagnosticSeverity::Error, message)
    }

    fn codes(diagnostics: &[Diagnostic]) -> Vec<&str> {
        diagnostics.iter().filter_map(string_code).collect()
    }

    #[test]
    fn every_mapped_identifier_is_documented() {
        let reference = include_str!("../../docs/diagnostics.md");
        for (native, _, _) in EQUIVALENTS {
            assert!(
                reference.contains(&format!("| `{native}` |")),
                "{native} is not a documented diagnostic identifier"
            );
        }
    }

    #[test]
    fn drops_phpstan_report_of_the_same_missing_method() {
        let mut diagnostics = vec![
            native(
                3,
                "unknown_member",
                DiagnosticSeverity::Warning,
                "Method App\\Foo::bar() not found",
            ),
            phpstan(
                3,
                "method.notFound",
                "Call to an undefined method App\\Foo::bar().",
            ),
        ];
        drop_phpstan_duplicates(&mut diagnostics);
        assert_eq!(codes(&diagnostics), ["unknown_member"]);
        assert_eq!(diagnostics[0].severity, Some(DiagnosticSeverity::Error));
    }

    #[test]
    fn keeps_phpstan_report_of_a_different_member_on_the_line() {
        let mut diagnostics = vec![
            native(
                3,
                "unknown_member",
                DiagnosticSeverity::Warning,
                "Method App\\Foo::bar() not found",
            ),
            phpstan(
                3,
                "method.notFound",
                "Call to an undefined method App\\Foo::baz().",
            ),
        ];
        drop_phpstan_duplicates(&mut diagnostics);
        assert_eq!(codes(&diagnostics), ["unknown_member", "method.notFound"]);
        assert_eq!(diagnostics[0].severity, Some(DiagnosticSeverity::Warning));
    }

    #[test]
    fn keeps_phpstan_report_on_another_line() {
        let mut diagnostics = vec![
            native(
                3,
                "unknown_member",
                DiagnosticSeverity::Warning,
                "Method App\\Foo::bar() not found",
            ),
            phpstan(
                4,
                "method.notFound",
                "Call to an undefined method App\\Foo::bar().",
            ),
        ];
        drop_phpstan_duplicates(&mut diagnostics);
        assert_eq!(codes(&diagnostics), ["unknown_member", "method.notFound"]);
    }

    #[test]
    fn keeps_phpstan_report_with_an_unmapped_identifier() {
        let mut diagnostics = vec![
            native(
                3,
                "unknown_member",
                DiagnosticSeverity::Warning,
                "Method App\\Foo::bar() not found",
            ),
            phpstan(
                3,
                "argument.type",
                "Parameter #1 $x of method App\\Foo::bar() expects int, string given.",
            ),
        ];
        drop_phpstan_duplicates(&mut diagnostics);
        assert_eq!(codes(&diagnostics), ["unknown_member", "argument.type"]);
    }

    #[test]
    fn matches_an_argument_by_its_parameter() {
        let mut diagnostics = vec![
            native(
                3,
                "type_mismatch_argument",
                DiagnosticSeverity::Error,
                "Argument 2 ($class) expects class-string<App\\Props>, got string",
            ),
            phpstan(
                3,
                "argument.type",
                "Parameter #1 $item of method App\\Header::props() expects int, string given.",
            ),
            phpstan(
                3,
                "argument.type",
                "Parameter #2 $class of method App\\Header::props() expects class-string<App\\Props>, string given.",
            ),
        ];
        drop_phpstan_duplicates(&mut diagnostics);
        assert_eq!(
            codes(&diagnostics),
            ["type_mismatch_argument", "argument.type"]
        );
        assert!(message_text(&diagnostics[1]).contains("$item"));
    }

    #[test]
    fn matches_a_missing_class_by_name() {
        let mut diagnostics = vec![
            native(
                3,
                "unknown_class",
                DiagnosticSeverity::Warning,
                "Class App\\Missing not found",
            ),
            phpstan(
                3,
                "class.notFound",
                "Instantiated class App\\MissingToo not found.",
            ),
            phpstan(
                3,
                "class.notFound",
                "Instantiated class App\\Missing not found.",
            ),
        ];
        drop_phpstan_duplicates(&mut diagnostics);
        assert_eq!(codes(&diagnostics), ["unknown_class", "class.notFound"]);
        assert!(message_text(&diagnostics[1]).contains("MissingToo"));
    }

    #[test]
    fn matches_an_argument_count_by_the_count() {
        let mut diagnostics = vec![
            native(
                3,
                "argument_count_mismatch",
                DiagnosticSeverity::Error,
                "Expected at least 2 arguments, got 1",
            ),
            phpstan(
                3,
                "arguments.count",
                "Method App\\Foo::bar() invoked with 1 parameter, 2 required.",
            ),
        ];
        drop_phpstan_duplicates(&mut diagnostics);
        assert_eq!(codes(&diagnostics), ["argument_count_mismatch"]);

        let mut diagnostics = vec![
            native(
                3,
                "argument_count_mismatch",
                DiagnosticSeverity::Error,
                "Expected at least 2 arguments, got 1",
            ),
            phpstan(
                3,
                "arguments.count",
                "Function foo invoked with 11 parameters, 2 required.",
            ),
        ];
        drop_phpstan_duplicates(&mut diagnostics);
        assert_eq!(
            codes(&diagnostics),
            ["argument_count_mismatch", "arguments.count"]
        );
    }

    #[test]
    fn returned_array_entry_matches_phpstan_on_the_return_line_only() {
        let mut diagnostic = native(
            5,
            "type_mismatch_return",
            DiagnosticSeverity::Error,
            "Returned array key expects string, got int (key 0)",
        );
        diagnostic.data = Some(serde_json::json!({"returnLineOffset": 2}));
        let nested = phpstan(
            5,
            "return.type",
            "Closure should return int but returns string.",
        );
        let mut diagnostics = vec![
            diagnostic.clone(),
            phpstan(
                3,
                "return.type",
                "Function items should return array<string, mixed> but returns array{int}.",
            ),
            nested.clone(),
        ];

        drop_phpstan_duplicates(&mut diagnostics);
        assert_eq!(diagnostics, [diagnostic, nested]);
    }

    /// Messages both tools print for the same code (PHPStan 2.1 at level 9).
    #[test]
    fn drops_each_phpstan_report_of_a_native_finding() {
        let pairs = [
            (
                "unused_method",
                "Unused method App\\Foo::secret()",
                "method.unused",
                "Method App\\Foo::secret() is unused.",
            ),
            (
                "type_mismatch_return",
                "Return expects int, got \"x\"",
                "return.type",
                "Method App\\Foo::ret() should return int but returns string.",
            ),
            (
                "type_mismatch_argument",
                "Argument 2 ($class) expects class-string<App\\Props>, got string",
                "argument.type",
                "Parameter #2 $class of method App\\Foo::props() expects class-string<App\\Props>, string given.",
            ),
            (
                "unknown_member",
                "Method App\\Foo::missing() not found",
                "method.notFound",
                "Call to an undefined method App\\Foo::missing().",
            ),
            (
                "unknown_member",
                "Property App\\Foo::$nope not found",
                "property.notFound",
                "Access to an undefined property App\\Foo::$nope.",
            ),
            (
                "unknown_member",
                "Constant App\\Foo::NOPE not found",
                "classConstant.notFound",
                "Access to undefined constant App\\Foo::NOPE.",
            ),
            (
                "unknown_member",
                "Method App\\Foo::nostatic() not found",
                "staticMethod.notFound",
                "Call to an undefined static method App\\Foo::nostatic().",
            ),
            (
                "unknown_class",
                "Class App\\Missing not found",
                "class.notFound",
                "Instantiated class App\\Missing not found.",
            ),
            (
                "unknown_function",
                "Function undefined_fn() not found",
                "function.notFound",
                "Function undefined_fn not found.",
            ),
            (
                "unknown_variable",
                "Undefined variable $undefinedVar",
                "variable.undefined",
                "Undefined variable: $undefinedVar",
            ),
            (
                "argument_count_mismatch",
                "Expected 2 arguments, got 1",
                "arguments.count",
                "Method App\\Foo::props() invoked with 1 parameter, 2 required.",
            ),
            (
                "inaccessible_member",
                "Cannot call private method App\\Foo::secret() from outside its declaring class",
                "method.private",
                "Call to private method secret() of class App\\Foo.",
            ),
            (
                "type_mismatch_property",
                "Property App\\Foo::$num expects int, got \"str\"",
                "assign.propertyType",
                "Property App\\Foo::$num (int) does not accept string.",
            ),
            (
                "invalid_readonly_write",
                "Cannot modify readonly property App\\Foo::$ro from outside its declaring class",
                "assign.propertyProtectedSet",
                "Assign to protected(set) property App\\Foo::$ro.",
            ),
            (
                "used_void_result",
                "Result of method App\\Foo::st() is used, but it returns void",
                "staticMethod.void",
                "Result of static method App\\Foo::st() (void) is used.",
            ),
            (
                "unknown_named_argument",
                "Unknown named parameter $extra",
                "argument.unknown",
                "Unknown parameter $extra in call to method App\\Foo::props().",
            ),
        ];
        for (native_code, native_message, phpstan_code, phpstan_message) in pairs {
            let mut diagnostics = vec![
                native(3, native_code, DiagnosticSeverity::Warning, native_message),
                phpstan(3, phpstan_code, phpstan_message),
            ];
            drop_phpstan_duplicates(&mut diagnostics);
            assert_eq!(
                codes(&diagnostics),
                [native_code],
                "{phpstan_code} survived next to {native_code}"
            );
        }
    }

    #[test]
    fn a_variable_does_not_match_a_method_of_the_same_name() {
        assert!(!contains_word(
            "Call to an undefined method Foo::$bar.",
            "bar"
        ));
        assert!(contains_word("Undefined variable: $bar", "$bar"));
        assert!(!contains_word("Undefined variable: $barbaz", "$bar"));
        assert!(contains_word("Function App\\foo not found.", "foo"));
    }

    #[test]
    fn spells_the_names_a_message_mentions() {
        assert_eq!(spelled_names("Property App\\Foo::$bar not found"), ["$bar"]);
        assert_eq!(spelled_names("Constant App\\Foo::BAR not found"), ["BAR"]);
        assert_eq!(spelled_names("Function App\\foo() not found"), ["foo"]);
        assert_eq!(spelled_names("Class App\\Foo not found"), ["App\\Foo"]);
        assert!(spelled_names("Return expects int, got string").is_empty());
    }

    #[test]
    fn leaves_a_set_without_phpstan_alone() {
        let mut diagnostics = vec![native(
            3,
            "unknown_member",
            DiagnosticSeverity::Warning,
            "Method Foo::bar() not found",
        )];
        drop_phpstan_duplicates(&mut diagnostics);
        assert_eq!(diagnostics.len(), 1);
    }
}
