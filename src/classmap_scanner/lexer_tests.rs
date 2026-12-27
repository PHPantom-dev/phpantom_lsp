use super::*;

// ── find_classes unit tests ──────────────────────────────────────

#[test]
fn simple_class() {
    let content = b"<?php\nclass Foo {}";
    assert_eq!(find_classes(content), vec!["Foo"]);
}

#[test]
fn namespaced_class() {
    let content = b"<?php\nnamespace App\\Models;\nclass User {}";
    assert_eq!(find_classes(content), vec!["App\\Models\\User"]);
}

#[test]
fn multiple_declarations() {
    let content = br"<?php
namespace App;

class Foo {}
interface Bar {}
trait Baz {}
enum Status {}
";
    assert_eq!(
        find_classes(content),
        vec!["App\\Foo", "App\\Bar", "App\\Baz", "App\\Status"]
    );
}

#[test]
fn class_in_comment_ignored() {
    let content = br"<?php
// class Fake {}
/* class AlsoFake {} */
class Real {}
";
    assert_eq!(find_classes(content), vec!["Real"]);
}

#[test]
fn class_in_string_ignored() {
    let content = br#"<?php
$x = "class Fake {}";
$y = 'class AlsoFake {}';
class Real {}
"#;
    assert_eq!(find_classes(content), vec!["Real"]);
}

#[test]
fn no_classes() {
    let content = b"<?php\necho 'hello';";
    assert!(find_classes(content).is_empty());
}

#[test]
fn enum_with_type() {
    let content = b"<?php\nenum Status: int { case Active = 1; }";
    assert_eq!(find_classes(content), vec!["Status"]);
}

#[test]
fn class_constant_not_treated_as_declaration() {
    let content = b"<?php\n$x = SomeClass::class;\nclass Real {}";
    assert_eq!(find_classes(content), vec!["Real"]);
}

#[test]
fn php_attribute() {
    let content = br"<?php
#[Attribute]
class MyAttribute {}
";
    assert_eq!(find_classes(content), vec!["MyAttribute"]);
}

#[test]
fn heredoc() {
    let content = br"<?php
$x = <<<EOT
class Fake {}
EOT;
class Real {}
";
    assert_eq!(find_classes(content), vec!["Real"]);
}

#[test]
fn nowdoc() {
    let content = br"<?php
$x = <<<'EOT'
class Fake {}
EOT;
class Real {}
";
    assert_eq!(find_classes(content), vec!["Real"]);
}

#[test]
fn property_access_class_ignored() {
    let content = br"<?php
namespace Foo;
if ($node->class instanceof Name) {
}
";
    assert!(find_classes(content).is_empty());
}

#[test]
fn nullsafe_property_access_class_ignored() {
    let content = br"<?php
namespace Foo;
if ($node?->class instanceof Name) {
}
";
    assert!(find_classes(content).is_empty());
}

#[test]
fn real_class_not_affected_by_property_access() {
    let content = br"<?php
namespace Foo;
class Real {}
if ($node->class instanceof Name) {
}
";
    assert_eq!(find_classes(content), vec!["Foo\\Real"]);
}

#[test]
fn anonymous_class_ignored() {
    let content = br"<?php
$x = new class extends Foo {};
class Real {}
";
    assert_eq!(find_classes(content), vec!["Real"]);
}

#[test]
fn anonymous_class_implements_ignored() {
    let content = br"<?php
$x = new class implements Bar {};
class Real {}
";
    assert_eq!(find_classes(content), vec!["Real"]);
}

#[test]
fn hash_comment_not_confused_with_attribute() {
    let content = br"<?php
# This is a comment with class keyword
class Real {}
";
    assert_eq!(find_classes(content), vec!["Real"]);
}

#[test]
fn multiple_namespaces() {
    let content = br"<?php
namespace First;
class A {}
namespace Second;
class B {}
";
    assert_eq!(find_classes(content), vec!["First\\A", "Second\\B"]);
}

#[test]
fn global_namespace_after_named() {
    // namespace; with no name resets to global
    let content = br"<?php
namespace Foo;
class A {}
namespace;
class B {}
";
    // When `namespace;` is encountered with no name, the namespace
    // becomes empty (global).
    assert_eq!(find_classes(content), vec!["Foo\\A", "B"]);
}

