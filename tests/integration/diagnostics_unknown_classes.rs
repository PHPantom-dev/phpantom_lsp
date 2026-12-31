#[cfg(test)]
mod tests {
    use crate::common::message_text;
    use phpantom_lsp::Backend;
    use tower_lsp_server::gen_lsp_types::*;

    use crate::common::collect_diagnostics_with;

    /// Helper: parse a file and collect unknown-class diagnostics.
    fn collect(backend: &Backend, content: &str) -> Vec<Diagnostic> {
        collect_diagnostics_with(backend, content, Backend::collect_unknown_class_diagnostics)
    }

    /// A capitalised docblock tag is read as an annotation class, but one
    /// with no class behind it (`@Given`, `@SuppressWarnings`) is not an
    /// error: tools define tags like these without declaring a class.
    #[test]
    fn unresolved_annotation_is_not_reported() {
        let backend = Backend::new_test();
        let content = r#"<?php
namespace App;

/**
 * @Given there is a user
 * @SuppressWarnings(PHPMD.StaticAccess)
 */
function f(): void {}
"#;
        let diags = collect(&backend, content);
        assert!(
            diags.is_empty(),
            "{:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    /// PHP class names are case-insensitive (B25): `new stdclass()` and
    /// `extends \pdo` refer to the built-in classes and must not be
    /// flagged as unknown.
    #[test]
    fn no_false_positive_for_differently_cased_class() {
        let mut stubs = std::collections::HashMap::new();
        stubs.insert("stdClass", "<?php class stdClass {}");
        let backend = Backend::new_test_with_stubs(stubs);

        let content = r#"<?php
$a = new stdclass();
$b = new STDCLASS();
"#;

        let diags = collect(&backend, content);
        assert!(
            diags.is_empty(),
            "Expected no unknown-class diagnostics for differently-cased stdClass, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    /// When a vendor class exists in the classmap,
    /// `collect_unknown_class_diagnostics` must NOT flag it as unknown.
    /// This simulates the IDE scenario where the classmap is loaded
    /// during init and then a file referencing vendor classes is opened.
    #[test]
    fn no_false_positive_for_classmap_vendor_class() {
        let dir = tempfile::tempdir().expect("tempdir");

        // Write a vendor class file that the classmap points to.
        let vendor_class_path = dir.path().join("vendor/filament/src/Panel.php");
        std::fs::create_dir_all(vendor_class_path.parent().unwrap()).unwrap();
        std::fs::write(
            &vendor_class_path,
            r#"<?php
namespace Filament;

class Panel {
    public function default(): static { return $this; }
}
"#,
        )
        .unwrap();

        // Create a backend with workspace root and classmap entry.
        let backend = Backend::new_test_with_workspace(dir.path().to_path_buf(), vec![]);
        backend.fqn_uri_index().write().insert(
            "Filament\\Panel".to_string(),
            crate::common::file_uri(&vendor_class_path),
        );

        // Open a file that uses the vendor class via a use-import.
        let content = r#"<?php
namespace App\Providers;

use Filament\Panel;

class MyProvider {
    public function panel(Panel $panel): Panel
    {
        return $panel->default();
    }
}
"#;

        let diags = collect(&backend, content);
        let unknown_class_diags: Vec<_> = diags
            .iter()
            .filter(|d| message_text(&d.message).contains("not found"))
            .collect();

        assert!(
            unknown_class_diags.is_empty(),
            "Expected no unknown-class diagnostics for classmap vendor classes, got: {:?}",
            unknown_class_diags
                .iter()
                .map(|d| &d.message)
                .collect::<Vec<_>>()
        );
    }

    // ── Basic detection ─────────────────────────────────────────────────

    #[test]
    fn flags_unknown_class_in_new_expression() {
        let backend = Backend::new_test();
        let content = "<?php\nnamespace App;\n\nnew UnknownThing();\n";

        let diags = collect(&backend, content);
        assert!(
            diags
                .iter()
                .any(|d| message_text(&d.message).contains("UnknownThing")),
            "expected diagnostic for UnknownThing, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn flags_unknown_class_in_type_hint() {
        let backend = Backend::new_test();
        let content = "<?php\nnamespace App;\n\nfunction foo(MissingClass $x): void {}\n";

        let diags = collect(&backend, content);
        assert!(
            diags
                .iter()
                .any(|d| message_text(&d.message).contains("MissingClass")),
            "expected diagnostic for MissingClass, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn flags_unknown_fqn_class() {
        let backend = Backend::new_test();
        let content = "<?php\nnew \\Some\\Missing\\FqnClass();\n";

        let diags = collect(&backend, content);
        assert!(
            diags
                .iter()
                .any(|d| message_text(&d.message).contains("Some\\Missing\\FqnClass")),
            "expected diagnostic for FqnClass, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    // ── No false positives ──────────────────────────────────────────────

    #[test]
    fn no_diagnostic_for_local_class() {
        let backend = Backend::new_test();
        let content = "<?php\nnamespace App;\n\nclass Foo {}\n\nnew Foo();\n";

        let diags = collect(&backend, content);
        assert!(
            !diags
                .iter()
                .any(|d| message_text(&d.message).contains("Foo")),
            "should not flag local class Foo, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn no_diagnostic_for_imported_class() {
        let backend = Backend::new_test();

        // Register the dependency class in a separate file so that
        // find_or_load_class can resolve it via the fqn_uri_index + uri_classes_index.
        let dep_uri = "file:///vendor/laravel/Request.php";
        let dep_content = "<?php\nnamespace Illuminate\\Http;\n\nclass Request {}\n";
        backend.update_ast(dep_uri, dep_content);
        {
            let mut idx = backend.fqn_uri_index().write();
            idx.insert("Illuminate\\Http\\Request".to_string(), dep_uri.to_string());
        }

        let content = "<?php\nnamespace App;\n\nuse Illuminate\\Http\\Request;\n\nnew Request();\n";

        let diags = collect(&backend, content);
        assert!(
            !diags
                .iter()
                .any(|d| message_text(&d.message).contains("Request")),
            "should not flag imported class Request, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn no_diagnostic_for_self_static_parent() {
        let backend = Backend::new_test();
        let content = concat!(
            "<?php\n",
            "namespace App;\n",
            "class Base {}\n",
            "class Child extends Base {\n",
            "    public function foo(): self { return $this; }\n",
            "    public function bar(): static { return $this; }\n",
            "    public function baz(): void { parent::baz(); }\n",
            "}\n",
        );

        let diags = collect(&backend, content);
        assert!(
            !diags.iter().any(|d| {
                message_text(&d.message).contains("self not found")
                    || message_text(&d.message).contains("static not found")
                    || message_text(&d.message).contains("parent not found")
            }),
            "should not flag self/static/parent, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn no_diagnostic_for_stub_class() {
        use std::collections::HashMap;

        let mut stubs = HashMap::new();
        stubs.insert(
            "Exception",
            "<?php\nclass Exception {\n    public function getMessage(): string {}\n}\n",
        );
        let backend = Backend::new_test_with_stubs(stubs);
        let content = "<?php\nnew \\Exception();\n";

        let diags = collect(&backend, content);
        assert!(
            !diags
                .iter()
                .any(|d| message_text(&d.message).contains("Exception")),
            "should not flag stub class Exception, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn no_diagnostic_for_same_namespace_class() {
        let backend = Backend::new_test();
        let uri_dep = "file:///dep.php";
        let content_dep = "<?php\nnamespace App;\n\nclass Helper {}\n";
        backend.update_ast(uri_dep, content_dep);

        // Register in fqn_uri_index so same-namespace lookup works.
        {
            let mut idx = backend.fqn_uri_index().write();
            idx.insert("App\\Helper".to_string(), uri_dep.to_string());
        }

        let content = "<?php\nnamespace App;\n\nnew Helper();\n";

        let diags = collect(&backend, content);
        assert!(
            !diags
                .iter()
                .any(|d| message_text(&d.message).contains("Helper")),
            "should not flag same-namespace class Helper, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    // ── Diagnostic metadata ─────────────────────────────────────────────

    #[test]
    fn diagnostic_has_warning_severity() {
        let backend = Backend::new_test();
        let content = "<?php\nnamespace App;\n\nnew Ghost();\n";

        let diags = collect(&backend, content);
        let ghost_diag = diags
            .iter()
            .find(|d| message_text(&d.message).contains("Ghost"))
            .expect("should have diagnostic for Ghost");
        assert_eq!(ghost_diag.severity, Some(DiagnosticSeverity::Warning));
    }

    #[test]
    fn diagnostic_has_code_and_source() {
        let backend = Backend::new_test();
        let content = "<?php\nnamespace App;\n\nnew Ghost();\n";

        let diags = collect(&backend, content);
        let ghost_diag = diags
            .iter()
            .find(|d| message_text(&d.message).contains("Ghost"))
            .expect("should have diagnostic for Ghost");
        assert_eq!(
            ghost_diag.code,
            Some(Code::String("unknown_class".to_string()))
        );
        assert_eq!(ghost_diag.source, Some("phpantom".to_string()));
    }

    #[test]
    fn diagnostic_range_covers_class_name() {
        let backend = Backend::new_test();
        // "<?php\nnamespace App;\n\nnew Ghost();\n"
        //  line 3: "new Ghost();"
        //  "new " = 4 chars, "Ghost" starts at col 4, ends at col 9
        let content = "<?php\nnamespace App;\n\nnew Ghost();\n";

        let diags = collect(&backend, content);
        let ghost_diag = diags
            .iter()
            .find(|d| message_text(&d.message).contains("Ghost"))
            .expect("should have diagnostic for Ghost");

        // The range should be on line 3 and cover "Ghost" (5 chars).
        assert_eq!(ghost_diag.range.start.line, 3);
        assert_eq!(ghost_diag.range.end.line, 3);
        let width = ghost_diag.range.end.character - ghost_diag.range.start.character;
        assert_eq!(width, 5, "range should cover 'Ghost' (5 chars)");
    }

    // ── No diagnostic for global class without namespace ────────────────

    #[test]
    fn no_diagnostic_for_global_class_without_namespace() {
        let backend = Backend::new_test();
        let uri_dep = "file:///dep.php";
        let content_dep = "<?php\nclass GlobalHelper {}\n";
        backend.update_ast(uri_dep, content_dep);

        {
            let mut idx = backend.fqn_uri_index().write();
            idx.insert("GlobalHelper".to_string(), uri_dep.to_string());
        }

        let content = "<?php\nnew GlobalHelper();\n";

        let diags = collect(&backend, content);
        assert!(
            !diags
                .iter()
                .any(|d| message_text(&d.message).contains("GlobalHelper")),
            "should not flag global class without namespace, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    // ── Template parameters ─────────────────────────────────────────

    #[test]
    fn no_diagnostic_for_template_parameter() {
        let backend = Backend::new_test();
        let content = concat!(
            "<?php\n",
            "namespace App;\n",
            "\n",
            "/**\n",
            " * @template TValue\n",
            " * @template TKey\n",
            " */\n",
            "class Collection {\n",
            "    /**\n",
            "     * @param callable(TValue, TKey): mixed $callback\n",
            "     * @return TValue\n",
            "     */\n",
            "    public function first(callable $callback): mixed { return null; }\n",
            "}\n",
        );

        let diags = collect(&backend, content);
        assert!(
            !diags
                .iter()
                .any(|d| message_text(&d.message).contains("TValue")),
            "should not flag @template param TValue, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
        assert!(
            !diags
                .iter()
                .any(|d| message_text(&d.message).contains("TKey")),
            "should not flag @template param TKey, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn no_diagnostic_for_method_level_template() {
        let backend = Backend::new_test();
        let content = concat!(
            "<?php\n",
            "namespace App;\n",
            "\n",
            "class Util {\n",
            "    /**\n",
            "     * @template T\n",
            "     * @param T $value\n",
            "     * @return T\n",
            "     */\n",
            "    public function identity(mixed $value): mixed { return $value; }\n",
            "}\n",
        );

        let diags = collect(&backend, content);
        assert!(
            !diags
                .iter()
                .any(|d| message_text(&d.message).contains("T not found")),
            "should not flag method-level @template param T, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn no_diagnostic_for_method_tag_inline_template() {
        let backend = Backend::new_test();
        let content = concat!(
            "<?php\n",
            "namespace App;\n",
            "\n",
            "/**\n",
            " * @method TVal get<TVal of mixed>(TVal $default)\n",
            " */\n",
            "class Box {}\n",
        );

        let diags = collect(&backend, content);
        assert!(
            !diags
                .iter()
                .any(|d| message_text(&d.message).contains("TVal")),
            "should not flag a @method tag's own inline template param, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn type_alias_parameters_are_not_classes_but_the_rest_of_the_alias_is() {
        let backend = Backend::new_test();
        let content = concat!(
            "<?php\n",
            "namespace App;\n",
            "\n",
            "/**\n",
            " * @phpstan-type Pair<TKey of array-key, TItem of MissingBound> array<TKey, TItem|MissingItem>\n",
            " */\n",
            "class Box {}\n",
        );

        let messages: Vec<String> = collect(&backend, content)
            .iter()
            .map(|d| message_text(&d.message).to_string())
            .collect();
        assert_eq!(messages.len(), 2, "got: {messages:?}");
        assert!(messages[0].contains("MissingBound"), "got: {messages:?}");
        assert!(messages[1].contains("MissingItem"), "got: {messages:?}");
    }

    #[test]
    fn named_array_key_is_not_a_class() {
        let backend = Backend::new_test();
        let content = concat!(
            "<?php\n",
            "namespace App;\n",
            "\n",
            "class Box {\n",
            "    /** @var class-string-map<TClass of MissingBound, TClass> */\n",
            "    public array $map = [];\n",
            "}\n",
        );

        let messages: Vec<String> = collect(&backend, content)
            .iter()
            .map(|d| message_text(&d.message).to_string())
            .collect();
        assert_eq!(messages.len(), 1, "got: {messages:?}");
        assert!(messages[0].contains("MissingBound"), "got: {messages:?}");
    }

    // ── Multiple unknown classes in one file ────────────────────────────

    #[test]
    fn flags_multiple_unknown_classes() {
        let backend = Backend::new_test();
        let content = "<?php\nnamespace App;\n\nnew Alpha();\nnew Beta();\n";

        let diags = collect(&backend, content);
        assert!(
            diags
                .iter()
                .any(|d| message_text(&d.message).contains("Alpha")),
            "expected diagnostic for Alpha"
        );
        assert!(
            diags
                .iter()
                .any(|d| message_text(&d.message).contains("Beta")),
            "expected diagnostic for Beta"
        );
    }

    // ── Type alias suppression ──────────────────────────────────────

    #[test]
    fn no_diagnostic_for_phpstan_type_alias() {
        let backend = Backend::new_test();
        let content = concat!(
            "<?php\n",
            "namespace App;\n",
            "\n",
            "/**\n",
            " * @phpstan-type UserData array{name: string, email: string}\n",
            " * @phpstan-type StatusInfo array{code: int, label: string}\n",
            " */\n",
            "class TypeAliasDemo {\n",
            "    /** @return UserData */\n",
            "    public function getData(): array { return []; }\n",
            "\n",
            "    /** @return StatusInfo */\n",
            "    public function getStatus(): array { return []; }\n",
            "}\n",
        );

        let diags = collect(&backend, content);
        assert!(
            !diags
                .iter()
                .any(|d| message_text(&d.message).contains("UserData")),
            "should not flag @phpstan-type alias UserData, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
        assert!(
            !diags
                .iter()
                .any(|d| message_text(&d.message).contains("StatusInfo")),
            "should not flag @phpstan-type alias StatusInfo, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn no_diagnostic_for_imported_type_alias() {
        let backend = Backend::new_test();

        // Source class with the alias definition.
        let dep_uri = "file:///dep.php";
        let dep_content = concat!(
            "<?php\n",
            "namespace Lib;\n",
            "\n",
            "/**\n",
            " * @phpstan-type Score int<0, 100>\n",
            " */\n",
            "class Scoring {}\n",
        );
        backend.update_ast(dep_uri, dep_content);
        {
            let mut idx = backend.fqn_uri_index().write();
            idx.insert("Lib\\Scoring".to_string(), dep_uri.to_string());
        }

        let content = concat!(
            "<?php\n",
            "namespace App;\n",
            "\n",
            "use Lib\\Scoring;\n",
            "\n",
            "/**\n",
            " * @phpstan-import-type Score from Scoring\n",
            " */\n",
            "class Consumer {\n",
            "    /** @return Score */\n",
            "    public function getScore(): int { return 42; }\n",
            "}\n",
        );

        let diags = collect(&backend, content);
        assert!(
            !diags
                .iter()
                .any(|d| message_text(&d.message).contains("Score")),
            "should not flag @phpstan-import-type alias Score, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn no_diagnostic_for_imported_type_alias_with_two_leading_spaces() {
        // The `@phpstan-import-type` tag is written with two spaces after
        // the asterisk (the style found in real vendor code).  The tag
        // must still register the alias so the `@param` reference to it is
        // not flagged as an unknown class.
        let backend = Backend::new_test();

        let dep_uri = "file:///dep.php";
        let dep_content = concat!(
            "<?php\n",
            "namespace Lib;\n",
            "\n",
            "/**\n",
            " * @phpstan-type Score int<0, 100>\n",
            " */\n",
            "class Scoring {}\n",
        );
        backend.update_ast(dep_uri, dep_content);
        {
            let mut idx = backend.fqn_uri_index().write();
            idx.insert("Lib\\Scoring".to_string(), dep_uri.to_string());
        }

        let content = concat!(
            "<?php\n",
            "namespace App;\n",
            "\n",
            "use Lib\\Scoring;\n",
            "\n",
            "/**\n",
            " *  @phpstan-import-type Score from Scoring\n",
            " */\n",
            "class Consumer {\n",
            "    /** @param Score $score */\n",
            "    public function setScore(int $score): void {}\n",
            "}\n",
        );

        let diags = collect(&backend, content);
        assert!(
            !diags
                .iter()
                .any(|d| message_text(&d.message).contains("Score")),
            "should not flag two-space @phpstan-import-type alias Score, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn no_diagnostic_for_type_alias_with_covariant_generic_param() {
        let backend = Backend::new_test();
        let content = concat!(
            "<?php\n",
            "namespace App\\Resource;\n",
            "\n",
            "/**\n",
            " * @phpstan-type ColumnSchema array{name: string, type: string}\n",
            " */\n",
            "trait HasColumns {\n",
            "    /** @param array<int, covariant ColumnSchema> $columns */\n",
            "    public function setColumns($columns): void {}\n",
            "}\n",
        );

        let diags = collect(&backend, content);
        assert!(
            !diags
                .iter()
                .any(|d| message_text(&d.message).contains("ColumnSchema")),
            "should not flag @phpstan-type alias ColumnSchema used with covariant keyword, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    // ── Attributes ──────────────────────────────────────────────────

    fn unknown_class_messages(diags: &[Diagnostic]) -> Vec<String> {
        diags
            .iter()
            .map(|d| message_text(&d.message).to_string())
            .filter(|m| m.contains("not found"))
            .collect()
    }

    /// `JetBrains\PhpStorm` attributes are used without requiring the
    /// package that declares them; the embedded stubs declare them.
    #[test]
    fn phpstorm_attribute_resolves_through_stubs() {
        let backend = Backend::new_test_with_full_stubs();
        let content = concat!(
            "<?php\n",
            "namespace App;\n",
            "\n",
            "use JetBrains\\PhpStorm\\Pure;\n",
            "\n",
            "#[\\JetBrains\\PhpStorm\\Deprecated(reason: 'Use newFunction()', since: '8.1')]\n",
            "function oldFunction(): void {}\n",
            "\n",
            "#[Pure]\n",
            "function pureFunction(): int { return 1; }\n",
        );

        let diags = collect(&backend, content);
        assert_eq!(unknown_class_messages(&diags), Vec::<String>::new());
    }

    #[test]
    fn resolvable_attributes_are_not_reported() {
        let backend = Backend::new_test_with_full_stubs();
        backend.update_ast(
            "file:///vendor/acme/src/AsEventListener.php",
            "<?php\nnamespace Acme\\Event;\n\n#[\\Attribute]\nclass AsEventListener {}\n",
        );
        let content = concat!(
            "<?php\n",
            "namespace App;\n",
            "\n",
            "use Acme\\Event\\AsEventListener;\n",
            "\n",
            "#[\\Attribute]\n",
            "class Local {}\n",
            "\n",
            "#[Local, \\Acme\\Event\\AsEventListener]\n",
            "class Demo {\n",
            "    #[AsEventListener(identifier: 'test')]\n",
            "    #[\\Override]\n",
            "    public function handle(): void {}\n",
            "}\n",
        );

        let diags = collect(&backend, content);
        assert_eq!(unknown_class_messages(&diags), Vec::<String>::new());
    }

    /// A missing import or a misspelled name makes PHP resolve the
    /// attribute to a class that does not exist, so it never takes effect.
    #[test]
    fn unresolved_attributes_are_reported() {
        let backend = Backend::new_test_with_full_stubs();
        backend.update_ast(
            "file:///vendor/acme/src/AsEventListener.php",
            "<?php\nnamespace Acme\\Event;\n\n#[\\Attribute]\nclass AsEventListener {}\n",
        );
        let content = concat!(
            "<?php\n",
            "namespace App;\n",
            "\n",
            "#[CompletelyUnknownAttribute]\n",
            "class Test {\n",
            "    #[AsEventListener(identifier: 'test')]\n",
            "    #[\\Acme\\Event\\AsEventListner]\n",
            "    public function handle(): void {}\n",
            "}\n",
        );

        let diags = collect(&backend, content);
        assert_eq!(
            unknown_class_messages(&diags),
            vec![
                "Class App\\CompletelyUnknownAttribute not found",
                "Class App\\AsEventListener not found",
                "Class Acme\\Event\\AsEventListner not found",
            ]
        );
    }

    /// Class names in an attribute's arguments are checked like any other.
    #[test]
    fn unresolved_class_in_attribute_argument_is_reported() {
        let backend = Backend::new_test_with_full_stubs();
        let content = concat!(
            "<?php\n",
            "namespace App;\n",
            "\n",
            "#[\\Attribute]\n",
            "class Handles { public function __construct(string $class) {} }\n",
            "\n",
            "#[Handles(Missing::class)]\n",
            "class Demo {}\n",
        );

        let diags = collect(&backend, content);
        assert_eq!(
            unknown_class_messages(&diags),
            vec!["Class App\\Missing not found"]
        );
    }

    // ── Docblock description text suppression ───────────────────────

    #[test]
    fn no_diagnostic_for_tag_in_description_text() {
        let backend = Backend::new_test();
        let content = concat!(
            "<?php\n",
            "namespace App;\n",
            "\n",
            "class Demo {\n",
            "    /**\n",
            "     * Caught exceptions are filtered out of @throws suggestions.\n",
            "     *\n",
            "     * @throws \\RuntimeException\n",
            "     */\n",
            "    public function risky(): void {}\n",
            "\n",
            "    /**\n",
            "     * Called method's @throws propagate to the caller.\n",
            "     */\n",
            "    public function delegated(): void {}\n",
            "}\n",
        );

        let diags = collect(&backend, content);
        assert!(
            !diags
                .iter()
                .any(|d| message_text(&d.message).contains("suggestions")),
            "should not flag 'suggestions' from description text, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
        assert!(
            !diags
                .iter()
                .any(|d| message_text(&d.message).contains("propagate")),
            "should not flag 'propagate' from description text, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn no_diagnostic_for_emdash_after_tag_in_description() {
        let backend = Backend::new_test();
        let content = concat!(
            "<?php\n",
            "namespace App;\n",
            "\n",
            "class Demo {\n",
            "    /**\n",
            "     * Broken multi-line @return \u{2014} base `static` is recovered.\n",
            "     */\n",
            "    public function broken(): void {}\n",
            "}\n",
        );

        let diags = collect(&backend, content);
        assert!(
            !diags
                .iter()
                .any(|d| message_text(&d.message).contains('\u{2014}')),
            "should not flag em-dash from description text, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn no_diagnostic_for_string_literal_in_conditional_return() {
        let backend = Backend::new_test();
        let content = concat!(
            "<?php\n",
            "namespace App;\n",
            "\n",
            "class Mapper {\n",
            "    /**\n",
            "     * @return ($signature is \"foo\" ? Pen : Marker)\n",
            "     */\n",
            "    public function map(string $signature): Pen|Marker {\n",
            "        return new Pen();\n",
            "    }\n",
            "}\n",
            "class Pen {}\n",
            "class Marker {}\n",
        );

        let diags = collect(&backend, content);
        assert!(
            !diags
                .iter()
                .any(|d| message_text(&d.message).contains("\"foo\"")),
            "should not flag string literal '\"foo\"' as unknown class, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn no_diagnostic_for_single_quoted_literal_in_conditional_return() {
        let backend = Backend::new_test();
        let content = concat!(
            "<?php\n",
            "namespace App;\n",
            "\n",
            "class Mapper {\n",
            "    /**\n",
            "     * @return ($sig is 'bar' ? Pen : Marker)\n",
            "     */\n",
            "    public function map(string $sig): Pen|Marker {\n",
            "        return new Pen();\n",
            "    }\n",
            "}\n",
            "class Pen {}\n",
            "class Marker {}\n",
        );

        let diags = collect(&backend, content);
        assert!(
            !diags
                .iter()
                .any(|d| message_text(&d.message).contains("bar not found")),
            "should not flag single-quoted literal as unknown class, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn no_diagnostic_for_numeric_literal_in_conditional_return() {
        let backend = Backend::new_test();
        let content = concat!(
            "<?php\n",
            "namespace App;\n",
            "\n",
            "class Mapper {\n",
            "    /**\n",
            "     * @return ($count is 0 ? EmptyList : FullList)\n",
            "     */\n",
            "    public function get(int $count): EmptyList|FullList {\n",
            "        return new EmptyList();\n",
            "    }\n",
            "}\n",
            "class EmptyList {}\n",
            "class FullList {}\n",
        );

        let diags = collect(&backend, content);
        assert!(
            !diags.iter().any(|d| message_text(&d.message).contains("0")),
            "should not flag numeric literal as unknown class, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn no_diagnostic_for_covariant_variance_annotation() {
        let backend = Backend::new_test();
        let content = concat!(
            "<?php\n",
            "namespace App;\n",
            "\n",
            "class Collection {}\n",
            "class Customer {}\n",
            "class Contact {}\n",
            "\n",
            "class Repo {\n",
            "    /**\n",
            "     * @return Collection<int, covariant array{customer: Customer, contact: Contact|null}>\n",
            "     */\n",
            "    public function getAll(): Collection {\n",
            "        return new Collection();\n",
            "    }\n",
            "}\n",
        );

        let diags = collect(&backend, content);
        assert!(
            !diags
                .iter()
                .any(|d| message_text(&d.message).contains("covariant")),
            "should not flag 'covariant array' as unknown class, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn no_diagnostic_for_contravariant_variance_annotation() {
        let backend = Backend::new_test();
        let content = concat!(
            "<?php\n",
            "namespace App;\n",
            "\n",
            "class Handler {}\n",
            "\n",
            "class Processor {\n",
            "    /**\n",
            "     * @param Consumer<contravariant Handler> $consumer\n",
            "     */\n",
            "    public function run($consumer): void {}\n",
            "}\n",
            "class Consumer {}\n",
        );

        let diags = collect(&backend, content);
        assert!(
            !diags
                .iter()
                .any(|d| message_text(&d.message).contains("contravariant")),
            "should not flag 'contravariant Handler' as unknown class, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn no_false_positive_for_by_reference_param() {
        let backend = Backend::new_test();
        let content = concat!(
            "<?php\n",
            "namespace App;\n",
            "\n",
            "class Sorter {\n",
            "    /** @param array<int> &$data */\n",
            "    public function sort(array &$data, string $direction): void {}\n",
            "}\n",
        );

        let diags = collect(&backend, content);
        assert!(
            !diags
                .iter()
                .any(|d| message_text(&d.message).contains("$data")),
            "by-reference @param &$data must not be flagged as unknown class, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn no_false_positive_for_namespaced_constant() {
        // Standalone namespaced constant access (e.g. `\PHPStan\PHP_VERSION_ID`)
        // is a ConstantAccess in the parser, not a class reference.  It must
        // not produce an "unknown class" diagnostic.
        let backend = Backend::new_test();
        let content = concat!(
            "<?php\n",
            "namespace App\\Console;\n",
            "\n",
            "function check(): int {\n",
            "    return \\PHPStan\\PHP_VERSION_ID;\n",
            "}\n",
        );

        let diags = collect(&backend, content);
        assert!(
            !diags
                .iter()
                .any(|d| message_text(&d.message).contains("PHPStan")),
            "namespaced constant \\PHPStan\\PHP_VERSION_ID must not be flagged as unknown class, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn no_false_positive_for_star_wildcard_in_generic() {
        // PHPStan `*` wildcards in generic positions (e.g.
        // `Relation<TRelatedModel, *, *>`) must not cause the entire
        // type string to be reported as an unknown class.
        let backend = Backend::new_test();
        let content = concat!(
            "<?php\n",
            "namespace App;\n",
            "\n",
            "class Relation {}\n",
            "\n",
            "class Foo {\n",
            "    /**\n",
            "     * @param Relation<string, *, *>|string \\$relation\n",
            "     * @return void\n",
            "     */\n",
            "    public function bar($relation): void {}\n",
            "}\n",
        );

        let diags = collect(&backend, content);
        // The `Relation` class is defined locally — no diagnostic expected.
        // Before the fix, the entire `Relation<string, *, *>|string` was
        // emitted as a single ClassReference and flagged as unknown.
        assert!(
            diags.is_empty(),
            "Star wildcards in generic positions must not cause false unknown_class diagnostics, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn no_false_positive_for_int_mask_members() {
        // `int-mask<A|B>` / `int-mask-of<A>` name the int constants that make
        // up a bitmask, not classes.
        let backend = Backend::new_test();
        let content = concat!(
            "<?php\n",
            "\n",
            "class Matcher {\n",
            "    public const UNMATCHED_AS_NULL = 512;\n",
            "\n",
            "    /** @var int-mask<PREG_OFFSET_CAPTURE | PREG_PATTERN_ORDER | self::UNMATCHED_AS_NULL> */\n",
            "    private int $flags = 0;\n",
            "\n",
            "    /**\n",
            "     * @param int-mask<PREG_OFFSET_CAPTURE, PREG_PATTERN_ORDER> \\$flags\n",
            "     * @return int-mask-of<self::UNMATCHED_AS_NULL>\n",
            "     */\n",
            "    public function match(int $flags): int { return $flags; }\n",
            "}\n",
        );

        let diags = collect(&backend, content);
        assert!(
            diags.is_empty(),
            "int-mask members are int constants, not classes, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn no_false_positive_for_constants_in_docblock_types() {
        // `Missing` and `MISSING` are the control: the same positions still
        // report a name that is neither a class nor a constant.
        let backend = Backend::new_test_with_full_stubs();
        let content = r#"<?php
namespace Lib {
    const IMPORTED = 3;
}
namespace Demo {
    use const Lib\IMPORTED;
    use const Lib\IMPORTED as ALIASED;

    const UP = 1;
    const DOWN = 2;

    /**
     * @param UP|DOWN $own
     * @param PHP_OS|\PHP_INT_MAX $builtin
     * @param IMPORTED|ALIASED|\Demo\UP $imported
     * @param Missing|MISSING|\Demo\ABSENT $unknown
     * @return array<string, UP|DOWN>
     */
    function f($own, $builtin, $imported, $unknown) { return []; }
}
"#;

        let diags = collect(&backend, content);
        let messages: Vec<_> = diags.iter().map(|d| message_text(&d.message)).collect();
        assert_eq!(
            messages,
            [
                "Class Demo\\Missing not found",
                "Class Demo\\MISSING not found",
                "Class Demo\\ABSENT not found",
            ]
        );
    }

    #[test]
    fn constant_does_not_hide_a_missing_class_outside_a_bare_docblock_type() {
        // Code, a type hint, and a type with arguments or a member can only
        // name a class, whatever constants exist.
        let backend = Backend::new_test();
        let content = r#"<?php
const LIMIT = 1;

/**
 * @param LIMIT<int> $a
 * @param LIMIT::FOO $b
 */
function f($a, $b, LIMIT $c) { return new LIMIT(); }
"#;

        let diags = collect(&backend, content);
        let messages: Vec<_> = diags.iter().map(|d| message_text(&d.message)).collect();
        assert_eq!(messages, ["Class LIMIT not found"; 4]);
    }

    // ── No-namespace file tests ─────────────────────────────────────────

    #[test]
    fn diagnostic_when_namespaced_class_in_uri_classes_index() {
        // Reproduces issue #59: when `Carbon\Carbon` is already parsed
        // and in the uri_classes_index, `find_or_load_class("Carbon")` must NOT
        // match it — the bare name is a global-scope lookup.  Without
        // the fix the no-namespace fallback at step 3 resolves the bare
        // name to the namespaced class, suppressing the diagnostic.
        let backend = Backend::new_test();

        // Parse the dependency so Carbon\Carbon is in the uri_classes_index.
        let uri_dep = "file:///vendor/carbon.php";
        let content_dep = "<?php\nnamespace Carbon;\n\nclass Carbon {}\n";
        backend.update_ast(uri_dep, content_dep);
        {
            let mut idx = backend.fqn_uri_index().write();
            idx.insert("Carbon\\Carbon".to_string(), uri_dep.to_string());
        }

        let content = "<?php\n\nfunction () {\n    return Carbon::now();\n};\n";

        let diags = collect(&backend, content);
        assert!(
            diags
                .iter()
                .any(|d| message_text(&d.message).contains("Carbon")),
            "expected unknown-class diagnostic for Carbon even when Carbon\\Carbon is in uri_classes_index, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn diagnostic_for_unknown_class_in_no_namespace_file() {
        // In a file without a namespace, an unresolved class name should
        // still produce a diagnostic.
        let backend = Backend::new_test();
        let content = "<?php\n\nnew Request();\n";

        let diags = collect(&backend, content);
        assert!(
            diags
                .iter()
                .any(|d| message_text(&d.message).contains("Request")),
            "expected unknown-class diagnostic for Request in no-namespace file, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn diagnostic_for_unknown_static_class_in_no_namespace_file() {
        // Reproduces issue #59: `Carbon::now()` in a file without a
        // namespace should emit a diagnostic for unresolved `Carbon`.
        let backend = Backend::new_test();
        let content = "<?php\n\nfunction () {\n    return Carbon::now();\n};\n";

        let diags = collect(&backend, content);
        assert!(
            diags
                .iter()
                .any(|d| message_text(&d.message).contains("Carbon")),
            "expected unknown-class diagnostic for Carbon in no-namespace file, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn no_diagnostic_for_imported_class_in_no_namespace_file() {
        // A `use` statement in a no-namespace file should suppress the
        // diagnostic, just like in a namespaced file.
        let backend = Backend::new_test();

        // Register the class so it can be found.
        let uri_dep = "file:///carbon.php";
        let content_dep = "<?php\nnamespace Carbon;\n\nclass Carbon {}\n";
        backend.update_ast(uri_dep, content_dep);
        {
            let mut idx = backend.fqn_uri_index().write();
            idx.insert("Carbon\\Carbon".to_string(), uri_dep.to_string());
        }

        let content =
            "<?php\n\nuse Carbon\\Carbon;\n\nfunction () {\n    return Carbon::now();\n};\n";

        let diags = collect(&backend, content);
        assert!(
            !diags
                .iter()
                .any(|d| message_text(&d.message).contains("Carbon")),
            "should not flag imported Carbon class, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn no_diagnostic_for_multiline_grouped_imports() {
        let backend = Backend::new_test();

        let uri_dep = "file:///services.php";
        let content_dep = concat!(
            "<?php\n",
            "namespace Project\\CatalogIndex\\Services\\Validation;\n",
            "class ComplementsScenarioValidation {}\n",
            "class ProductByModelValidation {}\n",
        );
        backend.update_ast(uri_dep, content_dep);
        {
            let mut idx = backend.fqn_uri_index().write();
            idx.insert(
                "Project\\CatalogIndex\\Services\\Validation\\ComplementsScenarioValidation"
                    .to_string(),
                uri_dep.to_string(),
            );
            idx.insert(
                "Project\\CatalogIndex\\Services\\Validation\\ProductByModelValidation".to_string(),
                uri_dep.to_string(),
            );
        }

        let content = concat!(
            "<?php\n",
            "namespace Project\\CatalogIndex\\Controllers;\n\n",
            "use Project\\CatalogIndex\\Services\\Validation\\{\n",
            "    ComplementsScenarioValidation,\n",
            "    ProductByModelValidation\n",
            "};\n\n",
            "class ProductController {\n",
            "    public function test(ComplementsScenarioValidation $a): ProductByModelValidation {\n",
            "        return new ProductByModelValidation();\n",
            "    }\n",
            "}\n",
        );

        let diags = collect(&backend, content);
        assert!(
            !diags.iter().any(|d| message_text(&d.message)
                .contains("ComplementsScenarioValidation")
                || message_text(&d.message).contains("ProductByModelValidation")),
            "should not flag classes imported via multiline grouped use, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn no_diagnostic_for_global_class_via_fqn_uri_index_lazy_load() {
        // A global-namespace class (like Mockery) that is discovered by
        // `scan_autoload_files` and placed in fqn_uri_index — but NOT yet
        // parsed into uri_classes_index — should be lazily loaded via Phase 0 of
        // find_or_load_class and suppress the diagnostic.
        let dir = tempfile::tempdir().expect("failed to create temp dir");
        let dep_path = dir.path().join("Mockery.php");
        std::fs::write(&dep_path, "<?php\nclass Mockery {}\n").expect("failed to write temp file");
        let dep_uri = crate::common::file_uri(&dep_path);

        let backend = Backend::new_test();

        // Only populate fqn_uri_index (simulating scan_autoload_files).
        // Do NOT call update_ast for the dependency — it must be lazily
        // parsed by find_or_load_class Phase 0.
        {
            let mut idx = backend.fqn_uri_index().write();
            idx.insert("Mockery".to_string(), dep_uri);
        }

        let content = concat!(
            "<?php\n",
            "namespace Tests\\Feature;\n",
            "\n",
            "use Mockery;\n",
            "\n",
            "class ApiTest {\n",
            "    public function test(): void {\n",
            "        Mockery::mock();\n",
            "    }\n",
            "}\n",
        );

        let diags = collect(&backend, content);
        assert!(
            !diags
                .iter()
                .any(|d| message_text(&d.message).contains("Mockery")),
            "should not flag Mockery resolved via fqn_uri_index lazy load, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    /// A hyphenated PHPDoc spelling no keyword covers is a pseudo-type, not a
    /// class — PHP identifiers cannot contain `-`, so there is nothing to
    /// report as missing.
    #[test]
    fn no_unknown_class_for_an_unmodelled_pseudo_type_spelling() {
        let backend = Backend::new_test_with_stubs(std::collections::HashMap::new());

        let content = r#"<?php
namespace App;

/**
 * @param pure-callable $callback
 * @param decimal-int-string $value
 * @return non-null-mixed
 */
function takesPseudoTypes($callback, $value) { return 1; }
"#;

        let diags = collect(&backend, content);
        assert!(
            diags.is_empty(),
            "pseudo-type spellings must not be reported as missing classes, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    /// PHPStan reads its hyphenated pseudo-types in any casing, and
    /// `pure-Closure` is how Psalm's documentation spells that one.
    #[test]
    fn no_unknown_class_for_a_capitalised_pseudo_type_spelling() {
        let backend = Backend::new_test_with_stubs(std::collections::HashMap::new());

        let content = r#"<?php
namespace App;

/**
 * @param pure-Closure(): string $a
 * @param pure-Closure $b
 * @param Pure-Callable $c
 * @param Pure-Missing $d
 */
function takesPseudoTypes($a, $b, $c, $d): void {}
"#;

        let diags = collect(&backend, content);
        let messages: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();
        assert_eq!(messages.len(), 1, "got {messages:?}");
        assert!(messages[0].contains("Pure-Missing"), "got {messages:?}");
    }

    /// PHP has no `resource`, `integer`, or `number` type declaration: it
    /// reads each as a class name, and so does PHPantom, rather than
    /// accepting a docblock-only pseudo-type where a native type is
    /// written.
    #[test]
    fn a_phpdoc_only_pseudo_type_written_as_a_native_hint_is_reported() {
        let backend = Backend::new_test_with_stubs(std::collections::HashMap::new());

        let content = r#"<?php
function takesResource(resource $value): void {}
function takesInteger(integer $value): void {}
function givesNumber(): number { return 1; }
"#;

        let diags = collect(&backend, content);
        let messages: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();
        assert_eq!(diags.len(), 3, "got {messages:?}");
        for name in ["resource", "integer", "number"] {
            assert!(
                messages.iter().any(|m| m.contains(name)),
                "`{name}` should be reported, got {messages:?}"
            );
        }
    }

    /// Every type PHP does support natively stays unreported, in whatever
    /// casing it was written, since those are reserved keywords.
    #[test]
    fn native_type_hints_are_not_reported() {
        let backend = Backend::new_test_with_stubs(std::collections::HashMap::new());

        let content = r#"<?php
function f(int $a, float $b, string $c, bool $d, array $e, object $g, callable $h): void {}
function g(iterable $a, mixed $b, null|int $c, false|int $d, true|int $e): void {}
function h(): never { exit(1); }
function i(INT $a, Iterable $b, ARRAY $c): void {}
class Holder {
    public function j(): static { return $this; }
    public function k(): self { return $this; }
}
"#;

        let diags = collect(&backend, content);
        assert!(
            diags.is_empty(),
            "got {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    /// Unquoted array keys in string interpolation (`"$data[code]"`)
    /// are string keys, not class references. Closes #352.
    #[test]
    fn no_false_positive_for_unquoted_array_key_in_string_interpolation() {
        let backend = Backend::new_test_with_stubs(std::collections::HashMap::new());

        let content = r#"<?php
namespace App;

class Report
{
    /** @param array{code: string, label: string} $data */
    public function line(array $data): string
    {
        return "code: $data[code] label: $data[label]";
    }
}
"#;

        let diags = collect(&backend, content);
        assert!(
            diags.is_empty(),
            "unquoted array keys in string interpolation must not be flagged, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    /// `"${data}"` names the variable `$data`, so neither the name nor a
    /// quoted offset after it is a class reference.
    #[test]
    fn no_false_positive_for_dollar_brace_string_interpolation() {
        let backend = Backend::new_test_with_stubs(std::collections::HashMap::new());

        let content = r#"<?php
namespace App;

class Report
{
    /** @param array{code: string, label: string} $data */
    public function line(array $data): string
    {
        return "code: ${data['code']} label: ${data['label']}";
    }
}
"#;

        let diags = collect(&backend, content);
        assert!(
            diags.is_empty(),
            "a ${{}} interpolation must not be flagged, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    /// `@see ShortWidget as a potential shorter name` suggests a name; it
    /// does not reference one, so the class need not exist.
    #[test]
    fn no_false_positive_for_see_naming_suggestion() {
        let backend = Backend::new_test_with_stubs(std::collections::HashMap::new());

        let content = r#"<?php
namespace App;

class Widget
{
    /**
     * @see ShortWidget as a potential shorter name
     */
    public function longName(): string
    {
        return 'widget';
    }
}
"#;

        let diags = collect(&backend, content);
        assert!(
            diags.is_empty(),
            "a @see naming suggestion must not be flagged, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    /// A global function written the explicit way carries a backslash
    /// between the `!` and the name. The negated-guard scan has to step
    /// over it, or an early-return guard reads as an un-negated one and
    /// protects the `return;` instead of everything after it.
    #[test]
    fn a_negated_fully_qualified_class_exists_guard_protects_the_code_after_it() {
        let backend = Backend::new_test();

        let content = r#"<?php
namespace App;

class Consumer
{
    public function run(): void
    {
        if (!\class_exists('Vendor\\Optional\\GeneratedConfig')) {
            return;
        }

        echo \Vendor\Optional\GeneratedConfig::$configDir;
    }
}
"#;

        let diags = collect(&backend, content);
        assert!(
            diags.is_empty(),
            "the guarded use must not be flagged, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    /// The guard's reach is found by scanning for the `}` that closes the
    /// enclosing scope. A `}` written inside a comment is not that brace,
    /// so the guard has to keep reaching past it.
    #[test]
    fn a_brace_in_a_comment_does_not_cut_a_guard_short() {
        let backend = Backend::new_test();

        let content = r#"<?php
namespace App;

class Consumer
{
    public function run(): void
    {
        if (!\class_exists('Vendor\\Optional\\GeneratedConfig')) {
            return;
        }

        // A closing brace } in a line comment.
        /* and one } in a block comment. */
        echo \Vendor\Optional\GeneratedConfig::$configDir;
    }
}
"#;

        let diags = collect(&backend, content);
        assert!(
            diags.is_empty(),
            "the guarded use must not be flagged, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    /// A `use` import is scoped to the `namespace` block that declares it,
    /// so the same short name in a sibling block names that block's class.
    #[test]
    fn an_import_does_not_apply_in_another_namespace_block() {
        let backend = Backend::new_test();

        let content = r#"<?php
namespace X {
    class Foo { public function onlyX(): void {} }
}
namespace A {
    use X\Foo;
    function a(): void { (new Foo)->onlyX(); }
}
namespace B {
    function b(): void { (new Foo)->onlyX(); }
}
"#;

        let diags = collect(&backend, content);
        let messages: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();
        assert_eq!(
            messages,
            vec!["Class B\\Foo not found"],
            "only block B's `Foo` is unknown"
        );
    }
}