#[test]
fn escaped_string_does_not_leak() {
    let content = br#"<?php
$x = "escaped \" class Fake {}";
class Real {}
"#;
    assert_eq!(find_classes(content), vec!["Real"]);
}

#[test]
fn escaped_single_quote_string_does_not_leak() {
    let content = br"<?php
$x = 'escaped \' class Fake {}';
class Real {}
";
    assert_eq!(find_classes(content), vec!["Real"]);
}

#[test]
fn block_comment_with_star() {
    let content = br"<?php
/**
 * class Fake {}
 */
class Real {}
";
    assert_eq!(find_classes(content), vec!["Real"]);
}

#[test]
fn empty_content() {
    assert!(find_classes(b"").is_empty());
}

#[test]
fn no_keyword_quick_rejection() {
    let content = b"<?php\necho 'hello world';";
    assert!(find_classes(content).is_empty());
}

#[test]
fn flexible_heredoc_php73() {
    // PHP 7.3+ allows the closing identifier to be indented
    let content = br"<?php
$x = <<<EOT
    class Fake {}
    EOT;
class Real {}
";
    assert_eq!(find_classes(content), vec!["Real"]);
}

// ── find_symbols unit tests ─────────────────────────────────────

#[test]
fn symbols_simple_function() {
    let content = b"<?php\nfunction helper(): void {}";
    let result = find_symbols(content);
    assert_eq!(result.functions, vec!["helper"]);
    assert!(result.classes.is_empty());
    assert!(result.constants.is_empty());
}

#[test]
fn symbols_namespaced_function() {
    let content = b"<?php\nnamespace App\\Helpers;\nfunction helper(): void {}";
    let result = find_symbols(content);
    assert_eq!(result.functions, vec!["App\\Helpers\\helper"]);
}

#[test]
fn symbols_closure_not_captured() {
    let content = b"<?php\n$fn = function () { return 1; };";
    let result = find_symbols(content);
    assert!(result.functions.is_empty());
}

#[test]
fn use_function_not_captured() {
    let content =
        b"<?php\nnamespace App\\Cache;\nuse function is_array;\nuse function array_map;\n";
    let result = find_symbols(content);
    assert!(
        result.functions.is_empty(),
        "use function statements should not appear as functions: {:?}",
        result.functions
    );
}

#[test]
fn use_const_not_captured() {
    let content = b"<?php\nnamespace App\\Config;\nuse const PHP_EOL;\n";
    let result = find_symbols(content);
    assert!(
        result.constants.is_empty(),
        "use const statements should not appear as constants: {:?}",
        result.constants
    );
}

#[test]
fn symbols_method_not_captured() {
    let content = br"<?php
class Foo {
    public function bar(): void {}
}
";
    let result = find_symbols(content);
    assert_eq!(result.classes, vec!["Foo"]);
    assert!(
        result.functions.is_empty(),
        "methods should not appear as functions: {:?}",
        result.functions
    );
}

#[test]
fn symbols_define_single_quote() {
    let content = b"<?php\ndefine('MY_CONST', 42);";
    let result = find_symbols(content);
    assert_eq!(result.constants, vec!["MY_CONST"]);
}

#[test]
fn symbols_define_double_quote() {
    let content = b"<?php\ndefine(\"APP_VERSION\", '1.0');";
    let result = find_symbols(content);
    assert_eq!(result.constants, vec!["APP_VERSION"]);
}

#[test]
fn symbols_top_level_const() {
    let content = b"<?php\nconst FOO = 'bar';";
    let result = find_symbols(content);
    assert_eq!(result.constants, vec!["FOO"]);
}

#[test]
fn symbols_namespaced_const() {
    let content = b"<?php\nnamespace App;\nconst VERSION = '1.0';";
    let result = find_symbols(content);
    assert_eq!(result.constants, vec!["App\\VERSION"]);
}

#[test]
fn symbols_class_const_not_captured() {
    let content = br"<?php
class Config {
    const MAX = 100;
    public function foo(): void {}
}
";
    let result = find_symbols(content);
    assert_eq!(result.classes, vec!["Config"]);
    assert!(
        result.constants.is_empty(),
        "class constants should not be captured: {:?}",
        result.constants
    );
    assert!(
        result.functions.is_empty(),
        "methods should not be captured: {:?}",
        result.functions
    );
}

#[test]
fn symbols_mixed_file() {
    let content = br#"<?php
namespace App\Utils;

class Helper {}
interface Renderable {}

function formatDate(): string { return ''; }
function parseJson(): array { return []; }

define('APP_NAME', 'MyApp');
const DEBUG = true;
"#;
    let result = find_symbols(content);
    assert_eq!(
        result.classes,
        vec!["App\\Utils\\Helper", "App\\Utils\\Renderable"]
    );
    assert_eq!(
        result.functions,
        vec!["App\\Utils\\formatDate", "App\\Utils\\parseJson"]
    );
    assert!(
        result.constants.contains(&"APP_NAME".to_string()),
        "should find define(): {:?}",
        result.constants
    );
    assert!(
        result.constants.contains(&"App\\Utils\\DEBUG".to_string()),
        "should find namespaced const: {:?}",
        result.constants
    );
}

#[test]
fn symbols_function_in_comment_ignored() {
    let content = b"<?php\n// function notReal(): void {}\nfunction real(): void {}";
    let result = find_symbols(content);
    assert_eq!(result.functions, vec!["real"]);
}

#[test]
fn symbols_function_named_int() {
    let content = br#"<?php
declare(strict_types=1);
namespace Psl\Type;
function int(): TypeInterface
{
    static $instance = new Internal\IntType();
    return $instance;
}
"#;
    let result = find_symbols(content);
    assert_eq!(result.functions, vec!["Psl\\Type\\int"]);
}

#[test]
fn symbols_define_in_string_ignored() {
    let content = b"<?php\n$s = \"define('NOT_REAL', 1);\";";
    let result = find_symbols(content);
    assert!(result.constants.is_empty());
}

#[test]
fn symbols_braced_namespace() {
    let content = br"<?php
namespace Foo {
    class A {}
    function helper(): void {}
    const BAR = 1;
}
namespace Baz {
    class B {}
    function other(): void {}
}
";
    let result = find_symbols(content);
    assert_eq!(result.classes, vec!["Foo\\A", "Baz\\B"]);
    assert_eq!(result.functions, vec!["Foo\\helper", "Baz\\other"]);
    assert_eq!(result.constants, vec!["Foo\\BAR"]);
}

#[test]
fn symbols_function_with_parenthesized_return() {
    // Ensure `function` keyword followed by `(` is treated as closure.
    let content = b"<?php\n$f = function(int $x): int { return $x; };";
    let result = find_symbols(content);
    assert!(result.functions.is_empty());
}

#[test]
fn symbols_define_in_block_comment_ignored() {
    let content = b"<?php\n/* define('NOPE', 1); */\ndefine('YES', 2);";
    let result = find_symbols(content);
    assert_eq!(result.constants, vec!["YES"]);
}

#[test]
fn symbols_empty_content() {
    let result = find_symbols(b"");
    assert!(result.classes.is_empty());
    assert!(result.functions.is_empty());
    assert!(result.constants.is_empty());
}

#[test]
fn symbols_no_php_symbols() {
    let result = find_symbols(b"<?php\n$x = 1 + 2;\necho $x;");
    assert!(result.classes.is_empty());
    assert!(result.functions.is_empty());
    assert!(result.constants.is_empty());
}

#[test]
fn symbols_heredoc_skipped() {
    let content = br#"<?php
$s = <<<EOT
function fakeFunc(): void {}
define('FAKE', 1);
class FakeClass {}
EOT;
function realFunc(): void {}
"#;
    let result = find_symbols(content);
    assert_eq!(result.functions, vec!["realFunc"]);
    assert!(result.classes.is_empty());
    assert!(result.constants.is_empty());
}

#[test]
fn symbols_function_behind_a_function_exists_guard() {
    let content = br"<?php
if (! function_exists('public_path')) {
    function public_path($path = ''): string
    {
        return app()->publicPath($path);
    }
} else {
    function fallback() {}
}
";
    let result = find_symbols(content);
    assert_eq!(result.functions, vec!["public_path", "fallback"]);
}

#[test]
fn symbols_function_in_a_braced_namespace_block() {
    let content = br"<?php
namespace App {
    if (PHP_VERSION_ID < 80000) {
        function polyfill() {}
    }
}
";
    let result = find_symbols(content);
    assert_eq!(result.functions, vec!["App\\polyfill"]);
}

#[test]
fn symbols_methods_and_nested_functions_are_not_functions() {
    let content = br"<?php
if (true) {
    class Foo { public function method() { if (true) { function nested() {} } } }
    $a = new class(1) { public function anon() {} };
    $b = new class{ public function anon2() {} };
    $c = function () { function inClosure() {} };
}
function outer() { function inner() {} }
function after() {}
";
    let result = find_symbols(content);
    assert_eq!(result.functions, vec!["outer", "after"]);
}

// ── find_class_headers unit tests ────────────────────────────────

fn headers(content: &[u8]) -> Vec<(String, Vec<String>)> {
    find_class_headers(content)
        .classes
        .into_iter()
        .map(|h| (h.fqn, h.parents))
        .collect()
}

fn header(fqn: &str, parents: &[&str]) -> (String, Vec<String>) {
    (
        fqn.to_string(),
        parents.iter().map(|p| p.to_string()).collect(),
    )
}

#[test]
fn headers_resolve_parents_through_namespace_and_imports() {
    let content = br"<?php
namespace App\Models;

use Vendor\Base\Model;
use Vendor\Contracts\{Arrayable, Jsonable as Json};
use function Vendor\helper;

class User extends Model implements Arrayable, Json, \Countable, HasName, Sub\Thing
{
    use SomeTrait;
}
";
    assert_eq!(
        headers(content),
        vec![header(
            "App\\Models\\User",
            &[
                "Vendor\\Base\\Model",
                "Vendor\\Contracts\\Arrayable",
                "Vendor\\Contracts\\Jsonable",
                "Countable",
                "App\\Models\\HasName",
                "App\\Models\\Sub\\Thing",
            ],
        )]
    );
}

#[test]
fn headers_resolve_a_qualified_name_through_its_first_segment() {
    let content = br"<?php
namespace App;
use Vendor\Contracts;
use Vendor\Lib as L;
interface Foo extends Contracts\Bar, L\Baz, namespace\Qux {}
";
    assert_eq!(
        headers(content),
        vec![header(
            "App\\Foo",
            &["Vendor\\Contracts\\Bar", "Vendor\\Lib\\Baz", "App\\Qux"],
        )]
    );
}

#[test]
fn headers_read_a_backed_enum_and_classes_without_parents() {
    let content = br"<?php
namespace App;
enum Status: string implements HasLabel {}
final class Plain {}
abstract class Base
    extends Root
    implements
        First,
        Second
{
}
";
    assert_eq!(
        headers(content),
        vec![
            header("App\\Status", &["App\\HasLabel"]),
            header("App\\Plain", &[]),
            header("App\\Base", &["App\\Root", "App\\First", "App\\Second"]),
        ]
    );
}

#[test]
fn headers_scope_imports_to_their_namespace() {
    let content = br"<?php
namespace One {
    use Vendor\Base;
    class A extends Base {}
}
namespace Two {
    class B extends Base {}
}
";
    assert_eq!(
        headers(content),
        vec![
            header("One\\A", &["Vendor\\Base"]),
            header("Two\\B", &["Two\\Base"]),
        ]
    );
}

#[test]
fn headers_ignore_closure_captures_and_trait_uses() {
    let content = br"<?php
namespace App;
$f = function () use ($x) { return $x; };
class Uses extends Base
{
    use Base;
    public function run() { return function () use ($y) {}; }
}
class Later extends Other {}
";
    assert_eq!(
        headers(content),
        vec![
            header("App\\Uses", &["App\\Base"]),
            header("App\\Later", &["App\\Other"]),
        ]
    );
}

#[test]
fn headers_list_the_method_names_a_file_declares() {
    let content = br"<?php
/**
 * @method static Builder whereActive(bool $on)
 * @method int count()
 */
class Model
{
    public function &byReference() {}
    public static function create(): static { return function () {}; }
    public function scopePublished($query) {}
    abstract protected function hook(): void;
}
function helper() {}
";
    assert_eq!(
        find_class_headers(content).methods,
        vec![
            "whereActive",
            "count",
            "byReference",
            "create",
            "Published",
            "scopePublished",
            "hook",
        ]
    );
}

// ── class_alias() in the full-scan ───────────────────────────────

#[test]
fn class_alias_names_are_found() {
    let content = br#"<?php
namespace core;

class url {}

class_alias(url::class, \moodle_url::class);
class_alias(url::class, Relative::class);
class_alias('core\url', 'string_alias');
class_alias("core\\url", "Double\\Quoted");
class_alias(url::class, __NAMESPACE__ . '\Joined');
class_alias(alias: Named::class, class: url::class);
\CLASS_ALIAS(url::class, Shouted::class, false);
if (!class_exists('guarded')) {
    class_alias(url::class, 'guarded');
}
"#;
    let result = find_symbols(content);
    assert_eq!(
        result.class_aliases,
        vec![
            "moodle_url",
            "core\\Relative",
            "string_alias",
            "Double\\Quoted",
            "core\\Joined",
            "core\\Named",
            "core\\Shouted",
            "guarded",
        ]
    );
    assert_eq!(result.classes, vec!["core\\url"]);
}

#[test]
fn class_alias_names_resolve_through_imports() {
    let content = br#"<?php
namespace App;

use Vendor\Legacy\OldName;
use Vendor\Legacy as Old, Vendor\Other\{Grouped, Renamed as Moved};
use function Vendor\Legacy\OldFunction;
use const Vendor\Legacy\OldConstant;

$capture = function () use ($x) {};

class NewName {}

class_alias(NewName::class, OldName::class);
class_alias(NewName::class, Old\Nested::class);
class_alias(NewName::class, Grouped::class);
class_alias(NewName::class, Moved::class);
class_alias(NewName::class, OldFunction::class);
class_alias(NewName::class, 'OldName');

namespace Other;

class_alias(\App\NewName::class, OldName::class);
"#;
    let result = find_symbols(content);
    assert_eq!(
        result.class_aliases,
        vec![
            "Vendor\\Legacy\\OldName",
            "Vendor\\Legacy\\Nested",
            "Vendor\\Other\\Grouped",
            "Vendor\\Other\\Renamed",
            "App\\OldFunction",
            "OldName",
            "Other\\OldName",
        ]
    );
    assert_eq!(
        find_classes_and_headers(content).class_aliases,
        result.class_aliases,
        "the class scan reads aliases the same way"
    );
}

#[test]
fn class_alias_calls_in_bodies_and_with_dynamic_names_are_skipped() {
    let content = br#"<?php
class Holder {
    public function register(): void {
        class_alias(self::class, 'in_method');
    }
}
function register_alias(): void {
    class_alias(Holder::class, 'in_function');
}
class_alias(Holder::class, $name);
class_alias(Holder::class, 'prefix_' . $name);
class_alias(Holder::class, self::class);
$x = 'class_alias(Holder::class, "in_string");';
class_alias(Holder::class, 'after_all');
"#;
    let result = find_symbols(content);
    assert_eq!(result.class_aliases, vec!["after_all"]);
    assert_eq!(result.functions, vec!["register_alias"]);
}

#[test]
fn psr4_scanner_reads_no_class_aliases() {
    let content = b"<?php\nclass Foo {}\nclass_alias(Foo::class, 'Bar');";
    assert_eq!(find_classes(content), vec!["Foo"]);
}

#[test]
fn class_scan_aliases_are_read_from_files_that_spell_the_name() {
    let content = b"<?php\nnamespace App;\nclass Foo {}\nCLASS_ALIAS(Foo::class, 'Bar');";
    assert_eq!(find_classes_and_headers(content).class_aliases, vec!["Bar"]);

    let content = b"<?php\nnamespace App;\nclass Foo { private $class_name; }";
    assert!(find_classes_and_headers(content).class_aliases.is_empty());
}

// ── global variables ─────────────────────────────────────────────

fn globals_of(content: &[u8]) -> crate::classmap_scanner::GlobalNames {
    find_symbols_and_globals(content).globals
}

#[test]
fn a_global_statement_imports_its_variables() {
    let globals =
        globals_of(b"<?php\nfunction f() {\n    global $CFG, $DB;\n    global $$dynamic;\n}\n");
    assert_eq!(globals.imported, vec!["$CFG", "$DB"]);
    assert!(globals.assigned.is_empty());
}

#[test]
fn global_this_imports_nothing() {
    let globals = globals_of(b"<?php\nfunction f() {\n    global $this, $thisOne;\n}\n");
    assert_eq!(globals.imported, vec!["$thisOne"]);
}

#[test]
fn a_top_level_assignment_may_write_a_global() {
    let globals = globals_of(
        b"<?php\n$CFG = new stdClass();\nif (true) {\n    $SITE ??= null;\n    $x .= 'a';\n}\n$a == $b;\n$c => 1;\n$d <= 2;\n$e->f = 3;\n",
    );
    assert_eq!(globals.assigned, vec!["$CFG", "$SITE", "$x"]);
}

#[test]
fn a_body_assigns_only_what_the_file_imports() {
    let globals = globals_of(
        b"<?php\nclass Page {\n    public function init($OUTPUT = null) {\n        global $OUTPUT;\n        $OUTPUT = $this->renderer();\n        $local = 1;\n    }\n}\nfunction g($param = 1) { $param = 2; }\n",
    );
    assert_eq!(globals.imported, vec!["$OUTPUT"]);
    assert_eq!(globals.assigned, vec!["$OUTPUT"]);
}

#[test]
fn a_global_named_again_is_listed_once() {
    let globals = globals_of(
        b"<?php\n$b = 1;\n$a = 2;\n$b = 3;\nfunction f() {\n    global $y, $x, $y;\n    $x = 1;\n    $a = 1;\n}\nfunction g() {\n    global $x;\n    $x = 2;\n}\n",
    );
    assert_eq!(globals.imported, vec!["$y", "$x"]);
    assert_eq!(globals.assigned, vec!["$b", "$a", "$x"]);
}

#[test]
fn a_file_of_top_level_code_alone_is_read() {
    let globals = globals_of(b"<?php\n$CFG = new stdClass();\n");
    assert_eq!(globals.assigned, vec!["$CFG"]);
}

// ── Spellings PHP accepts ────────────────────────────────────────

/// Check the names every scan reads from `source` against `classes`,
/// `functions` and `constants`, and those against the parser, so that the
/// scans and the index that replaces them agree.
#[track_caller]
fn assert_declares(source: &str, classes: &[&str], functions: &[&str], constants: &[&str]) {
    let backend = crate::Backend::new_test();
    let fqn = |namespace: Option<&str>, name: &str| match namespace {
        Some(namespace) => format!("{namespace}\\{name}"),
        None => name.to_string(),
    };
    let parsed_classes: Vec<String> =
        crate::Backend::parse_php_versioned_with_namespaces(source, None)
            .iter()
            .filter(|(class, _)| !class.name.starts_with("__anonymous"))
            .map(|(class, namespace)| fqn(namespace.as_deref(), &class.name))
            .collect();
    let parsed_functions: Vec<String> = backend
        .parse_functions(source)
        .iter()
        .map(|function| fqn(function.namespace.as_deref(), &function.name))
        .collect();
    let parsed_constants: Vec<String> = backend
        .parse_defines(source)
        .into_iter()
        .map(|(name, _, _)| name)
        .collect();
    assert_eq!(parsed_classes, classes, "parsed classes of {source}");
    assert_eq!(parsed_functions, functions, "parsed functions of {source}");
    assert_eq!(parsed_constants, constants, "parsed constants of {source}");

    let content = source.as_bytes();
    let symbols = find_symbols(content);
    assert_eq!(symbols.classes, classes, "full scan of {source}");
    assert_eq!(symbols.functions, functions, "full scan of {source}");
    assert_eq!(symbols.constants, constants, "full scan of {source}");
    assert_eq!(find_classes(content), classes, "class scan of {source}");
    let headers: Vec<String> = find_class_headers(content)
        .classes
        .into_iter()
        .map(|class| class.fqn)
        .collect();
    assert_eq!(headers, classes, "header scan of {source}");
}

#[test]
fn names_outside_ascii_are_read_whole() {
    assert_declares(
        "<?php namespace Café; class Démo {} function été() {} const Ö = 1;",
        &["Café\\Démo"],
        &["Café\\été"],
        &["Café\\Ö"],
    );
    // The truncated name is a class of its own.
    assert_declares("<?php namespace Caf; class D {}", &["Caf\\D"], &[], &[]);
    // A keyword that only ends such a name is none.
    assert_declares("<?php éclass(1); class Real {}", &["Real"], &[], &[]);
}

#[test]
fn keywords_are_read_in_any_case() {
    for (source, class) in [
        ("<?php NAMESPACE Shop; class Product {}", "Shop\\Product"),
        ("<?php Namespace Shop { Class Product {} }", "Shop\\Product"),
        ("<?php CLASS Example {}", "Example"),
        ("<?php Interface Example {}", "Example"),
        ("<?php TRAIT Example {}", "Example"),
        ("<?php Enum Example {}", "Example"),
    ] {
        assert_declares(source, &[class], &[], &[]);
    }
    assert_declares("<?php FUNCTION run() {}", &[], &["run"], &[]);
    assert_declares("<?php CONST A = 1;", &[], &[], &["A"]);
    assert_declares("<?php DEFINE('A', 1);", &[], &[], &["A"]);
    assert_eq!(
        headers(b"<?php USE Lib\\Base; class A EXTENDS Base IMPLEMENTS I {}"),
        vec![header("A", &["Lib\\Base", "I"])]
    );
}

#[test]
fn comments_may_stand_wherever_whitespace_may() {
    assert_declares(
        "<?php namespace/**/Shop; class/**/Commented {} class // why\n Other {} class # why\n Third {}",
        &["Shop\\Commented", "Shop\\Other", "Shop\\Third"],
        &[],
        &[],
    );
    assert_declares(
        "<?php function/**/run() {} const/**/A/**/=/**/1; define/**/(/**/'B', 2);",
        &[],
        &["run"],
        &["A", "B"],
    );
    assert_eq!(
        headers(b"<?php use/**/Lib\\Base/**/as/**/B; class A/**/extends/**/B {}"),
        vec![header("A", &["Lib\\Base"])]
    );
}

#[test]
fn functions_returning_a_reference_are_read() {
    assert_declares(
        "<?php function &getRef() {} function & spaced() {} $f = function &() {}; function last() {}",
        &[],
        &["getRef", "spaced", "last"],
        &[],
    );
}

#[test]
fn every_constant_of_a_statement_is_read() {
    assert_declares(
        "<?php const A = 1, B = [1, 2], C = 'x, Y = 1;', D = foo(1, 2) /* , E = 1 */, F = <<<T\n , G = 1;\n T, H = 2; class Real { const I = 1, J = 2; }",
        &["Real"],
        &[],
        &["A", "B", "C", "D", "F", "H"],
    );
}

#[test]
fn keywords_used_as_names_declare_nothing() {
    for source in [
        "<?php namespace App; enum Kind { case Class; case Namespace; case Function; const INTERFACE = 1; const NAMESPACE = 'x'; } class After {}",
        "<?php namespace App; class Kind { function class() {} function namespace() { return $this->namespace; } } class After {}",
    ] {
        assert_declares(source, &["App\\Kind", "App\\After"], &[], &[]);
    }
    assert_declares(
        "<?php namespace App; use Lib\\Enum as Suit; use Trait\\Class as Other; class After extends Enum implements Suit {}",
        &["App\\After"],
        &[],
        &[],
    );
    assert_declares(
        "<?php #[Define('X')] class A {} $a = new Define('Y'); \\define('Z', 1);",
        &["A"],
        &[],
        &["Z"],
    );
    assert_declares(
        "<?php use Lib\\{function enum as a, const B, Enum as C}; function real() {}",
        &[],
        &["real"],
        &[],
    );
}

#[test]
fn text_outside_php_tags_declares_nothing() {
    assert_declares(
        "<h1>Class Schedule</h1> don't <?php class Real {} // note ?>\n<p>Function of it's Interface For</p>\n<?= 1 ?> Trait List <?php function real() {}",
        &["Real"],
        &["real"],
        &[],
    );
    assert!(find_classes(b"Class Schedule").is_empty());
    assert_declares(
        "<?php class Real {} __HALT_COMPILER(); class Data {}",
        &["Real"],
        &[],
        &[],
    );
}

#[test]
fn code_may_follow_a_heredoc_label() {
    assert_declares(
        "<?php $a = [<<<END\n class Fake {}\n ENDS\n END]; class Real {}",
        &["Real"],
        &[],
        &[],
    );
    assert_eq!(
        find_classes("<?php $a = <<<Été\n class Fake {}\n Été; class Real {}".as_bytes()),
        ["Real"]
    );
}

#[test]
fn methods_of_an_anonymous_class_are_not_functions() {
    assert_declares(
        "<?php $a = new class extends Base { function up() {} }; $b = new class implements I { function down() {} }; $c = new CLASS(1) { function c() {} }; $d = new class/**/{ function d() {} }; function real() {}",
        &[],
        &["real"],
        &[],
    );
}

#[test]
fn a_defined_name_may_hold_an_escape() {
    assert_declares(
        r#"<?php define('App\\A', 1); class A {} define("App\\B", 2); class B {} define('App\C', 3);"#,
        &["A", "B"],
        &[],
        &["App\\A", "App\\B", "App\\C"],
    );
    // No name the scan reads, but the code after it still counts.
    assert_eq!(
        find_classes(br"<?php define('it\'s', 1); class Real {}"),
        ["Real"]
    );
    assert_eq!(
        find_symbols(br#"<?php define("{$prefix}_A", 1); define('it\'s', 1); class Real {}"#)
            .classes,
        ["Real"]
    );
}

#[test]
fn a_call_to_a_method_that_wraps_define_declares_its_constant() {
    assert_declares(
        r#"<?php
final class WooCommerce {
    private function define_constants() {
        $this->define( 'WC_ABSPATH', dirname( __FILE__ ) . '/' );
        $this->define( "WC_VERSION", '9.0.0' );
        self::define('WC_SELF', 1);
        static::Define('WC_STATIC', 1);
        // $this->define('WC_COMMENTED', 1);
        $other->define('WC_OTHER', 1);
        $this->define($dynamic, 1);
    }
    private function define( $name, $value ) {
        if ( ! defined( $name ) ) {
            define( $name, $value );
        }
    }
}"#,
        &["WooCommerce"],
        &[],
        &["WC_ABSPATH", "WC_VERSION", "WC_SELF", "WC_STATIC"],
    );
}

#[test]
fn a_call_to_a_function_that_wraps_define_declares_its_constant() {
    assert_declares(
        r#"<?php
namespace Plugin;
function maybe_define($value, string $name) {
    defined($name) || define($name, $value);
}
maybe_define(__DIR__, 'PLUGIN_DIR');
\Plugin\maybe_define([1, 2], 'PLUGIN_LIST');
$x->maybe_define(1, 'NOT_THE_FUNCTION');"#,
        &[],
        &["Plugin\\maybe_define"],
        &["PLUGIN_DIR", "PLUGIN_LIST"],
    );
}

#[test]
fn a_method_that_does_not_pass_its_parameter_as_the_name_wraps_nothing() {
    assert_declares(
        r#"<?php
class Config {
    public function define($name, $value) {
        $this->values[$name] = $value;
    }
    public function prefixed($name) {
        define('APP_' . $name, 1);
    }
    public function load() {
        $this->define('NOT_A_CONSTANT', 1);
        $this->prefixed('NEITHER');
    }
}"#,
        &["Config"],
        &[],
        &[],
    );
}

// ── one pass for symbols and headers ─────────────────────────────

/// The passes that read the headers along with the declarations find what
/// the separate scans find.
#[test]
fn one_pass_reads_what_the_separate_scans_read() {
    for content in [
        &b"<?php\nnamespace App;\nuse Lib\\Base;\nuse function Lib\\helper;\nclass Foo extends Base implements \\Countable {\n    const A = 1;\n    public function class() { global $db; $db = 1; }\n    public function define($name) { define('X', $name); }\n}\nfunction bar() {}\nconst B = 2;\nclass_alias(Foo::class, Old::class);\n$conf = 1;"[..],
        b"<?php\nnamespace A { use X\\Y; class Y2 extends Y {} }\nnamespace { class Z extends Y {} function f() {} const C = 1; }",
        b"<?php\n$x = new class extends Foo { function inner() {} };\nenum Suit: string implements HasLabel { case A = 'a'; }\ninterface I extends J, K {}",
        b"<?php\nclass_alias('Lib\\New', 'Old');",
        b"<?php\n$CFG = new stdClass();",
        b"no php here",
    ] {
        let headers = find_class_headers(content);

        let separate = find_symbols_and_globals(content);
        let one = find_symbols_and_headers(content);
        assert_eq!(one.classes, separate.classes);
        assert_eq!(one.functions, separate.functions);
        assert_eq!(one.constants, separate.constants);
        assert_eq!(one.class_aliases, separate.class_aliases);
        assert_eq!(one.globals, separate.globals);
        assert_eq!(one.headers, headers.classes);
        assert_eq!(one.methods, headers.methods);

        let one = find_classes_and_headers(content);
        assert_eq!(one.classes, find_classes(content));
        assert_eq!(one.class_aliases, separate.class_aliases);
        assert_eq!(one.headers, headers.classes);
        assert_eq!(one.methods, headers.methods);
    }
}
