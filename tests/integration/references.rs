use crate::common::{
    block_on, create_test_backend, create_test_backend_with_full_stubs, find_references,
    line_char_of, open_php, workspace_uri,
};
use phpantom_lsp::Backend;
use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::{Location, Position, Uri};

use std::sync::Arc;

/// Helper: send a find-references request and return the locations.
async fn references_at(
    backend: &Backend,
    uri: &Uri,
    line: u32,
    character: u32,
    include_declaration: bool,
) -> Vec<Location> {
    find_references(
        backend,
        uri,
        Position { line, character },
        include_declaration,
    )
    .await
}

/// Verify that `format!("file://{}", path.display())` and
/// `Uri::from_file_path(path).to_string()` produce the same URI for
/// simple paths.  A mismatch here would cause `ensure_workspace_indexed`
/// to index the same file twice under different URI keys, producing
/// duplicate entries in Find References results.
// These document how `format!("file://{}")` spells a Unix path; a
// Windows path never formats as a URI that way.
#[cfg(unix)]
#[test]
fn uri_format_consistency_simple_path() {
    use tower_lsp_server::gen_lsp_types::Uri;

    let path = std::path::Path::new("/home/user/project/src/Foo.php");
    let from_format = format!("file://{}", path.display());
    let from_url = Uri::from_file_path(path).unwrap().to_string();
    eprintln!("format!: {}", from_format);
    eprintln!("Uri:     {}", from_url);
    assert_eq!(
        from_format, from_url,
        "URI format mismatch for simple path — this would cause double entries in Find References"
    );
}

/// Paths with spaces: `Uri::from_file_path` percent-encodes them but
/// `format!("file://{}",…)` does not.  If any code path uses the raw
/// format for a path containing spaces while another uses the Uri type,
/// the same file ends up in `symbol_maps` under two different keys.
// These document how `format!("file://{}")` spells a Unix path; a
// Windows path never formats as a URI that way.
#[cfg(unix)]
#[test]
fn uri_format_consistency_path_with_spaces() {
    use tower_lsp_server::gen_lsp_types::Uri;

    let path = std::path::Path::new("/home/user/My Project/src/Foo.php");
    let from_format = format!("file://{}", path.display());
    let from_url = Uri::from_file_path(path).unwrap().to_string();
    eprintln!("format! (spaces): {}", from_format);
    eprintln!("Uri     (spaces): {}", from_url);
    // This is expected to DIFFER — Uri encodes the space as %20.
    // The point of this test is to document the divergence so that
    // any code producing URIs via format! is aware of the risk.
    if from_format != from_url {
        eprintln!(
            "WARNING: URI mismatch for path with spaces!\n  format!: {}\n  Uri:     {}",
            from_format, from_url
        );
    }
    // Uri produces percent-encoded form.
    assert!(
        from_url.contains("My%20Project"),
        "Uri should percent-encode spaces: {}",
        from_url
    );
    // format! does NOT encode.
    assert!(
        from_format.contains("My Project"),
        "format! should leave spaces as-is: {}",
        from_format
    );
}

/// Paths with special characters that Uri percent-encodes.
// These document how `format!("file://{}")` spells a Unix path; a
// Windows path never formats as a URI that way.
#[cfg(unix)]
#[test]
fn uri_format_consistency_path_with_special_chars() {
    use tower_lsp_server::gen_lsp_types::Uri;

    let path = std::path::Path::new("/home/user/project[1]/src/Foo.php");
    let from_format = format!("file://{}", path.display());
    let from_url = Uri::from_file_path(path).unwrap().to_string();
    eprintln!("format! (brackets): {}", from_format);
    eprintln!("Uri     (brackets): {}", from_url);
    if from_format != from_url {
        eprintln!(
            "WARNING: URI mismatch for path with brackets!\n  format!: {}\n  Uri:     {}",
            from_format, from_url
        );
    }
}

/// Paths with hash characters — Uri treats `#` as a fragment delimiter.
// These document how `format!("file://{}")` spells a Unix path; a
// Windows path never formats as a URI that way.
#[cfg(unix)]
#[test]
fn uri_format_consistency_path_with_hash() {
    use tower_lsp_server::gen_lsp_types::Uri;

    let path = std::path::Path::new("/home/user/project#2/src/Foo.php");
    let from_format = format!("file://{}", path.display());
    let from_url = Uri::from_file_path(path).unwrap().to_string();
    eprintln!("format! (hash): {}", from_format);
    eprintln!("Uri     (hash): {}", from_url);
    if from_format != from_url {
        eprintln!(
            "WARNING: URI mismatch for path with hash!\n  format!: {}\n  Uri:     {}",
            from_format, from_url
        );
    }
}

/// Helper: open a file in the backend by calling update_ast directly
/// and storing the content in open_files so find_references can read it.
fn open_file(backend: &phpantom_lsp::Backend, uri: &str, content: &str) {
    backend
        .open_files()
        .write()
        .insert(uri.to_string(), Arc::new(content.to_string()));
    backend.update_ast(uri, content);
}

/// Helper to assert no duplicate locations exist in the results.
fn assert_no_duplicates(results: &[tower_lsp_server::gen_lsp_types::Location], label: &str) {
    let mut seen = std::collections::HashSet::new();
    for loc in results {
        let key = format!(
            "{}:{}:{}:{}:{}",
            loc.uri,
            loc.range.start.line,
            loc.range.start.character,
            loc.range.end.line,
            loc.range.end.character,
        );
        assert!(
            seen.insert(key.clone()),
            "Duplicate reference found ({}): {}",
            label,
            key
        );
    }
}

// ─── Class reference tests ──────────────────────────────────────────────────

#[test]
fn class_references_no_duplicates() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_class.php";
    let content = r#"<?php

class Foo {
    public function bar(): void {}
}

class Baz {
    public function test(): void {
        $f = new Foo();
        $g = new Foo();
    }
}
"#;

    open_file(&backend, uri, content);

    // Cursor on `Foo` in the class declaration (line 2, col 6)
    let results = backend
        .find_references(uri, content, Position::new(2, 6), true)
        .expect("should find references");

    assert_no_duplicates(&results, "class_references");

    // We expect exactly 3: the declaration + 2 usages in `new Foo()`
    assert_eq!(
        results.len(),
        3,
        "Expected 3 references (1 declaration + 2 usages), got {}: {:#?}",
        results.len(),
        results
    );
}

#[test]
fn class_references_include_differently_cased_spellings() {
    // PHP resolves class names case-insensitively, so every spelling of
    // `Widget` below is a reference to the same class.
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_class_case.php";
    let content = r#"<?php

class Widget {}

class Uses {
    public function test(): void {
        $a = new WIDGET();
        $b = new Widget();
        $c = new widget();
    }
}
"#;

    open_file(&backend, uri, content);

    // Cursor on `Widget` in the class declaration (line 2, col 6).
    let results = backend
        .find_references(uri, content, Position::new(2, 6), true)
        .expect("should find references");

    assert_no_duplicates(&results, "class_references_case");
    assert_eq!(
        results.len(),
        4,
        "Expected the declaration plus all 3 spellings, got {}: {:#?}",
        results.len(),
        results
    );
}

#[test]
fn constructor_references_include_differently_cased_instantiations() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_ctor_case.php";
    let content = r#"<?php

class Widget {
    public function __construct(int $size) {}
}

class Uses {
    public function test(): void {
        $a = new WIDGET(1);
        $b = new Widget(2);
    }
}
"#;

    open_file(&backend, uri, content);

    // Cursor on `__construct` (line 3, col 20).
    let results = backend
        .find_references(uri, content, Position::new(3, 20), true)
        .expect("should find constructor references");

    assert_no_duplicates(&results, "constructor_references_case");
    assert_eq!(
        results.len(),
        3,
        "Expected the declaration plus both instantiations, got {}: {:#?}",
        results.len(),
        results
    );
}

#[test]
fn class_references_without_declaration_no_duplicates() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_class_nodecl.php";
    let content = r#"<?php

class Foo {
    public function bar(): void {}
}

class Baz {
    public function test(): void {
        $f = new Foo();
        $g = new Foo();
    }
}
"#;

    open_file(&backend, uri, content);

    // Cursor on `Foo` in the class declaration (line 2, col 6), include_declaration = false
    let results = backend
        .find_references(uri, content, Position::new(2, 6), false)
        .expect("should find references");

    assert_no_duplicates(&results, "class_references_nodecl");

    // We expect exactly 2 usages in `new Foo()` (no declaration)
    assert_eq!(
        results.len(),
        2,
        "Expected 2 references (usages only), got {}: {:#?}",
        results.len(),
        results
    );
}

// ─── Global constant reference tests ───────────────────────────────────────

#[test]
fn global_constant_references_include_declaration() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_global_const.php";
    let content = r#"<?php

const FOO = 1;

function test(): int {
    return FOO + FOO;
}
"#;

    open_file(&backend, uri, content);

    // Cursor on `FOO` in the declaration (line 2, col 6)
    let results = backend
        .find_references(uri, content, Position::new(2, 6), true)
        .expect("should find references");

    assert_no_duplicates(&results, "global_constant_references");

    // 1 declaration + 2 usages
    assert_eq!(
        results.len(),
        3,
        "Expected 3 references (1 declaration + 2 usages), got {}: {:#?}",
        results.len(),
        results
    );
}

#[test]
fn global_constant_references_without_declaration_no_duplicates() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_global_const_nodecl.php";
    let content = r#"<?php

const FOO = 1;

function test(): int {
    return FOO + FOO;
}
"#;

    open_file(&backend, uri, content);

    // Cursor on `FOO` in the declaration (line 2, col 6), include_declaration = false
    let results = backend
        .find_references(uri, content, Position::new(2, 6), false)
        .expect("should find references");

    assert_no_duplicates(&results, "global_constant_references_nodecl");

    // 2 usages only, no declaration
    assert_eq!(
        results.len(),
        2,
        "Expected 2 references (usages only), got {}: {:#?}",
        results.len(),
        results
    );
}

// ─── Member access tests ────────────────────────────────────────────────────

#[test]
fn array_callable_method_references() {
    // A method referenced both directly and via an array callable
    // (`[Foo::class, 'bar']`) should be found by find-references.
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_array_callable.php";
    let content = r#"<?php

class Foo {
    public function bar(): void {}
}

Route::get('/', [Foo::class, 'bar']);

$f = new Foo();
$f->bar();
"#;

    open_file(&backend, uri, content);

    // Cursor on `bar` in the method declaration (line 3).
    let results = backend
        .find_references(uri, content, Position::new(3, 21), true)
        .expect("should find references");

    assert_no_duplicates(&results, "array_callable_method_references");
    // 1 declaration + 1 array callable + 1 instance call.
    assert_eq!(
        results.len(),
        3,
        "Expected 3 references (declaration + array callable + call), got {}: {:#?}",
        results.len(),
        results
    );
}

#[test]
fn callable_string_forms_method_references() {
    // Every way a callable names a method by string is a reference to it:
    // an array whose first slot is any receiver expression or a class-name
    // string, and a `'Class::method'` string.  A class named in a string
    // is fully qualified, so `'Mailer'` in a namespace is the global class.
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_callable_strings.php";
    let content = r#"<?php
namespace App\Mail {
    class Mailer {
        public function deliver(string $to): bool { return true; }
    }
    class Other {
        public function deliver(string $to): bool { return true; }
    }
}
namespace App\Http {
    use App\Mail\Mailer;
    class Controller {
        private Mailer $mailer;
        private static Mailer $shared;
        public function getMailer(): Mailer { return $this->mailer; }
        public function run(): void {
            $this->mailer->deliver('a');
            call_user_func([$this->mailer, 'deliver'], 'a');
            call_user_func([$this->getMailer(), 'deliver'], 'a');
            call_user_func([self::$shared, 'deliver'], 'a');
            call_user_func([new Mailer(), 'deliver'], 'a');
            call_user_func(['App\Mail\Mailer', 'deliver'], 'a');
            call_user_func(['\App\Mail\Mailer', 'deliver'], 'a');
            call_user_func('App\Mail\Mailer::deliver', 'a');
            call_user_func("\\App\\Mail\\Mailer::deliver", 'a');
            call_user_func(['Mailer', 'deliver'], 'a');
            call_user_func('Mailer::deliver', 'a');
            call_user_func('App\Mail\Other::deliver', 'a');
            call_user_func('App\Mail\Mailer::deliver::x', 'a');
        }
    }
}
"#;

    open_file(&backend, uri, content);

    // Cursor on `deliver` in the declaration (line 3).
    let results = backend
        .find_references(uri, content, Position::new(3, 26), true)
        .expect("should find references");

    assert_no_duplicates(&results, "callable_string_forms_method_references");
    let mut lines: Vec<u32> = results.iter().map(|l| l.range.start.line).collect();
    lines.sort_unstable();
    assert_eq!(
        lines,
        vec![3, 16, 17, 18, 19, 20, 21, 22, 23, 24],
        "got {results:#?}"
    );
    // Each reference covers just the method name.
    for location in &results {
        assert_eq!(
            location.range.end.character - location.range.start.character,
            "deliver".len() as u32,
            "{location:?}"
        );
    }
}

#[test]
fn method_references_no_duplicates() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_method.php";
    let content = r#"<?php

class Foo {
    public function bar(): void {}
}

class Baz {
    public function test(): void {
        $f = new Foo();
        $f->bar();
        $f->bar();
    }
}
"#;

    open_file(&backend, uri, content);

    // Cursor on `bar` in the method declaration (line 3, col 21)
    let results = backend
        .find_references(uri, content, Position::new(3, 21), true)
        .expect("should find references");

    assert_no_duplicates(&results, "method_references");

    // 1 declaration + 2 call sites
    assert_eq!(
        results.len(),
        3,
        "Expected 3 references (1 declaration + 2 calls), got {}: {:#?}",
        results.len(),
        results
    );
}

#[test]
fn method_references_without_declaration_no_duplicates() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_method_nodecl.php";
    let content = r#"<?php

class Foo {
    public function bar(): void {}
}

class Baz {
    public function test(): void {
        $f = new Foo();
        $f->bar();
        $f->bar();
    }
}
"#;

    open_file(&backend, uri, content);

    // Cursor on `bar` in the method declaration (line 3, col 21)
    let results = backend
        .find_references(uri, content, Position::new(3, 21), false)
        .expect("should find references");

    assert_no_duplicates(&results, "method_references_nodecl");

    // 2 call sites only
    assert_eq!(
        results.len(),
        2,
        "Expected 2 references (calls only), got {}: {:#?}",
        results.len(),
        results
    );
}

// ─── Property references ────────────────────────────────────────────────────

#[test]
fn property_references_no_duplicates() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_prop.php";
    let content = r#"<?php

class Foo {
    public string $name = '';

    public function test(): void {
        $this->name = 'hello';
        echo $this->name;
    }
}
"#;

    open_file(&backend, uri, content);

    // Cursor on `name` in the property access (line 6, col 16)
    let results = backend
        .find_references(uri, content, Position::new(6, 16), true)
        .expect("should find references");

    assert_no_duplicates(&results, "property_references");

    // Expect: 1 declaration + 2 accesses
    assert_eq!(
        results.len(),
        3,
        "Expected 3 references (1 declaration + 2 accesses), got {}: {:#?}",
        results.len(),
        results
    );
}

#[test]
fn property_declaration_range_covers_full_name() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_prop_range.php";
    let content = r#"<?php

class Foo {
    public string $name = '';

    public function test(): void {
        echo $this->name;
    }
}
"#;

    open_file(&backend, uri, content);

    let results = backend
        .find_references(uri, content, Position::new(6, 21), true)
        .expect("should find references");

    // The declaration is the reference on the property declaration line.
    let decl = results
        .iter()
        .find(|loc| loc.range.start.line == 3)
        .expect("should include the property declaration");

    // `    public string $name` — the `$` is at column 18 and `$name`
    // spans five UTF-16 columns (18..23).
    assert_eq!(decl.range.start.character, 18, "range should start at `$`");
    assert_eq!(
        decl.range.end.character, 23,
        "range should cover the full `$name`, not `$nam`"
    );
}

#[test]
fn promoted_property_references_cascade() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_promoted_prop.php";
    let content = r#"<?php

class SomeService {
    public function __construct(
        private int $someField,
    ) {}

    public function handle(): int {
        return $this->someField;
    }
}
"#;

    open_file(&backend, uri, content);

    // Cursor on `someField` in the promoted constructor parameter (line 4).
    let results = backend
        .find_references(uri, content, Position::new(4, 22), true)
        .expect("should find references");

    assert_no_duplicates(&results, "promoted_property_references");

    // Expect: 1 declaration (the parameter) + 1 access ($this->someField).
    assert_eq!(
        results.len(),
        2,
        "Expected 2 references (1 declaration + 1 access), got {}: {:#?}",
        results.len(),
        results
    );

    // The access reference must land on the `$this->someField` usage, not
    // just the constructor's own local parameter uses.
    let access = results
        .iter()
        .find(|loc| loc.range.start.line == 8)
        .expect("should include the $this->someField access site");
    assert_eq!(access.range.start.character, 22);
}

const EMAIL_PROPERTY_AND_METHOD: &str = r#"<?php

class User {
    public function __construct(private string $email) {}

    public function email(): string {
        return $this->email;
    }
}

function show(User $user): string {
    return $user->email();
}
"#;

fn reference_lines(results: &[Location]) -> Vec<u32> {
    let mut lines: Vec<u32> = results.iter().map(|loc| loc.range.start.line).collect();
    lines.sort_unstable();
    lines
}

#[test]
fn static_property_references_include_differently_cased_inline_see() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_inline_see_cased.php";
    let content = r#"<?php
namespace Psy\Util;

class Docblock {
    public static $vectors = [];

    /**
     * The array has keys which are the tag names (excluding the @) and values.
     *
     * In the case where the tag name is defined in {@see DocBlock::$vectors} the
     * value within the tag-value array is described by {@see DocBlock::$vectors}.
     *
     * @var array
     */
    public $tags;
}
"#;
    open_file(&backend, uri, content);

    let results = backend
        .find_references(uri, content, Position::new(4, 20), true)
        .expect("should find references");
    assert_eq!(
        reference_lines(&results),
        vec![4, 9, 10],
        "both inline `{{@see}}` tags reference the property: {results:#?}"
    );
}

#[test]
fn static_property_references_include_differently_cased_class_name() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_static_prop_cased.php";
    let content = r#"<?php
namespace App;

class Widget {
    public static $count = 0;
}

function bump(): void {
    WIDGET::$count++;
    \APP\widget::$count++;
}
"#;
    open_file(&backend, uri, content);

    let results = backend
        .find_references(uri, content, Position::new(4, 20), true)
        .expect("should find references");
    assert_eq!(reference_lines(&results), vec![4, 8, 9], "{results:#?}");
}

#[test]
fn property_references_skip_the_method_of_the_same_name() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_property_vs_method.php";
    let content = EMAIL_PROPERTY_AND_METHOD;
    open_file(&backend, uri, content);

    // From the promoted property declaration.
    let results = backend
        .find_references(uri, content, Position::new(3, 48), true)
        .expect("should find references");
    assert_eq!(
        reference_lines(&results),
        vec![3, 6],
        "the property's references are its declaration and `$this->email`: {results:#?}"
    );

    // From the property access.
    let results = backend
        .find_references(uri, content, Position::new(6, 23), true)
        .expect("should find references");
    assert_eq!(reference_lines(&results), vec![3, 6], "{results:#?}");
}

#[test]
fn method_references_skip_the_property_of_the_same_name() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_method_vs_property.php";
    let content = EMAIL_PROPERTY_AND_METHOD;
    open_file(&backend, uri, content);

    // From the method declaration.
    let results = backend
        .find_references(uri, content, Position::new(5, 22), true)
        .expect("should find references");
    assert_eq!(
        reference_lines(&results),
        vec![5, 11],
        "the method's references are its declaration and `$user->email()`: {results:#?}"
    );

    // From the call.
    let results = backend
        .find_references(uri, content, Position::new(11, 19), true)
        .expect("should find references");
    assert_eq!(reference_lines(&results), vec![5, 11], "{results:#?}");
}

// ─── Variable references ────────────────────────────────────────────────────

#[test]
fn variable_references_no_duplicates() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_var.php";
    let content = r#"<?php

function test(): void {
    $foo = 1;
    $bar = $foo + 2;
    echo $foo;
}
"#;

    open_file(&backend, uri, content);

    // Cursor on `$foo` at declaration (line 3, col 5)
    let results = backend
        .find_references(uri, content, Position::new(3, 5), true)
        .expect("should find references");

    assert_no_duplicates(&results, "variable_references");

    // 1 definition + 2 usages
    assert_eq!(
        results.len(),
        3,
        "Expected 3 references (1 definition + 2 usages), got {}: {:#?}",
        results.len(),
        results
    );
}

#[test]
fn variable_references_include_dynamic_property_selector() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_dynamic_selector.php";
    let content = r#"<?php

function test(object $message, string $type): void {
    $attribute = strtolower($type);
    if (empty($message->{$attribute})) {
        return;
    }
    echo $attribute;
}
"#;

    open_file(&backend, uri, content);

    let results = backend
        .find_references(uri, content, Position::new(3, 5), true)
        .expect("should find references");

    assert_no_duplicates(&results, "variable_references_dynamic_selector");
    assert_eq!(
        results.len(),
        3,
        "Expected 3 references (definition + dynamic selector + echo), got {}: {:#?}",
        results.len(),
        results
    );
}

// ─── Static member references ───────────────────────────────────────────────

#[test]
fn static_method_references_no_duplicates() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_static.php";
    let content = r#"<?php

class Foo {
    public static function create(): self {
        return new self();
    }
}

class Baz {
    public function test(): void {
        Foo::create();
        Foo::create();
    }
}
"#;

    open_file(&backend, uri, content);

    // Cursor on `create` in declaration (line 3, col 28)
    let results = backend
        .find_references(uri, content, Position::new(3, 28), true)
        .expect("should find references");

    assert_no_duplicates(&results, "static_method_references");

    // 1 declaration + 2 call sites
    assert_eq!(
        results.len(),
        3,
        "Expected 3 references (1 declaration + 2 calls), got {}: {:#?}",
        results.len(),
        results
    );
}

// ─── Class constant references ──────────────────────────────────────────────

#[test]
fn class_constant_references_no_duplicates() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_const.php";
    let content = r#"<?php

class Foo {
    const BAR = 42;

    public function test(): void {
        echo self::BAR;
        echo Foo::BAR;
    }
}
"#;

    open_file(&backend, uri, content);

    // Cursor on `BAR` in the constant declaration (line 3, col 10)
    let results = backend
        .find_references(uri, content, Position::new(3, 10), true)
        .expect("should find references");

    assert_no_duplicates(&results, "class_constant_references");

    // 1 declaration + 2 usages
    assert_eq!(
        results.len(),
        3,
        "Expected 3 references (1 declaration + 2 usages), got {}: {:#?}",
        results.len(),
        results
    );
}

// ─── Function references ────────────────────────────────────────────────────

#[test]
fn function_references_no_duplicates() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_func.php";
    let content = r#"<?php

function myHelper(): int {
    return 42;
}

function test(): void {
    $a = myHelper();
    $b = myHelper();
}
"#;

    open_file(&backend, uri, content);

    // Cursor on `myHelper` at declaration (line 2, col 10)
    let results = backend
        .find_references(uri, content, Position::new(2, 10), true)
        .expect("should find references");

    assert_no_duplicates(&results, "function_references");

    // 1 declaration + 2 call sites
    assert_eq!(
        results.len(),
        3,
        "Expected 3 references (1 declaration + 2 calls), got {}: {:#?}",
        results.len(),
        results
    );
}

#[test]
fn function_references_include_aliased_import_usage() {
    let (backend, dir) = crate::common::create_psr4_workspace(
        r#"{
            "autoload": {
                "psr-4": {
                    "App\\": "src/"
                }
            }
        }"#,
        &[
            (
                "src/functions.php",
                r#"<?php
namespace Foo;

function bar(): void {}
"#,
            ),
            (
                "src/client.php",
                r#"<?php
namespace App;

use function Foo\bar as baz;

function run(): void {
    baz();
}
"#,
            ),
        ],
    );

    let functions_path = dir.path().join("src/functions.php");
    let client_path = dir.path().join("src/client.php");

    let functions_uri = crate::common::file_uri(&functions_path);
    let client_uri = crate::common::file_uri(&client_path);

    let functions_content = std::fs::read_to_string(&functions_path).unwrap();
    let client_content = std::fs::read_to_string(&client_path).unwrap();

    open_file(&backend, &functions_uri, &functions_content);
    open_file(&backend, &client_uri, &client_content);

    let results = backend
        .find_references(
            &functions_uri,
            &functions_content,
            Position::new(3, 9),
            true,
        )
        .expect("should find function references");

    assert_no_duplicates(&results, "function_alias_refs");
    assert!(
        results.iter().any(|loc| loc.uri.as_str() == client_uri),
        "Expected aliased baz() call in client.php, got {:#?}",
        results
    );
}

// ─── $this references ───────────────────────────────────────────────────────

#[test]
fn this_references_no_duplicates() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_this.php";
    let content = r#"<?php

class Foo {
    public string $name = '';

    public function test(): void {
        $this->name = 'hello';
        echo $this->name;
        $this->doSomething();
    }

    public function doSomething(): void {}
}
"#;

    open_file(&backend, uri, content);

    // Cursor on `$this` (line 6, col 9)
    let results = backend
        .find_references(uri, content, Position::new(6, 9), true)
        .expect("should find references");

    assert_no_duplicates(&results, "this_references");

    // 3 usages of $this in the method
    assert_eq!(
        results.len(),
        3,
        "Expected 3 references ($this usages), got {}: {:#?}",
        results.len(),
        results
    );
}

// ─── Cross-file references ──────────────────────────────────────────────────

#[test]
fn cross_file_class_references_no_duplicates() {
    let (backend, _dir) = crate::common::create_psr4_workspace(
        r#"{
            "autoload": {
                "psr-4": {
                    "App\\": "src/"
                }
            }
        }"#,
        &[
            (
                "src/Foo.php",
                r#"<?php
namespace App;

class Foo {
    public function bar(): void {}
}
"#,
            ),
            (
                "src/Baz.php",
                r#"<?php
namespace App;

use App\Foo;

class Baz {
    public function test(): void {
        $f = new Foo();
        $f->bar();
    }
}
"#,
            ),
        ],
    );

    let foo_path = _dir.path().join("src/Foo.php");
    let baz_path = _dir.path().join("src/Baz.php");

    let foo_uri = crate::common::file_uri(&foo_path);
    let baz_uri = crate::common::file_uri(&baz_path);

    let foo_content = std::fs::read_to_string(&foo_path).unwrap();
    let baz_content = std::fs::read_to_string(&baz_path).unwrap();

    open_file(&backend, &foo_uri, &foo_content);
    open_file(&backend, &baz_uri, &baz_content);

    // Cursor on `Foo` in the class declaration (line 3, col 6)
    let results = backend
        .find_references(&foo_uri, &foo_content, Position::new(3, 6), true)
        .expect("should find references");

    assert_no_duplicates(&results, "cross_file_class_references");

    // Should have: declaration in Foo.php + use statement in Baz.php + new Foo() in Baz.php
    // No duplicates allowed
    assert!(
        results.len() >= 2,
        "Expected at least 2 cross-file references, got {}: {:#?}",
        results.len(),
        results
    );
}

#[test]
fn class_references_include_aliased_import_usage() {
    let (backend, dir) = crate::common::create_psr4_workspace(
        r#"{
            "autoload": {
                "psr-4": {
                    "App\\": "src/"
                }
            }
        }"#,
        &[
            (
                "src/Models/User.php",
                r#"<?php
namespace App\Models;

class User {}
"#,
            ),
            (
                "src/Controller.php",
                r#"<?php
namespace App;

use App\Models\User as Account;

class Controller {
    public function show(): void {
        $user = new Account();
    }
}
"#,
            ),
        ],
    );

    let user_path = dir.path().join("src/Models/User.php");
    let controller_path = dir.path().join("src/Controller.php");

    let user_uri = crate::common::file_uri(&user_path);
    let controller_uri = crate::common::file_uri(&controller_path);

    let user_content = std::fs::read_to_string(&user_path).unwrap();
    let controller_content = std::fs::read_to_string(&controller_path).unwrap();

    open_file(&backend, &user_uri, &user_content);
    open_file(&backend, &controller_uri, &controller_content);

    let results = backend
        .find_references(&user_uri, &user_content, Position::new(3, 6), true)
        .expect("should find class references");

    assert_no_duplicates(&results, "class_alias_refs");
    assert!(
        results.iter().any(|loc| loc.uri.as_str() == controller_uri),
        "Expected aliased Account usage in Controller.php, got {:#?}",
        results
    );
}

#[test]
fn cross_file_method_references_no_duplicates() {
    let (backend, _dir) = crate::common::create_psr4_workspace(
        r#"{
            "autoload": {
                "psr-4": {
                    "App\\": "src/"
                }
            }
        }"#,
        &[
            (
                "src/Foo.php",
                r#"<?php
namespace App;

class Foo {
    public function bar(): void {}
}
"#,
            ),
            (
                "src/Baz.php",
                r#"<?php
namespace App;

use App\Foo;

class Baz {
    public function test(): void {
        $f = new Foo();
        $f->bar();
    }
}
"#,
            ),
        ],
    );

    let foo_path = _dir.path().join("src/Foo.php");
    let baz_path = _dir.path().join("src/Baz.php");

    let foo_uri = crate::common::file_uri(&foo_path);
    let baz_uri = crate::common::file_uri(&baz_path);

    let foo_content = std::fs::read_to_string(&foo_path).unwrap();
    let baz_content = std::fs::read_to_string(&baz_path).unwrap();

    open_file(&backend, &foo_uri, &foo_content);
    open_file(&backend, &baz_uri, &baz_content);

    // Cursor on `bar` in the method declaration (line 4, col 21)
    let results = backend
        .find_references(&foo_uri, &foo_content, Position::new(4, 21), true)
        .expect("should find references");

    assert_no_duplicates(&results, "cross_file_method_references");

    // 1 declaration in Foo.php + 1 usage in Baz.php
    assert_eq!(
        results.len(),
        2,
        "Expected 2 references (1 declaration + 1 call), got {}: {:#?}",
        results.len(),
        results
    );
}

// ─── Cursor on usage site (not declaration) ─────────────────────────────────

#[test]
fn references_from_usage_site_no_duplicates() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_usage.php";
    let content = r#"<?php

class Foo {
    public function bar(): void {}
}

class Baz {
    public function test(): void {
        $f = new Foo();
        $f->bar();
        $f->bar();
    }
}
"#;

    open_file(&backend, uri, content);

    // Cursor on `bar` at a call site (line 9, col 13)
    let results = backend
        .find_references(uri, content, Position::new(9, 13), true)
        .expect("should find references");

    assert_no_duplicates(&results, "references_from_usage");

    // 1 declaration + 2 call sites
    assert_eq!(
        results.len(),
        3,
        "Expected 3 references (1 declaration + 2 calls), got {}: {:#?}",
        results.len(),
        results
    );
}

#[test]
fn references_from_new_keyword_no_duplicates() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_new.php";
    let content = r#"<?php

class Foo {}

$a = new Foo();
$b = new Foo();
"#;

    open_file(&backend, uri, content);

    // Cursor on `Foo` in `new Foo()` (line 4, col 10)
    let results = backend
        .find_references(uri, content, Position::new(4, 10), true)
        .expect("should find references");

    assert_no_duplicates(&results, "references_from_new");

    // 1 declaration + 2 usages in `new Foo()`
    assert_eq!(
        results.len(),
        3,
        "Expected 3 references, got {}: {:#?}",
        results.len(),
        results
    );
}

// ─── Class with type hints ──────────────────────────────────────────────────

#[test]
fn class_references_in_type_hints_no_duplicates() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_hints.php";
    let content = r#"<?php

class Foo {}

class Bar {
    public Foo $prop;

    public function take(Foo $param): Foo {
        return $param;
    }
}
"#;

    open_file(&backend, uri, content);

    // Cursor on `Foo` class declaration (line 2, col 6)
    let results = backend
        .find_references(uri, content, Position::new(2, 6), true)
        .expect("should find references");

    assert_no_duplicates(&results, "class_references_in_type_hints");

    // 1 declaration + property type hint + param type hint + return type hint = 4
    assert_eq!(
        results.len(),
        4,
        "Expected 4 references (1 decl + 3 type hints), got {}: {:#?}",
        results.len(),
        results
    );
}

/// A class of the global namespace is another class than the one a namespace
/// declares under the same short name, whether the project declares it or not.
#[test]
fn class_references_leave_the_global_namesake_out() {
    for backend in [create_test_backend(), create_test_backend_with_full_stubs()] {
        let moment = "file:///src/Support/DateTime.php";
        let declaration = "<?php\nnamespace App\\Support;\nclass DateTime extends \\DateTime {}\n";
        let invoice = "file:///src/Invoice.php";
        let usage = r#"<?php
namespace App;
use App\Support\DateTime as Moment;
use DateTime;
class Invoice {
    /** @param Moment $due */
    public function due($due): Moment { return new Moment(); }
    /** @param DateTime $sent */
    public function sent($sent): \DateTime { return new DateTime(); }
}
"#;
        open_file(&backend, moment, declaration);
        open_file(&backend, invoice, usage);
        let lines = |uri: &str, content: &str, line, character| -> Vec<(String, u32)> {
            backend
                .find_references(uri, content, Position { line, character }, false)
                .unwrap_or_default()
                .iter()
                .map(|found| (found.uri.to_string(), found.range.start.line))
                .collect()
        };
        assert_eq!(
            lines(moment, declaration, 2, 6),
            [2, 5, 6, 6].map(|line| (invoice.to_string(), line))
        );
        let mut global = [3, 7, 8, 8]
            .map(|line| (invoice.to_string(), line))
            .to_vec();
        global.push((moment.to_string(), 2));
        assert_eq!(lines(invoice, usage, 3, 4), global);
    }
}

// ─── Docblock type references ───────────────────────────────────────────────

#[test]
fn class_references_in_docblock_no_duplicates() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_docblock.php";
    let content = r#"<?php

class Foo {}

class Bar {
    /**
     * @param Foo $param
     * @return Foo
     */
    public function take(Foo $param): Foo {
        return $param;
    }
}
"#;

    open_file(&backend, uri, content);

    // Cursor on `Foo` class declaration (line 2, col 6)
    let results = backend
        .find_references(uri, content, Position::new(2, 6), true)
        .expect("should find references");

    assert_no_duplicates(&results, "class_references_in_docblock");

    // 1 declaration + 2 docblock refs + 1 param hint + 1 return hint = 5
    // (docblock @param Foo and @return Foo are additional ClassReference spans)
    assert!(
        results.len() >= 3,
        "Expected at least 3 references, got {}: {:#?}",
        results.len(),
        results
    );
}

#[tokio::test]
async fn a_link_tag_is_a_reference_to_what_it_names() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let source = r#"<?php
class Account {
    public function close(): void {}
}
/**
 * Runs {@link Account::close()} once a day.
 *
 * @link https://example.com/Account::close
 */
function closeAll(Account $account): void { $account->close(); }
"#;
    open_php(&backend, &uri, source).await;
    let (line, character) = line_char_of(source, "close(): void {}");
    let lines: Vec<u32> = references_at(&backend, &uri, line, character, false)
        .await
        .iter()
        .map(|found| found.range.start.line)
        .collect();
    assert_eq!(lines, [5, 9]);
}

// ─── Inheritance chain references ───────────────────────────────────────────

#[test]
fn class_references_with_extends_no_duplicates() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_extends.php";
    let content = r#"<?php

class Base {}

class Child extends Base {}

$b = new Base();
"#;

    open_file(&backend, uri, content);

    // Cursor on `Base` class declaration (line 2, col 6)
    let results = backend
        .find_references(uri, content, Position::new(2, 6), true)
        .expect("should find references");

    assert_no_duplicates(&results, "class_references_with_extends");

    // 1 declaration + `extends Base` + `new Base()` = 3
    assert_eq!(
        results.len(),
        3,
        "Expected 3 references (1 decl + extends + new), got {}: {:#?}",
        results.len(),
        results
    );
}

// ─── Self/static/parent references ──────────────────────────────────────────

#[test]
fn self_references_no_duplicates() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_self.php";
    let content = r#"<?php

class Foo {
    public static function create(): self {
        return new self();
    }

    public function test(): void {
        $f = self::create();
    }
}
"#;

    open_file(&backend, uri, content);

    // Cursor on `self` keyword (line 3, col 38)
    let results = backend
        .find_references(uri, content, Position::new(3, 38), true)
        .expect("should find references");

    assert_no_duplicates(&results, "self_references");

    // Should find class declaration + self usages + any Foo references
    // Main check: no duplicates
    assert!(
        results.len() >= 2,
        "Expected at least 2 references, got {}: {:#?}",
        results.len(),
        results
    );
}

// ─── Debug helper: dump spans for investigation ─────────────────────────────

#[test]
fn debug_dump_symbol_spans_for_simple_class() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_debug_spans.php";
    let content = r#"<?php

class Foo {
    public function bar(): void {}
}

class Baz {
    public function test(): void {
        $f = new Foo();
        $f->bar();
        $f->bar();
    }
}
"#;

    open_file(&backend, uri, content);

    // Test class references
    let results = backend
        .find_references(uri, content, Position::new(2, 6), true)
        .unwrap_or_default();

    eprintln!("=== Class 'Foo' references (include_declaration=true) ===");
    for (i, loc) in results.iter().enumerate() {
        let line = loc.range.start.line;
        let col = loc.range.start.character;
        let end_col = loc.range.end.character;
        let source_line = content.lines().nth(line as usize).unwrap_or("");
        eprintln!(
            "  [{}] {}:{}:{}-{} | {:?}",
            i,
            loc.uri,
            line,
            col,
            end_col,
            source_line.trim()
        );
    }

    assert_no_duplicates(&results, "debug_class_refs");

    // Test method references
    let results = backend
        .find_references(uri, content, Position::new(3, 21), true)
        .unwrap_or_default();

    eprintln!("=== Method 'bar' references (include_declaration=true) ===");
    for (i, loc) in results.iter().enumerate() {
        let line = loc.range.start.line;
        let col = loc.range.start.character;
        let end_col = loc.range.end.character;
        let source_line = content.lines().nth(line as usize).unwrap_or("");
        eprintln!(
            "  [{}] {}:{}:{}-{} | {:?}",
            i,
            loc.uri,
            line,
            col,
            end_col,
            source_line.trim()
        );
    }

    assert_no_duplicates(&results, "debug_method_refs");
}

// ─── Async did_open tests (production path) ─────────────────────────────────
// These tests use the actual `did_open` LSP method to replicate production
// conditions exactly, including any async side effects.

#[tokio::test]
async fn async_did_open_class_references_no_duplicates() {
    use tower_lsp_server::gen_lsp_types::Uri;

    let backend = create_test_backend();
    let uri = Uri::parse("file:///tmp/test_async_refs.php").unwrap();
    let content = r#"<?php

class Foo {
    public function bar(): void {}
}

class Baz {
    public function test(): void {
        $f = new Foo();
        $f->bar();
        $f->bar();
    }
}
"#;

    open_php(&backend, &uri, content).await;

    let uri_str = uri.to_string();

    // Class references
    let results = backend
        .find_references(&uri_str, content, Position::new(2, 6), true)
        .expect("should find class references");

    eprintln!("=== Async did_open: 'Foo' class references ===");
    for (i, loc) in results.iter().enumerate() {
        let line = loc.range.start.line;
        let col = loc.range.start.character;
        let src = content.lines().nth(line as usize).unwrap_or("");
        eprintln!("  [{}] L{}:{} | {}", i, line, col, src.trim());
    }
    assert_no_duplicates(&results, "async_class_refs");
    assert_eq!(
        results.len(),
        2,
        "Expected 2 class refs (1 decl + 1 new Foo), got {}: {:#?}",
        results.len(),
        results
    );

    // Method references
    let results = backend
        .find_references(&uri_str, content, Position::new(3, 21), true)
        .expect("should find method references");

    eprintln!("=== Async did_open: 'bar' method references ===");
    for (i, loc) in results.iter().enumerate() {
        let line = loc.range.start.line;
        let col = loc.range.start.character;
        let src = content.lines().nth(line as usize).unwrap_or("");
        eprintln!("  [{}] L{}:{} | {}", i, line, col, src.trim());
    }
    assert_no_duplicates(&results, "async_method_refs");
    assert_eq!(
        results.len(),
        3,
        "Expected 3 method refs (1 decl + 2 calls), got {}: {:#?}",
        results.len(),
        results
    );
}

#[tokio::test]
async fn async_did_open_cross_file_no_duplicates() {
    use tower_lsp_server::gen_lsp_types::Uri;

    let (backend, dir) = crate::common::create_psr4_workspace(
        r#"{
            "autoload": {
                "psr-4": {
                    "App\\": "src/"
                }
            }
        }"#,
        &[
            (
                "src/Product.php",
                r#"<?php
namespace App;

class Product {
    public function price(): int { return 0; }
}
"#,
            ),
            (
                "src/Basket.php",
                r#"<?php
namespace App;

use App\Product;

class Basket {
    public function addProduct(Product $p): void {
        $item = new Product();
        $item->price();
    }
}
"#,
            ),
        ],
    );

    let product_path = dir.path().join("src/Product.php");
    let basket_path = dir.path().join("src/Basket.php");

    let product_uri = Uri::from_file_path(&product_path).unwrap();
    let basket_uri = Uri::from_file_path(&basket_path).unwrap();

    let product_content = std::fs::read_to_string(&product_path).unwrap();
    let basket_content = std::fs::read_to_string(&basket_path).unwrap();

    open_php(&backend, &product_uri, &product_content).await;

    open_php(&backend, &basket_uri, &basket_content).await;

    let product_uri_str = product_uri.to_string();

    // Class references
    let results = backend
        .find_references(
            &product_uri_str,
            &product_content,
            Position::new(3, 6),
            true,
        )
        .expect("should find class references");

    eprintln!("=== Async cross-file: 'Product' class references ===");
    for (i, loc) in results.iter().enumerate() {
        eprintln!(
            "  [{}] {}:L{}:{}-{}:{}",
            i,
            loc.uri,
            loc.range.start.line,
            loc.range.start.character,
            loc.range.end.line,
            loc.range.end.character
        );
    }
    assert_no_duplicates(&results, "async_cross_file_class_refs");

    // Method references
    let results = backend
        .find_references(
            &product_uri_str,
            &product_content,
            Position::new(4, 21),
            true,
        )
        .expect("should find method references");

    eprintln!("=== Async cross-file: 'price' method references ===");
    for (i, loc) in results.iter().enumerate() {
        eprintln!(
            "  [{}] {}:L{}:{}-{}:{}",
            i,
            loc.uri,
            loc.range.start.line,
            loc.range.start.character,
            loc.range.end.line,
            loc.range.end.character
        );
    }
    assert_no_duplicates(&results, "async_cross_file_method_refs");
}

/// Test that opens only one file via did_open and relies on workspace
/// indexing to discover the second file. This is the most realistic
/// production scenario where URI format mismatches could occur.
#[tokio::test]
async fn async_did_open_one_file_workspace_discovers_other() {
    use tower_lsp_server::gen_lsp_types::Uri;

    let (backend, dir) = crate::common::create_psr4_workspace(
        r#"{
            "autoload": {
                "psr-4": {
                    "App\\": "src/"
                }
            }
        }"#,
        &[
            (
                "src/Widget.php",
                r#"<?php
namespace App;

class Widget {
    public function render(): string { return ''; }
}
"#,
            ),
            (
                "src/Dashboard.php",
                r#"<?php
namespace App;

use App\Widget;

class Dashboard {
    public function show(): void {
        $w = new Widget();
        $w->render();
        $w->render();
    }
}
"#,
            ),
        ],
    );

    // Only open Widget.php via did_open. Dashboard.php should be
    // discovered by ensure_workspace_indexed when find_references runs.
    let widget_path = dir.path().join("src/Widget.php");
    let widget_uri = Uri::from_file_path(&widget_path).unwrap();
    let widget_content = std::fs::read_to_string(&widget_path).unwrap();

    open_php(&backend, &widget_uri, &widget_content).await;

    let widget_uri_str = widget_uri.to_string();

    // Class references — triggers workspace indexing
    let results = backend
        .find_references(&widget_uri_str, &widget_content, Position::new(3, 6), true)
        .expect("should find class references");

    eprintln!("=== One-file async: 'Widget' class references ===");
    for (i, loc) in results.iter().enumerate() {
        eprintln!(
            "  [{}] {}:L{}:{}-{}:{}",
            i,
            loc.uri,
            loc.range.start.line,
            loc.range.start.character,
            loc.range.end.line,
            loc.range.end.character
        );
    }
    assert_no_duplicates(&results, "async_one_file_class_refs");

    // Method references
    let results = backend
        .find_references(&widget_uri_str, &widget_content, Position::new(4, 21), true)
        .expect("should find method references");

    eprintln!("=== One-file async: 'render' method references ===");
    for (i, loc) in results.iter().enumerate() {
        eprintln!(
            "  [{}] {}:L{}:{}-{}:{}",
            i,
            loc.uri,
            loc.range.start.line,
            loc.range.start.character,
            loc.range.end.line,
            loc.range.end.character
        );
    }
    assert_no_duplicates(&results, "async_one_file_method_refs");
}

// ─── Symbol map span dump test ──────────────────────────────────────────────

#[test]
fn debug_dump_all_spans_for_duplicate_detection() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_span_dump.php";
    let content = r#"<?php

namespace App;

use App\Order;

class Order {
    public string $name = '';
    public static int $count = 0;
    const STATUS_ACTIVE = 1;

    public function total(): int { return 0; }
    public static function create(): self { return new self(); }
}

class Service {
    public function process(Order $order): void {
        $o = new Order();
        $o->total();
        $o->total();
        $o->name;
        Order::create();
        Order::$count;
        Order::STATUS_ACTIVE;
        echo $o->name;
    }
}
"#;

    open_file(&backend, uri, content);

    // Read the symbol map directly and dump all spans
    let maps = backend.open_files(); // just to prove file is loaded
    assert!(
        maps.read().contains_key(uri),
        "file should be in open_files"
    );

    // Use find_references on various symbols and check for duplicates

    // Class "Order" declaration (line 6, col 6)
    let results = backend
        .find_references(uri, content, Position::new(6, 6), true)
        .unwrap_or_default();
    eprintln!("=== 'Order' class references ===");
    for (i, loc) in results.iter().enumerate() {
        let line = loc.range.start.line;
        let col = loc.range.start.character;
        let src = content.lines().nth(line as usize).unwrap_or("");
        eprintln!("  [{}] L{}:{} | {}", i, line, col, src.trim());
    }
    assert_no_duplicates(&results, "Order class");

    // Method "total" declaration (line 11, col 21)
    let results = backend
        .find_references(uri, content, Position::new(11, 21), true)
        .unwrap_or_default();
    eprintln!("=== 'total' method references ===");
    for (i, loc) in results.iter().enumerate() {
        let line = loc.range.start.line;
        let col = loc.range.start.character;
        let src = content.lines().nth(line as usize).unwrap_or("");
        eprintln!("  [{}] L{}:{} | {}", i, line, col, src.trim());
    }
    assert_no_duplicates(&results, "total method");

    // Property "name" access (line 21, col 13)
    let results = backend
        .find_references(uri, content, Position::new(21, 13), true)
        .unwrap_or_default();
    eprintln!("=== 'name' property references ===");
    for (i, loc) in results.iter().enumerate() {
        let line = loc.range.start.line;
        let col = loc.range.start.character;
        let src = content.lines().nth(line as usize).unwrap_or("");
        eprintln!("  [{}] L{}:{} | {}", i, line, col, src.trim());
    }
    assert_no_duplicates(&results, "name property");

    // Static method "create" (line 22, col 14)
    let results = backend
        .find_references(uri, content, Position::new(22, 14), true)
        .unwrap_or_default();
    eprintln!("=== 'create' static method references ===");
    for (i, loc) in results.iter().enumerate() {
        let line = loc.range.start.line;
        let col = loc.range.start.character;
        let src = content.lines().nth(line as usize).unwrap_or("");
        eprintln!("  [{}] L{}:{} | {}", i, line, col, src.trim());
    }
    assert_no_duplicates(&results, "create static method");

    // Constant "STATUS_ACTIVE" (line 24, col 16)
    let results = backend
        .find_references(uri, content, Position::new(24, 16), true)
        .unwrap_or_default();
    eprintln!("=== 'STATUS_ACTIVE' constant references ===");
    for (i, loc) in results.iter().enumerate() {
        let line = loc.range.start.line;
        let col = loc.range.start.character;
        let src = content.lines().nth(line as usize).unwrap_or("");
        eprintln!("  [{}] L{}:{} | {}", i, line, col, src.trim());
    }
    assert_no_duplicates(&results, "STATUS_ACTIVE constant");

    // Static property "$count" (line 23, col 12)
    let results = backend
        .find_references(uri, content, Position::new(23, 12), true)
        .unwrap_or_default();
    eprintln!("=== '$count' static property references ===");
    for (i, loc) in results.iter().enumerate() {
        let line = loc.range.start.line;
        let col = loc.range.start.character;
        let src = content.lines().nth(line as usize).unwrap_or("");
        eprintln!("  [{}] L{}:{} | {}", i, line, col, src.trim());
    }
    assert_no_duplicates(&results, "$count static property");
}

// ─── Workspace-indexed cross-file tests ─────────────────────────────────────
// These tests create real files on disk so that `ensure_workspace_indexed`
// (phase 2) discovers them, which is the path most likely to produce
// duplicate entries in production.

#[test]
fn workspace_indexed_class_references_no_duplicates() {
    let (backend, dir) = crate::common::create_psr4_workspace(
        r#"{
            "autoload": {
                "psr-4": {
                    "App\\": "src/"
                }
            }
        }"#,
        &[
            (
                "src/Order.php",
                r#"<?php
namespace App;

class Order {
    public function total(): int { return 0; }
}
"#,
            ),
            (
                "src/Service.php",
                r#"<?php
namespace App;

use App\Order;

class Service {
    public function process(Order $order): void {
        $o = new Order();
        $o->total();
    }
}
"#,
            ),
            (
                "src/Controller.php",
                r#"<?php
namespace App;

use App\Order;

class Controller {
    public function index(): void {
        $order = new Order();
        $order->total();
    }
}
"#,
            ),
        ],
    );

    let order_path = dir.path().join("src/Order.php");
    let service_path = dir.path().join("src/Service.php");
    let controller_path = dir.path().join("src/Controller.php");

    let order_uri = crate::common::file_uri(&order_path);
    let service_uri = crate::common::file_uri(&service_path);
    let controller_uri = crate::common::file_uri(&controller_path);

    let order_content = std::fs::read_to_string(&order_path).unwrap();
    let service_content = std::fs::read_to_string(&service_path).unwrap();
    let controller_content = std::fs::read_to_string(&controller_path).unwrap();

    open_file(&backend, &order_uri, &order_content);
    open_file(&backend, &service_uri, &service_content);
    open_file(&backend, &controller_uri, &controller_content);

    // ── Class references ────────────────────────────────────────────
    // Cursor on `Order` class declaration (line 3, col 6)
    let results = backend
        .find_references(&order_uri, &order_content, Position::new(3, 6), true)
        .expect("should find class references");

    eprintln!("=== Workspace-indexed 'Order' class references ===");
    for (i, loc) in results.iter().enumerate() {
        eprintln!(
            "  [{}] {}:{}:{}-{}:{}",
            i,
            loc.uri,
            loc.range.start.line,
            loc.range.start.character,
            loc.range.end.line,
            loc.range.end.character,
        );
    }

    assert_no_duplicates(&results, "workspace_class_refs");

    // ── Method references ───────────────────────────────────────────
    // Cursor on `total` method declaration (line 4, col 21)
    let results = backend
        .find_references(&order_uri, &order_content, Position::new(4, 21), true)
        .expect("should find method references");

    eprintln!("=== Workspace-indexed 'total' method references ===");
    for (i, loc) in results.iter().enumerate() {
        eprintln!(
            "  [{}] {}:{}:{}-{}:{}",
            i,
            loc.uri,
            loc.range.start.line,
            loc.range.start.character,
            loc.range.end.line,
            loc.range.end.character,
        );
    }

    assert_no_duplicates(&results, "workspace_method_refs");
}

/// This test opens only ONE file and relies on `ensure_workspace_indexed`
/// to discover the other files on disk.  This is the scenario most likely
/// to produce URI mismatches (and thus duplicate entries).
#[test]
fn workspace_indexed_only_one_file_opened_no_duplicates() {
    let (backend, dir) = crate::common::create_psr4_workspace(
        r#"{
            "autoload": {
                "psr-4": {
                    "App\\": "src/"
                }
            }
        }"#,
        &[
            (
                "src/Item.php",
                r#"<?php
namespace App;

class Item {
    public function price(): int { return 0; }
}
"#,
            ),
            (
                "src/Cart.php",
                r#"<?php
namespace App;

use App\Item;

class Cart {
    public function addItem(Item $item): void {
        $i = new Item();
        $i->price();
    }
}
"#,
            ),
        ],
    );

    // Only open Item.php — Cart.php should be discovered by workspace scan.
    let item_path = dir.path().join("src/Item.php");
    let item_uri = crate::common::file_uri(&item_path);
    let item_content = std::fs::read_to_string(&item_path).unwrap();

    open_file(&backend, &item_uri, &item_content);

    // ── Class references ────────────────────────────────────────────
    let results = backend
        .find_references(&item_uri, &item_content, Position::new(3, 6), true)
        .expect("should find class references");

    eprintln!("=== One-file-opened 'Item' class references ===");
    for (i, loc) in results.iter().enumerate() {
        eprintln!(
            "  [{}] {}:{}:{}-{}:{}",
            i,
            loc.uri,
            loc.range.start.line,
            loc.range.start.character,
            loc.range.end.line,
            loc.range.end.character,
        );
    }

    assert_no_duplicates(&results, "one_file_class_refs");

    // ── Method references ───────────────────────────────────────────
    let results = backend
        .find_references(&item_uri, &item_content, Position::new(4, 21), true)
        .expect("should find method references");

    eprintln!("=== One-file-opened 'price' method references ===");
    for (i, loc) in results.iter().enumerate() {
        eprintln!(
            "  [{}] {}:{}:{}-{}:{}",
            i,
            loc.uri,
            loc.range.start.line,
            loc.range.start.character,
            loc.range.end.line,
            loc.range.end.character,
        );
    }

    assert_no_duplicates(&results, "one_file_method_refs");
}

#[tokio::test]
async fn workspace_index_refreshes_after_new_file_is_added() {
    let (backend, dir) = crate::common::create_psr4_workspace(
        r#"{
            "autoload": {
                "psr-4": {
                    "App\\": "src/"
                }
            }
        }"#,
        &[(
            "src/Item.php",
            r#"<?php
namespace App;

class Item {}
"#,
        )],
    );

    let item_path = dir.path().join("src/Item.php");
    let item_uri = crate::common::file_uri(&item_path);
    let item_content = std::fs::read_to_string(&item_path).unwrap();

    open_file(&backend, &item_uri, &item_content);

    let item_url = Uri::parse(&item_uri).unwrap();
    let initial_results = references_at(&backend, &item_url, 3, 6, true).await;
    assert!(
        !initial_results.is_empty(),
        "should find initial class references"
    );

    assert_no_duplicates(&initial_results, "workspace_refresh_initial_refs");

    let service_path = dir.path().join("src/Service.php");
    std::fs::write(
        &service_path,
        r#"<?php
namespace App;

use App\Item;

class Service {
    public function build(): void {
        $item = new Item();
    }
}
"#,
    )
    .expect("failed to write newly added PHP file");

    let service_uri = crate::common::file_uri(&service_path);
    let refreshed_results = references_at(&backend, &item_url, 3, 6, true).await;

    assert_no_duplicates(&refreshed_results, "workspace_refresh_refs");
    assert!(
        refreshed_results
            .iter()
            .any(|loc| loc.uri.as_str() == service_uri),
        "Expected newly added Service.php to be discovered, got {:#?}",
        refreshed_results
    );
}

// ─── Nullable / union type member references ────────────────────────────────

/// Find references on a @property-read member via a nullable variable
/// should include the @property-read declaration and non-nullable usages.
#[test]
fn member_references_nullable_type_virtual_property() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_nullable_virtual.php";
    let content = r#"<?php

/**
 * @property-read string $displayName
 */
class Author {
    public function __get(string $name): mixed { return null; }

    /** @return static|null */
    public static function first(): ?static { return null; }
}

function test(): void {
    $found = Author::first();
    echo $found->displayName;

    $author = new Author();
    echo $author->displayName;
}
"#;

    open_file(&backend, uri, content);

    // Cursor on `displayName` in `$found->displayName` (line 14)
    let results = backend
        .find_references(uri, content, Position::new(14, 18), true)
        .expect("should find references");

    assert_no_duplicates(&results, "nullable_virtual_prop_refs");

    for (i, loc) in results.iter().enumerate() {
        eprintln!(
            "  [{}] {}:{}:{}-{}:{}",
            i,
            loc.uri,
            loc.range.start.line,
            loc.range.start.character,
            loc.range.end.line,
            loc.range.end.character,
        );
    }

    // Expect: 1 @property-read declaration + 2 accesses ($found->displayName, $author->displayName)
    assert_eq!(
        results.len(),
        3,
        "Expected 3 references (1 @property-read declaration + 2 accesses), got {}: {:#?}",
        results.len(),
        results
    );
}

/// Cross-file find references on a @property-read member via a nullable
/// variable should include the declaration and non-nullable usages from other files.
#[test]
fn cross_file_member_references_nullable_virtual_property() {
    let (backend, _dir) = crate::common::create_psr4_workspace(
        r#"{
            "autoload": {
                "psr-4": {
                    "App\\": "src/"
                }
            }
        }"#,
        &[
            (
                "src/Author.php",
                r#"<?php
namespace App;

/**
 * @property-read string $displayName
 */
class Author {
    public function __get(string $name): mixed { return null; }

    /** @return static|null */
    public static function first(): ?static { return null; }
}
"#,
            ),
            (
                "src/Service.php",
                r#"<?php
namespace App;

class Service {
    public function test(): void {
        $found = Author::first();
        echo $found->displayName;

        $author = new Author();
        echo $author->displayName;
    }
}
"#,
            ),
        ],
    );

    let author_path = _dir.path().join("src/Author.php");
    let service_path = _dir.path().join("src/Service.php");

    let author_uri = crate::common::file_uri(&author_path);
    let service_uri = crate::common::file_uri(&service_path);

    let author_content = std::fs::read_to_string(&author_path).unwrap();
    let service_content = std::fs::read_to_string(&service_path).unwrap();

    open_file(&backend, &author_uri, &author_content);
    open_file(&backend, &service_uri, &service_content);

    // Cursor on `displayName` in `$found->displayName` (line 6 in Service.php)
    let results = backend
        .find_references(&service_uri, &service_content, Position::new(6, 22), true)
        .expect("should find references");

    assert_no_duplicates(&results, "cross_file_nullable_virtual_prop_refs");

    for (i, loc) in results.iter().enumerate() {
        eprintln!(
            "  [{}] {}:{}:{}-{}:{}",
            i,
            loc.uri,
            loc.range.start.line,
            loc.range.start.character,
            loc.range.end.line,
            loc.range.end.character,
        );
    }

    // Expect: 1 @property-read declaration in Author.php + 2 accesses in Service.php
    assert_eq!(
        results.len(),
        3,
        "Expected 3 references (1 @property-read declaration + 2 accesses), got {}: {:#?}",
        results.len(),
        results
    );
}

// ─── Constructor reference tests ────────────────────────────────────────────

/// Whether any returned location starts on the given zero-based line.
fn has_location_on_line(results: &[tower_lsp_server::gen_lsp_types::Location], line: u32) -> bool {
    results.iter().any(|loc| loc.range.start.line == line)
}

/// Finding references to a base constructor includes the explicit
/// `parent::__construct()` delegation call alongside the `new` sites.
#[test]
fn constructor_references_include_parent_call() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_ctor_parent.php";
    let content = r#"<?php

class Base {
    public function __construct() {}
}

class Child extends Base {
    public function __construct() {
        parent::__construct();
    }
}

$a = new Base();
$b = new Child();
"#;

    open_file(&backend, uri, content);

    // Cursor on Base's `__construct` declaration (line 3).
    let results = backend
        .find_references(uri, content, Position::new(3, 22), true)
        .expect("should find references");

    assert_no_duplicates(&results, "constructor_references_include_parent_call");

    // Expected: the Base declaration (line 3), the `parent::__construct()`
    // call (line 8), and `new Base()` (line 12).  `new Child()` invokes
    // Child's own constructor, so it must NOT appear.
    assert!(
        has_location_on_line(&results, 3),
        "missing constructor declaration: {results:#?}"
    );
    assert!(
        has_location_on_line(&results, 8),
        "missing parent::__construct() call: {results:#?}"
    );
    assert!(
        has_location_on_line(&results, 12),
        "missing new Base() site: {results:#?}"
    );
    assert!(
        !has_location_on_line(&results, 13),
        "new Child() invokes Child's own constructor and must not appear: {results:#?}"
    );
    assert_eq!(
        results.len(),
        3,
        "Expected 3 references (declaration + parent call + new Base), got {}: {:#?}",
        results.len(),
        results
    );
}

/// Clicking on the `parent::__construct()` call itself lists the call
/// alongside the other references to that constructor (not just the
/// subject's instantiation sites).
#[test]
fn constructor_references_from_parent_call_site() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_ctor_callsite.php";
    let content = r#"<?php

class Base {
    public function __construct() {}
}

class Child extends Base {
    public function __construct() {
        parent::__construct();
    }
}

$a = new Base();
"#;

    open_file(&backend, uri, content);

    // Cursor on the `__construct` member name in `parent::__construct()`
    // (line 8).
    let results = backend
        .find_references(uri, content, Position::new(8, 18), true)
        .expect("should find references");

    assert_no_duplicates(&results, "constructor_references_from_parent_call_site");

    assert!(
        has_location_on_line(&results, 3),
        "missing constructor declaration: {results:#?}"
    );
    assert!(
        has_location_on_line(&results, 8),
        "the parent::__construct() call should list itself: {results:#?}"
    );
    assert!(
        has_location_on_line(&results, 12),
        "missing new Base() site: {results:#?}"
    );
    assert_eq!(
        results.len(),
        3,
        "Expected 3 references (declaration + parent call + new Base), got {}: {:#?}",
        results.len(),
        results
    );
}

/// A `parent::__construct()` call references the *parent's* constructor,
/// not the subclass's.  Finding references to the subclass constructor
/// must therefore exclude the delegation call.
#[test]
fn constructor_references_exclude_parent_call_for_subclass() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_ctor_subclass.php";
    let content = r#"<?php

class Base {
    public function __construct() {}
}

class Child extends Base {
    public function __construct() {
        parent::__construct();
    }
}

$a = new Base();
$b = new Child();
"#;

    open_file(&backend, uri, content);

    // Cursor on Child's own `__construct` declaration (line 7).
    let results = backend
        .find_references(uri, content, Position::new(7, 22), true)
        .expect("should find references");

    assert_no_duplicates(
        &results,
        "constructor_references_exclude_parent_call_for_subclass",
    );

    // Expected: Child's declaration (line 7) and `new Child()` (line 13).
    // The `parent::__construct()` call references Base's constructor, not
    // Child's, so it must NOT appear.
    assert!(
        has_location_on_line(&results, 7),
        "missing Child constructor declaration: {results:#?}"
    );
    assert!(
        has_location_on_line(&results, 13),
        "missing new Child() site: {results:#?}"
    );
    assert!(
        !has_location_on_line(&results, 8),
        "parent::__construct() references the parent constructor, not Child's: {results:#?}"
    );
    assert_eq!(
        results.len(),
        2,
        "Expected 2 references (declaration + new Child), got {}: {:#?}",
        results.len(),
        results
    );
}

/// Explicit `self::__construct()` and `Class::__construct()` forms are
/// resolved and listed as constructor references.
#[test]
fn constructor_references_include_self_and_named_calls() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_ctor_self_named.php";
    let content = r#"<?php

class Widget {
    public function __construct() {}

    public function rebuild(): void {
        self::__construct();
    }
}

function make(): void {
    Widget::__construct();
}

$w = new Widget();
"#;

    open_file(&backend, uri, content);

    // Cursor on Widget's `__construct` declaration (line 3).
    let results = backend
        .find_references(uri, content, Position::new(3, 22), true)
        .expect("should find references");

    assert_no_duplicates(
        &results,
        "constructor_references_include_self_and_named_calls",
    );

    assert!(
        has_location_on_line(&results, 3),
        "missing constructor declaration: {results:#?}"
    );
    assert!(
        has_location_on_line(&results, 6),
        "missing self::__construct() call: {results:#?}"
    );
    assert!(
        has_location_on_line(&results, 11),
        "missing Widget::__construct() call: {results:#?}"
    );
    assert!(
        has_location_on_line(&results, 14),
        "missing new Widget() site: {results:#?}"
    );
    assert_eq!(
        results.len(),
        4,
        "Expected 4 references (declaration + self + Widget + new), got {}: {:#?}",
        results.len(),
        results
    );
}

/// `new self()` and `new static()` instantiate through the `self`/`static`
/// keywords rather than a named `ClassReference`, and must be reported
/// alongside plain `new ClassName()` sites.
#[test]
fn constructor_references_include_new_self_and_static() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_ctor_new_self_static.php";
    let content = r#"<?php

class ConfigPaths {
    public function __construct() {}

    public static function home(): ConfigPaths {
        return new self();
    }

    public static function viaStatic(): ConfigPaths {
        return new static();
    }
}
"#;

    open_file(&backend, uri, content);

    // Cursor on ConfigPaths's `__construct` declaration (line 3).
    let results = backend
        .find_references(uri, content, Position::new(3, 22), true)
        .expect("should find references");

    assert_no_duplicates(
        &results,
        "constructor_references_include_new_self_and_static",
    );

    assert!(
        has_location_on_line(&results, 3),
        "missing constructor declaration: {results:#?}"
    );
    assert!(
        has_location_on_line(&results, 6),
        "missing new self() call: {results:#?}"
    );
    assert!(
        has_location_on_line(&results, 10),
        "missing new static() call: {results:#?}"
    );
    assert_eq!(
        results.len(),
        3,
        "Expected 3 references (declaration + new self + new static), got {}: {:#?}",
        results.len(),
        results
    );
}

/// A constant read off a value a reflection-based accessor returned is a
/// real reference to it, even though nothing in the accessor's signature
/// says which class comes back: the class was decided by the arguments the
/// call passed, and reading the accessor's body recovers it.
///
/// `Accessor::fetchProperty()` is `Psy\Sudo::fetchProperty()` verbatim, and
/// `Psy\Shell::VERSION` read through it is the reference this used to miss.
#[test]
fn constant_read_through_a_reflection_accessor_is_a_reference() {
    let backend = create_test_backend_with_full_stubs();
    let uri = "file:///tmp/test_refs_reflection_accessor.php";
    let content = r#"<?php

class Shell {
    const VERSION = 'v1.0.0';
}

class Configuration {
    private ?Shell $shell = null;
}

class Accessor {
    /**
     * @return mixed Value of $object->property
     */
    public static function fetchProperty($object, string $property)
    {
        $prop = self::getProperty(new \ReflectionObject($object), $property);

        return $prop->getValue($object);
    }

    private static function getProperty(\ReflectionClass $refl, string $property): \ReflectionProperty
    {
        return $refl->getProperty($property);
    }
}

function probe(Configuration $config): void {
    $shell = Accessor::fetchProperty($config, 'shell');
    echo $shell::VERSION;
}
"#;

    open_file(&backend, uri, content);

    // Cursor on `VERSION` in the constant declaration (line 3).
    let results = backend
        .find_references(uri, content, Position::new(3, 10), true)
        .expect("should find references");

    assert_no_duplicates(&results, "reflection_accessor_constant_references");
    assert!(
        has_location_on_line(&results, 3),
        "missing the declaration: {results:#?}"
    );
    assert!(
        has_location_on_line(&results, 29),
        "missing the read through the accessor: {results:#?}"
    );
    assert_eq!(
        results.len(),
        2,
        "Expected 2 references (declaration + read), got {}: {:#?}",
        results.len(),
        results
    );
}

// ─── Variable References ────────────────────────────────────────────────────

#[tokio::test]
async fn test_variable_references_same_scope() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                      // L0
        "function demo(): void {\n",    // L1
        "    $user = new User();\n",    // L2
        "    $user->name = 'Alice';\n", // L3
        "    echo $user->name;\n",      // L4
        "}\n",                          // L5
    );

    open_php(&backend, &uri, text).await;

    // Click on $user at line 3
    let locs = references_at(&backend, &uri, 3, 5, true).await;
    assert!(
        locs.len() >= 3,
        "Expected at least 3 references to $user, got {}",
        locs.len()
    );
    // All references should be in the same file.
    for loc in &locs {
        assert_eq!(loc.uri, uri);
    }
}

/// The variable an inline `@var` names is a reference to it, in a plain
/// comment that is one `@var` tag as in a docblock, whichever side of the
/// type it is written on, and above any statement.
#[tokio::test]
async fn test_variable_references_include_var_tags() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                // L0
        "function demo(iterable $all): void {\n", // L1
        "    foreach ($all as $item) {\n",        // L2
        "        /* @var Item $item */\n",        // L3
        "        /** @var $item Item */\n",       // L4
        "        /* @var $item Item */\n",        // L5
        "        if ($item->name) {\n",           // L6
        "            echo $item->name;\n",        // L7
        "        }\n",                            // L8
        "    }\n",                                // L9
        "}\n",                                    // L10
    );

    open_php(&backend, &uri, text).await;

    let locs = references_at(&backend, &uri, 7, 18, true).await;
    let mut lines: Vec<u32> = locs.iter().map(|loc| loc.range.start.line).collect();
    lines.sort_unstable();
    lines.dedup();
    assert_eq!(lines, [2, 3, 4, 5, 6, 7], "{locs:?}");
}

#[tokio::test]
async fn test_variable_references_excludes_other_scope() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                    // L0
        "function alpha(): void {\n", // L1
        "    $x = 1;\n",              // L2
        "    echo $x;\n",             // L3
        "}\n",                        // L4
        "function beta(): void {\n",  // L5
        "    $x = 2;\n",              // L6
        "    echo $x;\n",             // L7
        "}\n",                        // L8
    );

    open_php(&backend, &uri, text).await;

    // References to $x in alpha() should NOT include $x in beta().
    let locs = references_at(&backend, &uri, 2, 5, true).await;
    for loc in &locs {
        assert!(
            loc.range.start.line <= 4,
            "Reference to $x in alpha() should not appear in beta() (line {})",
            loc.range.start.line
        );
    }
}

#[tokio::test]
async fn test_variable_references_exclude_declaration() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                   // L0
        "function demo(): void {\n", // L1
        "    $val = 42;\n",          // L2
        "    echo $val;\n",          // L3
        "    $val = 99;\n",          // L4
        "}\n",                       // L5
    );

    open_php(&backend, &uri, text).await;

    // include_declaration = false: should still include usage sites
    let locs_no_decl = references_at(&backend, &uri, 3, 10, false).await;
    let locs_with_decl = references_at(&backend, &uri, 3, 10, true).await;
    // With declaration should have at least as many as without.
    assert!(
        locs_with_decl.len() >= locs_no_decl.len(),
        "with_decl ({}) should be >= no_decl ({})",
        locs_with_decl.len(),
        locs_no_decl.len()
    );
}

#[tokio::test]
async fn test_variable_references_include_compact_string() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",
        "function demo(): array {\n",
        "    $user = 'alice';\n",
        "    return compact('user');\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    let locs = references_at(&backend, &uri, 2, 6, true).await;
    assert!(
        locs.iter().any(|loc| {
            loc.range.start.line == 3
                && loc.range.start.character == 20
                && loc.range.end.character == 24
        }),
        "Expected compact('user') string contents to be included in variable references: {locs:?}"
    );
}

#[tokio::test]
async fn test_variable_references_include_compact_array_string() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",
        "function demo(): array {\n",
        "    $user = 'alice';\n",
        "    return compact(['user']);\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    let locs = references_at(&backend, &uri, 2, 6, true).await;
    assert!(
        locs.iter().any(|loc| {
            loc.range.start.line == 3
                && loc.range.start.character == 21
                && loc.range.end.character == 25
        }),
        "Expected compact(['user']) string contents to be included in variable references: {locs:?}"
    );
}

// ─── Class References ───────────────────────────────────────────────────────

#[tokio::test]
async fn test_class_references_same_file() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                      // L0
        "class Logger {\n",                             // L1
        "    public function info(): void {}\n",        // L2
        "}\n",                                          // L3
        "class Service {\n",                            // L4
        "    public function run(Logger $l): void {\n", // L5
        "        $x = new Logger();\n",                 // L6
        "    }\n",                                      // L7
        "}\n",                                          // L8
    );

    open_php(&backend, &uri, text).await;

    // Click on "Logger" on line 5 (type hint).
    let locs = references_at(&backend, &uri, 5, 27, true).await;
    // Should find: declaration (L1), type hint (L5), new (L6) = at least 3.
    assert!(
        locs.len() >= 2,
        "Expected at least 2 references to Logger, got {}",
        locs.len()
    );
}

#[tokio::test]
async fn test_class_references_exclude_declaration() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                   // L0
        "class Foo {}\n",                            // L1
        "class Bar {\n",                             // L2
        "    public function test(Foo $f): Foo {\n", // L3
        "        return new Foo();\n",               // L4
        "    }\n",                                   // L5
        "}\n",                                       // L6
    );

    open_php(&backend, &uri, text).await;

    // Without declaration: should not include the `class Foo` declaration site.
    let locs = references_at(&backend, &uri, 3, 25, false).await;
    for loc in &locs {
        // Line 1 is the declaration of class Foo.
        assert_ne!(
            loc.range.start.line, 1,
            "Should not include declaration site when include_declaration=false"
        );
    }

    // With declaration: should include line 1.
    let locs_decl = references_at(&backend, &uri, 3, 25, true).await;
    let has_decl = locs_decl.iter().any(|l| l.range.start.line == 1);
    assert!(
        has_decl,
        "Should include declaration site when include_declaration=true"
    );
}

#[tokio::test]
async fn test_class_declaration_finds_references() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                     // L0
        "class Widget {}\n",           // L1
        "function make(): Widget {\n", // L2
        "    return new Widget();\n",  // L3
        "}\n",                         // L4
    );

    open_php(&backend, &uri, text).await;

    // Click on "Widget" at the declaration (line 1).
    let locs = references_at(&backend, &uri, 1, 7, true).await;
    assert!(
        locs.len() >= 3,
        "Expected at least 3 references (decl + 2 usages), got {}",
        locs.len()
    );
}

// ─── Member Access References ───────────────────────────────────────────────

#[tokio::test]
async fn test_method_references_same_file() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                      // L0
        "class Repo {\n",                               // L1
        "    public function find(int $id): void {}\n", // L2
        "}\n",                                          // L3
        "class Controller {\n",                         // L4
        "    public function index(Repo $r): void {\n", // L5
        "        $r->find(1);\n",                       // L6
        "        $r->find(2);\n",                       // L7
        "    }\n",                                      // L8
        "}\n",                                          // L9
    );

    open_php(&backend, &uri, text).await;

    // Click on "find" at line 6 (method call).
    let locs = references_at(&backend, &uri, 6, 14, false).await;
    // Should find at least 2 call sites (L6, L7).
    assert!(
        locs.len() >= 2,
        "Expected at least 2 references to find(), got {}",
        locs.len()
    );
}

#[tokio::test]
async fn test_method_references_include_declaration() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                               // L0
        "class Repo {\n",                        // L1
        "    public function save(): void {}\n", // L2
        "}\n",                                   // L3
        "function demo(Repo $r): void {\n",      // L4
        "    $r->save();\n",                     // L5
        "}\n",                                   // L6
    );

    open_php(&backend, &uri, text).await;

    // With declaration should also include the method definition on L2.
    let locs = references_at(&backend, &uri, 5, 10, true).await;
    let has_def = locs.iter().any(|l| l.range.start.line == 2);
    assert!(
        has_def,
        "Should include method declaration when include_declaration=true"
    );
}

#[tokio::test]
async fn test_static_method_references() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                        // L0
        "class Factory {\n",                              // L1
        "    public static function create(): void {}\n", // L2
        "}\n",                                            // L3
        "function demo(): void {\n",                      // L4
        "    Factory::create();\n",                       // L5
        "    Factory::create();\n",                       // L6
        "}\n",                                            // L7
    );

    open_php(&backend, &uri, text).await;

    // Click on "create" at line 5.
    let locs = references_at(&backend, &uri, 5, 15, false).await;
    assert!(
        locs.len() >= 2,
        "Expected at least 2 references to create(), got {}",
        locs.len()
    );
}

#[tokio::test]
async fn test_property_references() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                            // L0
        "class Config {\n",                   // L1
        "    public string $name = '';\n",    // L2
        "}\n",                                // L3
        "function demo(Config $c): void {\n", // L4
        "    echo $c->name;\n",               // L5
        "    $c->name = 'test';\n",           // L6
        "}\n",                                // L7
    );

    open_php(&backend, &uri, text).await;

    // Click on "name" at line 5 (property access).
    let locs = references_at(&backend, &uri, 5, 15, false).await;
    assert!(
        locs.len() >= 2,
        "Expected at least 2 references to ->name, got {}",
        locs.len()
    );
}

// ─── Function Call References ───────────────────────────────────────────────

#[tokio::test]
async fn test_function_call_references() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                      // L0
        "function helper(): void {}\n", // L1
        "function main(): void {\n",    // L2
        "    helper();\n",              // L3
        "    helper();\n",              // L4
        "}\n",                          // L5
    );

    open_php(&backend, &uri, text).await;

    // Click on "helper" at line 3.
    let locs = references_at(&backend, &uri, 3, 6, false).await;
    assert!(
        locs.len() >= 2,
        "Expected at least 2 references to helper(), got {}",
        locs.len()
    );
}

#[tokio::test]
async fn test_function_references_include_declaration() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                // L0
        "function myFunc(): int { return 1; }\n", // L1
        "function demo(): void {\n",              // L2
        "    $x = myFunc();\n",                   // L3
        "}\n",                                    // L4
    );

    open_php(&backend, &uri, text).await;

    // With declaration should include the function definition on L1.
    let locs = references_at(&backend, &uri, 3, 11, true).await;
    let has_def = locs.iter().any(|l| l.range.start.line == 1);
    assert!(
        has_def,
        "Should include function declaration when include_declaration=true"
    );
}

// ─── Constant References ────────────────────────────────────────────────────

#[tokio::test]
async fn test_constant_references() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                    // L0
        "class Status {\n",           // L1
        "    const ACTIVE = 1;\n",    // L2
        "}\n",                        // L3
        "function demo(): void {\n",  // L4
        "    echo Status::ACTIVE;\n", // L5
        "    $x = Status::ACTIVE;\n", // L6
        "}\n",                        // L7
    );

    open_php(&backend, &uri, text).await;

    // Click on "ACTIVE" at line 5.
    let locs = references_at(&backend, &uri, 5, 20, false).await;
    assert!(
        locs.len() >= 2,
        "Expected at least 2 references to ACTIVE, got {}",
        locs.len()
    );
}

#[tokio::test]
async fn test_define_constant_references_use_reference_index_snapshot() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///constants.php").unwrap();
    let text = concat!(
        "<?php\n",                        // L0
        "define('APP_FLAG', true);\n",    // L1
        "if (APP_FLAG) { echo 'on'; }\n"  // L2
    );

    open_php(&backend, &uri, text).await;

    let locs = references_at(&backend, &uri, 2, 4, false).await;
    assert!(
        locs.iter().any(|loc| loc.range.start.line == 2),
        "Expected bare APP_FLAG usage to be found through constant references, got {locs:?}"
    );
}

// ─── self / static / parent References ──────────────────────────────────────

#[tokio::test]
async fn test_self_references() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                       // L0
        "class Item {\n",                                // L1
        "    public static function create(): self {\n", // L2
        "        return new self();\n",                  // L3
        "    }\n",                                       // L4
        "}\n",                                           // L5
        "function demo(): void {\n",                     // L6
        "    $x = new Item();\n",                        // L7
        "}\n",                                           // L8
    );

    open_php(&backend, &uri, text).await;

    // Click on "self" at line 3.  This should resolve to class Item
    // and find references to Item across the file.
    let locs = references_at(&backend, &uri, 3, 20, true).await;
    assert!(
        !locs.is_empty(),
        "Expected references when clicking on self"
    );
}

// ─── Cross-File References ──────────────────────────────────────────────────

#[tokio::test]
async fn test_class_references_cross_file() {
    let backend = create_test_backend();
    let uri_a = Uri::parse("file:///a.php").unwrap();
    let uri_b = Uri::parse("file:///b.php").unwrap();

    let text_a = concat!(
        "<?php\n",           // L0
        "class Animal {}\n", // L1
    );
    let text_b = concat!(
        "<?php\n",                                       // L0
        "class Zoo {\n",                                 // L1
        "    public function add(Animal $a): void {}\n", // L2
        "    public function get(): Animal {\n",         // L3
        "        return new Animal();\n",                // L4
        "    }\n",                                       // L5
        "}\n",                                           // L6
    );

    open_php(&backend, &uri_a, text_a).await;
    open_php(&backend, &uri_b, text_b).await;

    // Find references to Animal from file a.
    let locs = references_at(&backend, &uri_a, 1, 7, true).await;
    // Should find references in both files.
    let in_a = locs.iter().filter(|l| l.uri == uri_a).count();
    let in_b = locs.iter().filter(|l| l.uri == uri_b).count();
    assert!(
        in_a >= 1,
        "Expected at least 1 reference in a.php, got {}",
        in_a
    );
    assert!(
        in_b >= 1,
        "Expected at least 1 reference in b.php, got {}",
        in_b
    );
}

#[tokio::test]
async fn test_member_references_cross_file() {
    let backend = create_test_backend();
    let uri_a = Uri::parse("file:///a.php").unwrap();
    let uri_b = Uri::parse("file:///b.php").unwrap();

    let text_a = concat!(
        "<?php\n",                                // L0
        "class Printer {\n",                      // L1
        "    public function print(): void {}\n", // L2
        "}\n",                                    // L3
        "function useA(Printer $p): void {\n",    // L4
        "    $p->print();\n",                     // L5
        "}\n",                                    // L6
    );
    let text_b = concat!(
        "<?php\n",                             // L0
        "function useB(Printer $p): void {\n", // L1
        "    $p->print();\n",                  // L2
        "}\n",                                 // L3
    );

    open_php(&backend, &uri_a, text_a).await;
    open_php(&backend, &uri_b, text_b).await;

    // Find references to print() from file a.
    let locs = references_at(&backend, &uri_a, 5, 10, false).await;
    let in_a = locs.iter().filter(|l| l.uri == uri_a).count();
    let in_b = locs.iter().filter(|l| l.uri == uri_b).count();
    assert!(
        in_a >= 1,
        "Expected at least 1 reference in a.php, got {}",
        in_a
    );
    assert!(
        in_b >= 1,
        "Expected at least 1 reference in b.php, got {}",
        in_b
    );
}

// ─── Namespaced References ──────────────────────────────────────────────────

#[tokio::test]
async fn test_namespaced_class_references() {
    let backend = create_test_backend();
    let uri_a = Uri::parse("file:///a.php").unwrap();
    let uri_b = Uri::parse("file:///b.php").unwrap();

    let text_a = concat!(
        "<?php\n",                  // L0
        "namespace App\\Models;\n", // L1
        "class User {}\n",          // L2
    );
    let text_b = concat!(
        "<?php\n",                              // L0
        "namespace App\\Services;\n",           // L1
        "use App\\Models\\User;\n",             // L2
        "class UserService {\n",                // L3
        "    public function find(): User {\n", // L4
        "        return new User();\n",         // L5
        "    }\n",                              // L6
        "}\n",                                  // L7
    );

    open_php(&backend, &uri_a, text_a).await;
    open_php(&backend, &uri_b, text_b).await;

    // Find references to App\Models\User from declaration in a.php.
    let locs = references_at(&backend, &uri_a, 2, 7, true).await;
    let in_b = locs.iter().filter(|l| l.uri == uri_b).count();
    assert!(
        in_b >= 1,
        "Expected at least 1 cross-file namespaced reference in b.php, got {}",
        in_b
    );
}

#[tokio::test]
async fn test_braced_namespace_resolves_receiver_against_its_own_block() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///multi_ns.php").unwrap();

    let text = concat!(
        "<?php\n",                                    // L0
        "namespace Other {\n",                        // L1
        "    class Author {}\n",                      // L2
        "}\n",                                        // L3
        "namespace App {\n",                          // L4
        "    class Author {\n",                       // L5
        "        public static function make() {}\n", // L6
        "    }\n",                                    // L7
        "    function show() {\n",                    // L8
        "        Author::make();\n",                  // L9
        "    }\n",                                    // L10
        "}\n",                                        // L11
    );

    open_php(&backend, &uri, text).await;

    // `make` at L6 is declared on `App\Author`; the call at L9 sits in the
    // same `App` block, so it must be found even though `Other\Author` is
    // declared first in the file.
    let locs = references_at(&backend, &uri, 6, 31, false).await;
    assert!(
        locs.iter().any(|l| l.range.start.line == 9),
        "Expected a reference at L9 (Author::make() in the `App` namespace), got {:?}",
        locs
    );
}

// ─── Edge Cases ─────────────────────────────────────────────────────────────

#[tokio::test]
async fn test_no_references_on_whitespace() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",        // L0
        "\n",             // L1
        "class Foo {}\n", // L2
    );

    open_php(&backend, &uri, text).await;

    // Click on empty line — should return None / empty.
    assert!(
        references_at(&backend, &uri, 1, 0, true).await.is_empty(),
        "Expected no references on whitespace"
    );
}

#[tokio::test]
async fn test_variable_parameter_reference() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                  // L0
        "function greet(string $name): string {\n", // L1
        "    return 'Hello ' . $name;\n",           // L2
        "}\n",                                      // L3
    );

    open_php(&backend, &uri, text).await;

    // Click on $name at usage (line 2).
    let locs = references_at(&backend, &uri, 2, 25, true).await;
    assert!(
        locs.len() >= 2,
        "Expected at least 2 references (param + usage), got {}",
        locs.len()
    );
}

#[tokio::test]
async fn test_results_sorted_by_position() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                   // L0
        "class X {}\n",                              // L1
        "function a(X $x): X { return new X(); }\n", // L2
        "function b(X $x): X { return new X(); }\n", // L3
    );

    open_php(&backend, &uri, text).await;

    let locs = references_at(&backend, &uri, 2, 12, true).await;
    // Verify results are sorted by line then character.
    for window in locs.windows(2) {
        let a = &window[0];
        let b = &window[1];
        let a_before_b = (a.uri.as_str(), a.range.start.line, a.range.start.character)
            <= (b.uri.as_str(), b.range.start.line, b.range.start.character);
        assert!(
            a_before_b,
            "Results should be sorted: {:?} should come before {:?}",
            a.range.start, b.range.start
        );
    }
}

#[tokio::test]
async fn test_class_extends_references() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                           // L0
        "class Base {}\n",                   // L1
        "class Child extends Base {}\n",     // L2
        "function demo(Base $b): void {}\n", // L3
    );

    open_php(&backend, &uri, text).await;

    // Find references to Base — should include extends clause and type hint.
    let locs = references_at(&backend, &uri, 1, 7, true).await;
    assert!(
        locs.len() >= 3,
        "Expected at least 3 references (decl + extends + param), got {}",
        locs.len()
    );
}

#[tokio::test]
async fn test_interface_implements_references() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                   // L0
        "interface Loggable {}\n",                   // L1
        "class FileLogger implements Loggable {}\n", // L2
        "function log(Loggable $l): void {}\n",      // L3
    );

    open_php(&backend, &uri, text).await;

    let locs = references_at(&backend, &uri, 1, 12, true).await;
    assert!(
        locs.len() >= 3,
        "Expected at least 3 references (decl + implements + param), got {}",
        locs.len()
    );
}

#[tokio::test]
async fn test_foreach_variable_references() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                           // L0
        "function demo(): void {\n",         // L1
        "    $items = [1, 2, 3];\n",         // L2
        "    foreach ($items as $item) {\n", // L3
        "        echo $item;\n",             // L4
        "        echo $item + 1;\n",         // L5
        "    }\n",                           // L6
        "}\n",                               // L7
    );

    open_php(&backend, &uri, text).await;

    // Click on $item at line 4.
    let locs = references_at(&backend, &uri, 4, 14, true).await;
    assert!(
        locs.len() >= 2,
        "Expected at least 2 references to $item (foreach var + usages), got {}",
        locs.len()
    );
}

#[tokio::test]
async fn test_static_property_references() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                          // L0
        "class Counter {\n",                                // L1
        "    public static int $count = 0;\n",              // L2
        "    public static function increment(): void {\n", // L3
        "        self::$count++;\n",                        // L4
        "    }\n",                                          // L5
        "}\n",                                              // L6
        "function demo(): void {\n",                        // L7
        "    Counter::$count = 5;\n",                       // L8
        "}\n",                                              // L9
    );

    open_php(&backend, &uri, text).await;

    // Click on $count at line 4.
    let locs = references_at(&backend, &uri, 4, 16, false).await;
    assert!(
        locs.len() >= 2,
        "Expected at least 2 references to static $count, got {}",
        locs.len()
    );
}

#[tokio::test]
async fn test_this_property_references() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                               // L0
        "class Person {\n",                                      // L1
        "    public string $email = '';\n",                      // L2
        "    public function setEmail(string $email): void {\n", // L3
        "        $this->email = $email;\n",                      // L4
        "    }\n",                                               // L5
        "    public function getEmail(): string {\n",            // L6
        "        return $this->email;\n",                        // L7
        "    }\n",                                               // L8
        "}\n",                                                   // L9
    );

    open_php(&backend, &uri, text).await;

    // Click on "email" at line 4 (property access via $this->).
    let locs = references_at(&backend, &uri, 4, 17, false).await;
    assert!(
        locs.len() >= 2,
        "Expected at least 2 references to ->email, got {}",
        locs.len()
    );
}

#[tokio::test]
async fn test_multiple_files_function_references() {
    let backend = create_test_backend();
    let uri_a = Uri::parse("file:///helpers.php").unwrap();
    let uri_b = Uri::parse("file:///main.php").unwrap();

    let text_a = concat!(
        "<?php\n",                                        // L0
        "function format_name(string $name): string {\n", // L1
        "    return ucfirst($name);\n",                   // L2
        "}\n",                                            // L3
    );
    let text_b = concat!(
        "<?php\n",                          // L0
        "function demo(): void {\n",        // L1
        "    $x = format_name('alice');\n", // L2
        "    $y = format_name('bob');\n",   // L3
        "}\n",                              // L4
    );

    open_php(&backend, &uri_a, text_a).await;
    open_php(&backend, &uri_b, text_b).await;

    // Find references to format_name from file b.
    let locs = references_at(&backend, &uri_b, 2, 11, false).await;
    assert!(
        locs.len() >= 2,
        "Expected at least 2 call-site references across files, got {}",
        locs.len()
    );
}

// ─── $this References (file-local, not cross-file class search) ─────────────

#[tokio::test]
async fn test_this_is_file_local_not_cross_file() {
    let backend = create_test_backend();
    let uri_a = Uri::parse("file:///a.php").unwrap();
    let uri_b = Uri::parse("file:///b.php").unwrap();

    let text_a = concat!(
        "<?php\n",                             // L0
        "class Foo {\n",                       // L1
        "    public function bar(): void {\n", // L2
        "        $this->baz();\n",             // L3
        "    }\n",                             // L4
        "}\n",                                 // L5
    );
    let text_b = concat!(
        "<?php\n",                         // L0
        "function demo(Foo $f): void {\n", // L1
        "    $f->baz();\n",                // L2
        "}\n",                             // L3
    );

    open_php(&backend, &uri_a, text_a).await;
    open_php(&backend, &uri_b, text_b).await;

    // Click on $this at line 3 of a.php.
    let locs = references_at(&backend, &uri_a, 3, 9, true).await;

    // All results must be in the same file — $this is not a cross-file
    // class reference.
    for loc in &locs {
        assert_eq!(
            loc.uri, uri_a,
            "$this references should stay within the current file, but found one in {}",
            loc.uri
        );
    }
}

#[tokio::test]
async fn test_this_references_within_class() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                          // L0
        "class Account {\n",                                // L1
        "    public string $name = '';\n",                  // L2
        "    public function getName(): string {\n",        // L3
        "        return $this->name;\n",                    // L4
        "    }\n",                                          // L5
        "    public function setName(string $n): void {\n", // L6
        "        $this->name = $n;\n",                      // L7
        "    }\n",                                          // L8
        "    public function self_ref(): self {\n",         // L9
        "        return $this;\n",                          // L10
        "    }\n",                                          // L11
        "}\n",                                              // L12
    );

    open_php(&backend, &uri, text).await;

    // Click on $this at line 4.
    let locs = references_at(&backend, &uri, 4, 16, true).await;
    // Should find at least 3 occurrences of $this (L4, L7, L10).
    assert!(
        locs.len() >= 3,
        "Expected at least 3 $this references in Account, got {}",
        locs.len()
    );
    for loc in &locs {
        assert_eq!(loc.uri, uri);
    }
}

#[tokio::test]
async fn test_this_scoped_to_enclosing_class() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                            // L0
        "class Alpha {\n",                    // L1
        "    public function go(): void {\n", // L2
        "        $this->run();\n",            // L3
        "    }\n",                            // L4
        "}\n",                                // L5
        "class Beta {\n",                     // L6
        "    public function go(): void {\n", // L7
        "        $this->run();\n",            // L8
        "    }\n",                            // L9
        "}\n",                                // L10
    );

    open_php(&backend, &uri, text).await;

    // Click on $this inside Alpha (line 3).
    let locs = references_at(&backend, &uri, 3, 9, true).await;
    // Should NOT include $this from Beta on line 8.
    for loc in &locs {
        assert!(
            loc.range.start.line < 5,
            "$this in Alpha should not include Beta's $this on line {}",
            loc.range.start.line
        );
    }
    assert!(!locs.is_empty(), "Should find at least one $this in Alpha");
}

// ─── Method Declaration Triggers Find References ────────────────────────────

#[tokio::test]
async fn test_method_declaration_triggers_references() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                                              // L0
        "class Converter {\n",                                                  // L1
        "    public static function toListOfString(iterable $values): array\n", // L2
        "    {\n",                                                              // L3
        "        self::toListOfString($values);\n",                             // L4
        "    }\n",                                                              // L5
        "}\n",                                                                  // L6
    );

    open_php(&backend, &uri, text).await;

    // Click on the method NAME at the declaration site (line 2).
    // "    public static function toListOfString(..."
    // "toListOfString" starts at character 27.
    let locs = references_at(&backend, &uri, 2, 30, true).await;
    assert!(
        locs.len() >= 2,
        "Clicking on method declaration should find references; got {} locations",
        locs.len()
    );
    // Should include the call site on L4.
    let has_call = locs.iter().any(|l| l.range.start.line == 4);
    assert!(
        has_call,
        "Should include the self::toListOfString call on line 4"
    );
}

#[tokio::test]
async fn test_property_declaration_triggers_references() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                              // L0
        "class Box {\n",                        // L1
        "    public int $size = 0;\n",          // L2
        "    public function grow(): void {\n", // L3
        "        $this->size++;\n",             // L4
        "    }\n",                              // L5
        "}\n",                                  // L6
    );

    open_php(&backend, &uri, text).await;

    // Click on the property name at the declaration (line 2).
    // "    public int $size = 0;"
    // "$size" starts at character 15.
    let locs = references_at(&backend, &uri, 2, 16, true).await;
    assert!(
        locs.len() >= 2,
        "Clicking on property declaration should find references; got {} locations",
        locs.len()
    );
    let has_usage = locs.iter().any(|l| l.range.start.line == 4);
    assert!(has_usage, "Should include the $this->size usage on line 4");
}

#[tokio::test]
async fn test_constant_declaration_triggers_references() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                               // L0
        "class Limit {\n",                       // L1
        "    const MAX = 100;\n",                // L2
        "    public function check(): bool {\n", // L3
        "        return self::MAX > 0;\n",       // L4
        "    }\n",                               // L5
        "}\n",                                   // L6
    );

    open_php(&backend, &uri, text).await;

    // Click on the constant name at the declaration (line 2).
    // "    const MAX = 100;"
    // "MAX" starts at character 10.
    let locs = references_at(&backend, &uri, 2, 11, true).await;
    assert!(
        locs.len() >= 2,
        "Clicking on constant declaration should find references; got {} locations",
        locs.len()
    );
    let has_usage = locs.iter().any(|l| l.range.start.line == 4);
    assert!(has_usage, "Should include the self::MAX usage on line 4");
}

#[tokio::test]
async fn test_method_declaration_cross_file() {
    let backend = create_test_backend();
    let uri_a = Uri::parse("file:///a.php").unwrap();
    let uri_b = Uri::parse("file:///b.php").unwrap();

    let text_a = concat!(
        "<?php\n",                                         // L0
        "class Formatter {\n",                             // L1
        "    public function format(string $s): string\n", // L2
        "    {\n",                                         // L3
        "        return $s;\n",                            // L4
        "    }\n",                                         // L5
        "}\n",                                             // L6
    );
    let text_b = concat!(
        "<?php\n",                               // L0
        "function demo(Formatter $f): void {\n", // L1
        "    $f->format('hello');\n",            // L2
        "}\n",                                   // L3
    );

    open_php(&backend, &uri_a, text_a).await;
    open_php(&backend, &uri_b, text_b).await;

    // Click on method name at the declaration in a.php (line 2).
    let locs = references_at(&backend, &uri_a, 2, 23, true).await;
    let in_b = locs.iter().filter(|l| l.uri == uri_b).count();
    assert!(
        in_b >= 1,
        "Method declaration should find cross-file call site; got {} in b.php",
        in_b
    );
}

// ─── Class-Aware Member Filtering ───────────────────────────────────────────

#[tokio::test]
async fn test_unrelated_class_same_method_excluded() {
    // Two unrelated classes with the same method name.  Find References
    // on one should NOT return results from the other.
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                            // L0
        "class MyClass {\n",                                  // L1
        "    public function save(): void {}\n",              // L2
        "}\n",                                                // L3
        "class OtherClass {\n",                               // L4
        "    public function save(): void {}\n",              // L5
        "}\n",                                                // L6
        "function demo(MyClass $a, OtherClass $b): void {\n", // L7
        "    $a->save();\n",                                  // L8
        "    $b->save();\n",                                  // L9
        "}\n",                                                // L10
    );

    open_php(&backend, &uri, text).await;

    // Click on save() at L8 ($a->save(), where $a: MyClass).
    let locs = references_at(&backend, &uri, 8, 10, false).await;

    // Should include L8 ($a->save()) but NOT L9 ($b->save()).
    let lines: Vec<u32> = locs.iter().map(|l| l.range.start.line).collect();
    assert!(
        lines.contains(&8),
        "Should find $a->save() on L8; got lines: {:?}",
        lines
    );
    assert!(
        !lines.contains(&9),
        "Should NOT find $b->save() on L9 (unrelated class); got lines: {:?}",
        lines
    );
}

#[tokio::test]
async fn test_unrelated_class_same_method_excluded_cross_file() {
    // Cross-file: two unrelated classes with the same method name.
    let backend = create_test_backend();
    let uri_a = Uri::parse("file:///a.php").unwrap();
    let uri_b = Uri::parse("file:///b.php").unwrap();

    let text_a = concat!(
        "<?php\n",                               // L0
        "class MyClass {\n",                     // L1
        "    public function save(): void {}\n", // L2
        "}\n",                                   // L3
        "class OtherClass {\n",                  // L4
        "    public function save(): void {}\n", // L5
        "}\n",                                   // L6
    );
    let text_b = concat!(
        "<?php\n",                                         // L0
        "function useMyClass(MyClass $m): void {\n",       // L1
        "    $m->save();\n",                               // L2
        "}\n",                                             // L3
        "function useOtherClass(OtherClass $o): void {\n", // L4
        "    $o->save();\n",                               // L5
        "}\n",                                             // L6
    );

    open_php(&backend, &uri_a, text_a).await;
    open_php(&backend, &uri_b, text_b).await;

    // Find references to MyClass::save() from its declaration (L2 in a.php).
    // "save" starts at character 20 in "    public function save(): void {}"
    let locs = references_at(&backend, &uri_a, 2, 21, true).await;

    // b.php should have $m->save() (L2) but NOT $o->save() (L5).
    let b_lines: Vec<u32> = locs
        .iter()
        .filter(|l| l.uri == uri_b)
        .map(|l| l.range.start.line)
        .collect();
    assert!(
        b_lines.contains(&2),
        "Should find $m->save() on L2 of b.php; got lines: {:?}",
        b_lines
    );
    assert!(
        !b_lines.contains(&5),
        "Should NOT find $o->save() on L5 of b.php (unrelated class); got lines: {:?}",
        b_lines
    );

    // The declaration of OtherClass::save() (L5 in a.php) should also be excluded.
    let a_lines: Vec<u32> = locs
        .iter()
        .filter(|l| l.uri == uri_a)
        .map(|l| l.range.start.line)
        .collect();
    assert!(
        a_lines.contains(&2),
        "Should include MyClass::save() declaration on L2 of a.php; got: {:?}",
        a_lines
    );
    assert!(
        !a_lines.contains(&5),
        "Should NOT include OtherClass::save() declaration on L5 of a.php; got: {:?}",
        a_lines
    );
}

#[tokio::test]
async fn method_references_type_receivers_without_walking_unrelated_bodies() {
    // A candidate file holds the searched access in one body among
    // several.  Only that body gets its variable scopes built, so the
    // bodies around it must neither contribute their own `$item` to the
    // answer nor be needed for it.
    let backend = create_test_backend();
    let uri_a = Uri::parse("file:///a.php").unwrap();
    let uri_b = Uri::parse("file:///b.php").unwrap();

    let text_a = concat!(
        "<?php\n",                               // L0
        "class Target {\n",                      // L1
        "    public function save(): void {}\n", // L2
        "}\n",                                   // L3
        "class Decoy {\n",                       // L4
        "    public function save(): void {}\n", // L5
        "    public function run(): void {}\n",  // L6
        "}\n",                                   // L7
    );
    let text_b = concat!(
        "<?php\n",                          // L0
        "class Holder {\n",                 // L1
        "    public function before() {\n", // L2
        "        $item = new Decoy();\n",   // L3
        "        $item->run();\n",          // L4
        "    }\n",                          // L5
        "    public function middle() {\n", // L6
        "        $item = new Target();\n",  // L7
        "        $item->save();\n",         // L8
        "        $item->save();\n",         // L9
        "    }\n",                          // L10
        "    public function after() {\n",  // L11
        "        $item = new Decoy();\n",   // L12
        "        $item->run();\n",          // L13
        "    }\n",                          // L14
        "}\n",                              // L15
    );

    open_php(&backend, &uri_a, text_a).await;
    open_php(&backend, &uri_b, text_b).await;

    // Find references to Target::save() from its declaration.
    let locs = references_at(&backend, &uri_a, 2, 21, false).await;

    let b_lines: Vec<u32> = locs
        .iter()
        .filter(|l| l.uri == uri_b)
        .map(|l| l.range.start.line)
        .collect();
    assert_eq!(
        b_lines,
        vec![8, 9],
        "Both `save()` calls in middle() should resolve to Target; got: {:?}",
        b_lines
    );

    // The same search for Decoy::save() finds nothing in b.php: the
    // `$item` the skipped bodies hold is a Decoy, but neither body
    // calls `save()` on it.
    let decoy_locs = references_at(&backend, &uri_a, 5, 21, false).await;
    assert!(
        !decoy_locs.iter().any(|l| l.uri == uri_b),
        "Decoy::save() has no call sites; got: {:?}",
        decoy_locs
    );
}

#[tokio::test]
async fn test_inherited_method_references_included() {
    // A child class inherits a method from its parent.  Find References
    // on the parent's method should include calls via the child.
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                    // L0
        "class Base {\n",                             // L1
        "    public function save(): void {}\n",      // L2
        "}\n",                                        // L3
        "class Child extends Base {}\n",              // L4
        "function demo(Base $a, Child $b): void {\n", // L5
        "    $a->save();\n",                          // L6
        "    $b->save();\n",                          // L7
        "}\n",                                        // L8
    );

    open_php(&backend, &uri, text).await;

    // Click on save() at L6 ($a->save(), $a: Base).
    let locs = references_at(&backend, &uri, 6, 10, false).await;

    let lines: Vec<u32> = locs.iter().map(|l| l.range.start.line).collect();
    assert!(
        lines.contains(&6),
        "Should find $a->save() on L6; got lines: {:?}",
        lines
    );
    assert!(
        lines.contains(&7),
        "Should find $b->save() on L7 (Child extends Base); got lines: {:?}",
        lines
    );
}

#[tokio::test]
async fn test_interface_method_references_included() {
    // A class implements an interface.  Find References on the interface's
    // method should include calls via the implementing class.
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                         // L0
        "interface Saveable {\n",                          // L1
        "    public function save(): void;\n",             // L2
        "}\n",                                             // L3
        "class Record implements Saveable {\n",            // L4
        "    public function save(): void {}\n",           // L5
        "}\n",                                             // L6
        "function demo(Saveable $s, Record $r): void {\n", // L7
        "    $s->save();\n",                               // L8
        "    $r->save();\n",                               // L9
        "}\n",                                             // L10
    );

    open_php(&backend, &uri, text).await;

    // Click on save() at L8 ($s->save(), $s: Saveable).
    let locs = references_at(&backend, &uri, 8, 10, false).await;

    let lines: Vec<u32> = locs.iter().map(|l| l.range.start.line).collect();
    assert!(
        lines.contains(&8),
        "Should find $s->save() on L8; got lines: {:?}",
        lines
    );
    assert!(
        lines.contains(&9),
        "Should find $r->save() on L9 (Record implements Saveable); got lines: {:?}",
        lines
    );
}

#[tokio::test]
async fn test_static_method_unrelated_class_excluded() {
    // Two unrelated classes with the same static method name.
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                        // L0
        "class Alpha {\n",                                // L1
        "    public static function create(): void {}\n", // L2
        "}\n",                                            // L3
        "class Beta {\n",                                 // L4
        "    public static function create(): void {}\n", // L5
        "}\n",                                            // L6
        "function demo(): void {\n",                      // L7
        "    Alpha::create();\n",                         // L8
        "    Beta::create();\n",                          // L9
        "}\n",                                            // L10
    );

    open_php(&backend, &uri, text).await;

    // Click on create() at L8 (Alpha::create()).
    let locs = references_at(&backend, &uri, 8, 14, false).await;

    let lines: Vec<u32> = locs.iter().map(|l| l.range.start.line).collect();
    assert!(
        lines.contains(&8),
        "Should find Alpha::create() on L8; got lines: {:?}",
        lines
    );
    assert!(
        !lines.contains(&9),
        "Should NOT find Beta::create() on L9 (unrelated class); got lines: {:?}",
        lines
    );
}

#[tokio::test]
async fn test_self_static_method_references_scoped() {
    // self:: and static:: calls should be scoped to the enclosing class.
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                       // L0
        "class Foo {\n",                                 // L1
        "    public static function build(): void {}\n", // L2
        "    public function demo(): void {\n",          // L3
        "        self::build();\n",                      // L4
        "    }\n",                                       // L5
        "}\n",                                           // L6
        "class Bar {\n",                                 // L7
        "    public static function build(): void {}\n", // L8
        "    public function demo(): void {\n",          // L9
        "        self::build();\n",                      // L10
        "    }\n",                                       // L11
        "}\n",                                           // L12
    );

    open_php(&backend, &uri, text).await;

    // Click on build() at L4 (self::build() inside Foo).
    let locs = references_at(&backend, &uri, 4, 16, false).await;

    let lines: Vec<u32> = locs.iter().map(|l| l.range.start.line).collect();
    assert!(
        lines.contains(&4),
        "Should find self::build() on L4 (inside Foo); got lines: {:?}",
        lines
    );
    assert!(
        !lines.contains(&10),
        "Should NOT find self::build() on L10 (inside Bar, unrelated); got lines: {:?}",
        lines
    );
}

#[tokio::test]
async fn test_unresolvable_variable_excluded_when_member_scope_known() {
    // Once a member search has a resolved receiver scope, unresolved
    // receivers with the same member name should not be included. In large
    // projects, common methods such as `find` otherwise match unrelated
    // untyped services and repositories.
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                       // L0
        "class MyClass {\n",                             // L1
        "    public function save(): void {}\n",         // L2
        "}\n",                                           // L3
        "function demo(MyClass $a, $unknown): void {\n", // L4
        "    $a->save();\n",                             // L5
        "    $unknown->save();\n",                       // L6
        "}\n",                                           // L7
    );

    open_php(&backend, &uri, text).await;

    // Click on save() at L5 ($a->save(), $a: MyClass).
    let locs = references_at(&backend, &uri, 5, 10, false).await;

    let lines: Vec<u32> = locs.iter().map(|l| l.range.start.line).collect();
    assert!(
        lines.contains(&5),
        "Should find $a->save() on L5; got lines: {:?}",
        lines
    );
    assert!(
        !lines.contains(&6),
        "Should NOT include unresolved $unknown->save() on L6; got lines: {:?}",
        lines
    );
}

#[tokio::test]
async fn test_overridden_find_excludes_base_repository_and_unresolved_calls() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                                          // L0
        "class ServiceEntityRepository {\n",                                // L1
        "    public function find(int $id): object {}\n",                   // L2
        "}\n",                                                              // L3
        "class NotificationRepository extends ServiceEntityRepository {\n", // L4
        "    public function find(int $id): object {}\n",                   // L5
        "}\n",                                                              // L6
        "class UserRepository extends ServiceEntityRepository {\n",         // L7
        "    public function find(int $id): object {}\n",                   // L8
        "}\n",                                                              // L9
        "function demo(NotificationRepository $notifications, ServiceEntityRepository $base, UserRepository $users, $managerRegistry, $unknown): void {\n", // L10
        "    $notifications->find(1);\n", // L11
        "    $base->find(2);\n",          // L12
        "    $users->find(3);\n",         // L13
        "    $notificationRepository = $managerRegistry->getManager()->getRepository(NotificationImpl::class);\n", // L14
        "    $notificationRepository->find(4);\n", // L15
        "    $unknown->find(5);\n",                // L16
        "}\n",                                     // L17
    );

    open_php(&backend, &uri, text).await;

    let locs = references_at(&backend, &uri, 5, 21, true).await;
    let lines: Vec<u32> = locs.iter().map(|l| l.range.start.line).collect();

    assert!(
        lines.contains(&5),
        "Should include NotificationRepository::find declaration on L5; got lines: {:?}",
        lines
    );
    assert!(
        lines.contains(&11),
        "Should include $notifications->find() on L11; got lines: {:?}",
        lines
    );
    assert!(
        !lines.contains(&15),
        "Should NOT include unresolved $notificationRepository->find() on L15 — receivers are matched by resolved type, never by variable name; got lines: {:?}",
        lines
    );
    assert!(
        !lines.contains(&2),
        "Should NOT include base ServiceEntityRepository::find declaration on L2; got lines: {:?}",
        lines
    );
    assert!(
        !lines.contains(&8),
        "Should NOT include sibling UserRepository::find declaration on L8; got lines: {:?}",
        lines
    );
    assert!(
        !lines.contains(&12),
        "Should NOT include base-typed $base->find() on L12; got lines: {:?}",
        lines
    );
    assert!(
        !lines.contains(&13),
        "Should NOT include sibling $users->find() on L13; got lines: {:?}",
        lines
    );
    assert!(
        !lines.contains(&16),
        "Should NOT include unresolved $unknown->find() on L16; got lines: {:?}",
        lines
    );
}

#[tokio::test]
async fn test_concrete_method_references_include_interface_typed_calls() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                                           // L0
        "namespace App;\n",                                                  // L1
        "class Notification {}\n",                                           // L2
        "interface NotificationGateway {\n",                                 // L3
        "    public function insert(Notification $notification): void;\n",   // L4
        "}\n",                                                               // L5
        "interface UserGateway {\n",                                         // L6
        "    public function insert(Notification $notification): void;\n",   // L7
        "}\n",                                                               // L8
        "class NotificationRepository implements NotificationGateway {\n",   // L9
        "    public function insert(Notification $notification): void {}\n", // L10
        "}\n",                                                               // L11
        "class AddNotification {\n",                                         // L12
        "    public function __construct(private readonly NotificationGateway $notificationGateway) {}\n", // L13
        "    public function execute(Notification $notification): void {\n", // L14
        "        $this->notificationGateway->insert($notification);\n",      // L15
        "    }\n",                                                           // L16
        "}\n",                                                               // L17
        "class AddUser {\n",                                                 // L18
        "    public function __construct(private readonly UserGateway $userGateway) {}\n", // L19
        "    public function execute(Notification $notification): void {\n", // L20
        "        $this->userGateway->insert($notification);\n",              // L21
        "    }\n",                                                           // L22
        "}\n",                                                               // L23
    );

    open_php(&backend, &uri, text).await;

    let locs = references_at(&backend, &uri, 10, 21, true).await;
    let lines: Vec<u32> = locs.iter().map(|l| l.range.start.line).collect();

    assert!(
        lines.contains(&4),
        "Should include NotificationGateway::insert declaration on L4; got lines: {:?}",
        lines
    );
    assert!(
        lines.contains(&10),
        "Should include NotificationRepository::insert declaration on L10; got lines: {:?}",
        lines
    );
    assert!(
        lines.contains(&15),
        "Should include interface-typed $notificationGateway->insert() on L15; got lines: {:?}",
        lines
    );
    assert!(
        !lines.contains(&7),
        "Should NOT include unrelated UserGateway::insert declaration on L7; got lines: {:?}",
        lines
    );
    assert!(
        !lines.contains(&21),
        "Should NOT include unrelated $userGateway->insert() on L21; got lines: {:?}",
        lines
    );
}

#[tokio::test]
async fn test_this_method_references_excludes_unrelated() {
    // $this->method() inside one class should not match $this->method()
    // inside an unrelated class with the same method name.
    // Note: $this references are currently file-local, but the member
    // reference search is cross-file.  This test checks the member
    // name filtering when triggered from a $this-> call site.
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                    // L0
        "class Dog {\n",                              // L1
        "    public function speak(): void {}\n",     // L2
        "    public function demo(): void {\n",       // L3
        "        $this->speak();\n",                  // L4
        "    }\n",                                    // L5
        "}\n",                                        // L6
        "class Cat {\n",                              // L7
        "    public function speak(): void {}\n",     // L8
        "    public function demo(): void {\n",       // L9
        "        $this->speak();\n",                  // L10
        "    }\n",                                    // L11
        "}\n",                                        // L12
        "function outside(Dog $d, Cat $c): void {\n", // L13
        "    $d->speak();\n",                         // L14
        "    $c->speak();\n",                         // L15
        "}\n",                                        // L16
    );

    open_php(&backend, &uri, text).await;

    // Click on speak() at L14 ($d->speak(), $d: Dog).
    let locs = references_at(&backend, &uri, 14, 10, true).await;

    let lines: Vec<u32> = locs.iter().map(|l| l.range.start.line).collect();
    assert!(
        lines.contains(&14),
        "Should find $d->speak() on L14; got lines: {:?}",
        lines
    );
    assert!(
        lines.contains(&2),
        "Should include Dog::speak() declaration on L2; got lines: {:?}",
        lines
    );
    assert!(
        lines.contains(&4),
        "Should include $this->speak() inside Dog on L4; got lines: {:?}",
        lines
    );
    assert!(
        !lines.contains(&8),
        "Should NOT include Cat::speak() declaration on L8; got lines: {:?}",
        lines
    );
    assert!(
        !lines.contains(&10),
        "Should NOT include $this->speak() inside Cat on L10; got lines: {:?}",
        lines
    );
    assert!(
        !lines.contains(&15),
        "Should NOT include $c->speak() on L15 (unrelated class); got lines: {:?}",
        lines
    );
}

/// The text each reference to `needle` in `source` covers, in order.
async fn texts_referring_to(source: &str, needle: &str) -> Vec<String> {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    open_php(&backend, &uri, source).await;
    let (line, character) = line_char_of(source, needle);
    references_at(&backend, &uri, line, character, false)
        .await
        .iter()
        .map(|found| {
            assert_eq!(found.range.start.line, found.range.end.line);
            let line = source.lines().nth(found.range.start.line as usize).unwrap();
            line[found.range.start.character as usize..found.range.end.character as usize]
                .to_string()
        })
        .collect()
}

#[tokio::test]
async fn calling_an_object_is_a_reference_to_its_invoke() {
    let source = r#"<?php
class Charge {
    public function __invoke(int $n): int { return $n; }
}
class Job {
    public function __construct(private Charge $charge) {}
    public function run(Charge $do, Closure $other): int {
        $other(1);
        $make = $do(...);
        return $do(1) + ($this->charge)(2) + $do->__invoke(3) + (new Charge)(4);
    }
}
"#;
    let calls = ["$do", "$do", "($this->charge)", "__invoke", "(new Charge)"];
    assert_eq!(texts_referring_to(source, "__invoke(int").await, calls);
    assert_eq!(texts_referring_to(source, "__invoke(3)").await, calls);
    assert_eq!(
        texts_referring_to(source, "$do(1)").await,
        ["$do", "$do", "$do"],
        "the variable that is called is still the variable"
    );
}

/// The called values a class can be told for, however they are written.
#[tokio::test]
async fn an_object_called_through_any_expression_is_a_reference() {
    let source = r#"<?php
trait Runs { public function __invoke(int $n = 0): static { return $this; } }
class Base { use Runs; public ?Base $next = null; public static Base $shared; }
class Child extends Base {
    public function again(): void { $this(1); parent::__invoke(2); }
}
enum Mode { case On; public function __invoke(): int { return 1; } }
function make(): Child { return new Child(); }
/** @param array{k: Child} $map */
function run(array $map, ?Base $maybe, Mode $mode): void {
    $map['k'](1);
    make()(2);
    (Base::$shared)(3);
    ($maybe?->next)(4);
    ($made = new Child())(5);
    $mode(6);
    (Mode::On)(7);
    'strtolower'('A');
    Base::$maybe(8);
}
"#;
    assert_eq!(
        texts_referring_to(source, "__invoke(int").await,
        [
            "$this",
            "__invoke",
            "$map['k']",
            "make()",
            "(Base::$shared)",
            "($maybe?->next)",
            "($made = new Child())",
        ]
    );
    assert_eq!(
        texts_referring_to(source, "__invoke():").await,
        ["$mode", "(Mode::On)"]
    );
}

#[cfg(feature = "laravel")]
#[tokio::test]
async fn calling_an_object_in_a_template_is_a_reference_to_its_invoke() {
    let backend = create_test_backend();
    let class_uri = Uri::parse("file:///Charge.php").unwrap();
    let class = "<?php\nclass Charge { public function __invoke(int $n): int { return $n; } }\n";
    open_php(&backend, &class_uri, class).await;
    let view_uri = Uri::parse("file:///resources/views/pay.blade.php").unwrap();
    let view = "@php /** @var Charge $charge */ @endphp\n<b>📚 {{ $charge(1) }}</b>\n";
    open_php(&backend, &view_uri, view).await;

    let (line, character) = line_char_of(class, "__invoke");
    let found = references_at(&backend, &class_uri, line, character, false).await;
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].uri, view_uri);
    assert_eq!(found[0].range.start, Position::new(1, 9));
    assert_eq!(found[0].range.end, Position::new(1, 16));
}

/// The value may as well be a closure.
#[tokio::test]
async fn a_called_value_of_no_known_class_is_no_reference_to_an_invoke() {
    let source =
        "<?php\nfunction f($any, Closure $show): void { $any->__invoke(1); $any(2); $show(3); }\n";
    assert_eq!(texts_referring_to(source, "__invoke").await, ["__invoke"]);
}

// ─── PHPDoc @property and @method References ────────────────────────────────

#[tokio::test]
async fn test_phpdoc_property_references_from_usage() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                              // L0
        "/**\n",                                // L1
        " * @property string $email\n",         // L2
        " */\n",                                // L3
        "class User {\n",                       // L4
        "    public function demo(): void {\n", // L5
        "        echo $this->email;\n",         // L6
        "    }\n",                              // L7
        "}\n",                                  // L8
        "$u = new User();\n",                   // L9
        "echo $u->email;\n",                    // L10
    );

    open_php(&backend, &uri, text).await;

    // Click on "email" at line 10 ($u->email).
    let locs = references_at(&backend, &uri, 10, 13, true).await;
    assert!(
        locs.len() >= 3,
        "Expected at least 3 references to email (declaration + 2 usages), got {}",
        locs.len()
    );

    // Should include the @property declaration (line 2).
    let has_declaration = locs.iter().any(|l| l.range.start.line == 2);
    assert!(
        has_declaration,
        "Should include the @property declaration on line 2"
    );

    // Should include the $this->email usage (line 6).
    let has_this_usage = locs.iter().any(|l| l.range.start.line == 6);
    assert!(
        has_this_usage,
        "Should include the $this->email usage on line 6"
    );

    // Should include the $u->email usage (line 10).
    let has_external_usage = locs.iter().any(|l| l.range.start.line == 10);
    assert!(
        has_external_usage,
        "Should include the $u->email usage on line 10"
    );
}

#[tokio::test]
async fn test_phpdoc_property_references_from_declaration() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                              // L0
        "/**\n",                                // L1
        " * @property string $email\n",         // L2
        " */\n",                                // L3
        "class User {\n",                       // L4
        "    public function demo(): void {\n", // L5
        "        echo $this->email;\n",         // L6
        "    }\n",                              // L7
        "}\n",                                  // L8
        "$u = new User();\n",                   // L9
        "echo $u->email;\n",                    // L10
    );

    open_php(&backend, &uri, text).await;

    // Click on "email" in the @property tag (line 2).
    // Line: " * @property string $email"
    // The MemberDeclaration span covers "email" (without $) starting at char 22.
    let locs = references_at(&backend, &uri, 2, 22, true).await;
    assert!(
        locs.len() >= 3,
        "Expected at least 3 references from @property declaration, got {}",
        locs.len()
    );
}

#[tokio::test]
async fn test_phpdoc_method_references_from_usage() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                        // L0
        "/**\n",                          // L1
        " * @method string getEmail()\n", // L2
        " */\n",                          // L3
        "class User {\n",                 // L4
        "}\n",                            // L5
        "$u = new User();\n",             // L6
        "echo $u->getEmail();\n",         // L7
    );

    open_php(&backend, &uri, text).await;

    // Click on "getEmail" at line 7 ($u->getEmail()).
    let locs = references_at(&backend, &uri, 7, 10, true).await;
    assert!(
        locs.len() >= 2,
        "Expected at least 2 references to getEmail (declaration + usage), got {}",
        locs.len()
    );

    // Should include the @method declaration (line 2).
    let has_declaration = locs.iter().any(|l| l.range.start.line == 2);
    assert!(
        has_declaration,
        "Should include the @method declaration on line 2"
    );
}

#[tokio::test]
async fn test_phpdoc_property_references_exclude_unrelated_class() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                      // L0
        "/**\n",                        // L1
        " * @property string $email\n", // L2
        " */\n",                        // L3
        "class User {}\n",              // L4
        "/**\n",                        // L5
        " * @property int $email\n",    // L6
        " */\n",                        // L7
        "class Order {}\n",             // L8
        "$u = new User();\n",           // L9
        "echo $u->email;\n",            // L10
        "$o = new Order();\n",          // L11
        "echo $o->email;\n",            // L12
    );

    open_php(&backend, &uri, text).await;

    // Click on "email" at line 10 ($u->email).
    let locs = references_at(&backend, &uri, 10, 13, true).await;

    // Should include User's @property and $u->email, but NOT Order's @property or $o->email.
    let has_user_declaration = locs.iter().any(|l| l.range.start.line == 2);
    let has_user_usage = locs.iter().any(|l| l.range.start.line == 10);
    let has_order_declaration = locs.iter().any(|l| l.range.start.line == 6);
    let has_order_usage = locs.iter().any(|l| l.range.start.line == 12);

    assert!(
        has_user_declaration,
        "Should include User's @property declaration"
    );
    assert!(has_user_usage, "Should include $u->email usage");
    assert!(
        !has_order_declaration,
        "Should NOT include Order's @property declaration"
    );
    assert!(!has_order_usage, "Should NOT include $o->email usage");
}

#[tokio::test]
async fn test_phpdoc_property_multiple_properties() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                      // L0
        "/**\n",                        // L1
        " * @property int $id\n",       // L2
        " * @property string $email\n", // L3
        " * @property string $name\n",  // L4
        " */\n",                        // L5
        "class User {}\n",              // L6
        "$u = new User();\n",           // L7
        "echo $u->email;\n",            // L8
    );

    open_php(&backend, &uri, text).await;

    // Click on "email" at line 8 ($u->email).
    let locs = references_at(&backend, &uri, 8, 13, true).await;
    assert!(
        locs.len() >= 2,
        "Expected at least 2 references to email, got {}",
        locs.len()
    );

    // Should include only the @property string $email declaration (line 3), not id or name.
    let has_email_decl = locs.iter().any(|l| l.range.start.line == 3);
    let has_id_decl = locs.iter().any(|l| l.range.start.line == 2);
    let has_name_decl = locs.iter().any(|l| l.range.start.line == 4);
    assert!(
        has_email_decl,
        "Should include @property string $email declaration"
    );
    assert!(
        !has_id_decl,
        "Should NOT include @property int $id declaration"
    );
    assert!(
        !has_name_decl,
        "Should NOT include @property string $name declaration"
    );
}

#[tokio::test]
async fn test_phpdoc_property_read_write_variants() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                          // L0
        "/**\n",                            // L1
        " * @property-read string $name\n", // L2
        " * @property-write int $age\n",    // L3
        " */\n",                            // L4
        "class User {}\n",                  // L5
        "$u = new User();\n",               // L6
        "echo $u->name;\n",                 // L7
    );

    open_php(&backend, &uri, text).await;

    // Click on "name" at line 7 ($u->name).
    let locs = references_at(&backend, &uri, 7, 13, true).await;
    assert!(
        locs.len() >= 2,
        "Expected at least 2 references to name (property-read declaration + usage), got {}",
        locs.len()
    );

    // Should include the @property-read declaration (line 2).
    let has_read_decl = locs.iter().any(|l| l.range.start.line == 2);
    assert!(
        has_read_decl,
        "Should include the @property-read declaration"
    );
}

#[tokio::test]
async fn test_phpdoc_method_references_from_declaration() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                        // L0
        "/**\n",                          // L1
        " * @method string getEmail()\n", // L2
        " */\n",                          // L3
        "class User {}\n",                // L4
        "$u = new User();\n",             // L5
        "echo $u->getEmail();\n",         // L6
    );

    open_php(&backend, &uri, text).await;

    // Click on "getEmail" in the @method tag (line 2).
    // Line: " * @method string getEmail()"
    // The MemberDeclaration span covers "getEmail" starting at char 19.
    let locs = references_at(&backend, &uri, 2, 19, true).await;
    assert!(
        locs.len() >= 2,
        "Expected at least 2 references from @method declaration, got {}",
        locs.len()
    );

    let has_usage = locs.iter().any(|l| l.range.start.line == 6);
    assert!(has_usage, "Should include $u->getEmail() usage on line 6");
}

#[tokio::test]
async fn test_phpdoc_method_no_return_type_references() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                 // L0
        "/**\n",                   // L1
        " * @method getEmail()\n", // L2
        " */\n",                   // L3
        "class User {}\n",         // L4
        "$u = new User();\n",      // L5
        "echo $u->getEmail();\n",  // L6
    );

    open_php(&backend, &uri, text).await;

    // Click on "getEmail" at line 6 ($u->getEmail()).
    let locs = references_at(&backend, &uri, 6, 10, true).await;
    assert!(
        locs.len() >= 2,
        "Expected at least 2 references to getEmail (declaration + usage), got {}",
        locs.len()
    );

    // Should include the @method declaration (line 2).
    let has_declaration = locs.iter().any(|l| l.range.start.line == 2);
    assert!(
        has_declaration,
        "Should include the @method declaration on line 2"
    );
}

// ─── Constructor References ──────────────────────────────────────────

#[tokio::test]
async fn test_constructor_references_finds_instantiations() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///ctor.php").unwrap();
    let text = concat!(
        "<?php\n",                                // L0
        "class Service {\n",                      // L1
        "    public function __construct() {}\n", // L2
        "}\n",                                    // L3
        "$a = new Service();\n",                  // L4
        "$b = new Service();\n",                  // L5
    );

    open_php(&backend, &uri, text).await;

    // Click on "__construct" at line 2.
    let locs = references_at(&backend, &uri, 2, 25, true).await;

    // Both `new Service()` sites should be found.
    let has_l4 = locs.iter().any(|l| l.range.start.line == 4);
    let has_l5 = locs.iter().any(|l| l.range.start.line == 5);
    assert!(
        has_l4 && has_l5,
        "Expected both `new Service()` instantiations (L4 + L5), got {:?}",
        locs
    );
}

#[tokio::test]
async fn test_constructor_references_includes_inheriting_subclass() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///ctor_inherit.php").unwrap();
    let text = concat!(
        "<?php\n",                                // L0
        "class Base {\n",                         // L1
        "    public function __construct() {}\n", // L2
        "}\n",                                    // L3
        "class Child extends Base {}\n",          // L4
        "$a = new Base();\n",                     // L5
        "$b = new Child();\n",                    // L6
    );

    open_php(&backend, &uri, text).await;

    // Click on "__construct" at line 2.
    let locs = references_at(&backend, &uri, 2, 25, true).await;

    // `new Child()` inherits Base's constructor, so it counts.
    let has_base = locs.iter().any(|l| l.range.start.line == 5);
    let has_child = locs.iter().any(|l| l.range.start.line == 6);
    assert!(
        has_base && has_child,
        "Expected `new Base()` (L5) and inherited `new Child()` (L6), got {:?}",
        locs
    );
}

#[tokio::test]
async fn test_constructor_references_excludes_overriding_subclass() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///ctor_override.php").unwrap();
    let text = concat!(
        "<?php\n",                                // L0
        "class Base {\n",                         // L1
        "    public function __construct() {}\n", // L2
        "}\n",                                    // L3
        "class Child extends Base {\n",           // L4
        "    public function __construct() {}\n", // L5
        "}\n",                                    // L6
        "$a = new Base();\n",                     // L7
        "$b = new Child();\n",                    // L8
    );

    open_php(&backend, &uri, text).await;

    // Click on Base's "__construct" at line 2.
    let locs = references_at(&backend, &uri, 2, 25, true).await;

    // `new Child()` invokes Child's OWN constructor, so it must be excluded.
    let has_base = locs.iter().any(|l| l.range.start.line == 7);
    let has_child = locs.iter().any(|l| l.range.start.line == 8);
    assert!(has_base, "Expected `new Base()` (L7), got {:?}", locs);
    assert!(
        !has_child,
        "`new Child()` (L8) overrides the constructor and must be excluded, got {:?}",
        locs
    );
}

#[tokio::test]
async fn test_constructor_references_finds_attribute_usage() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///ctor_attr.php").unwrap();
    let text = concat!(
        "<?php\n",                                          // L0
        "#[\\Attribute]\n",                                 // L1
        "class MyAttr {\n",                                 // L2
        "    public function __construct(int $x = 0) {}\n", // L3
        "}\n",                                              // L4
        "#[MyAttr(1)]\n",                                   // L5
        "class Target {}\n",                                // L6
    );

    open_php(&backend, &uri, text).await;

    // Click on MyAttr's "__construct" at line 3.
    let locs = references_at(&backend, &uri, 3, 25, true).await;

    // The `#[MyAttr(1)]` attribute usage on line 5 invokes the constructor.
    let has_attr_usage = locs.iter().any(|l| l.range.start.line == 5);
    assert!(
        has_attr_usage,
        "Expected the `#[MyAttr(1)]` attribute usage (L5) to be a constructor reference, got {:?}",
        locs
    );
}

/// Checking whether a descendant declares its own constructor loads it, and
/// loading `Child` parses the `DateTimeImmutable` stub to confirm that its
/// docblock type narrows the native hint.  Publishing that parse writes the
/// reverse-inheritance index the hierarchy walk reads from.  `Child` has a
/// file of its own because the request loads the classes of the file it is
/// made in before the walk starts, which would parse the stub too early.
///
/// A regression hangs instead of returning a wrong answer, so the request
/// runs on its own thread and is collected through a `recv_timeout`.
#[test]
fn constructor_references_survive_a_parse_during_the_hierarchy_walk() {
    let base_uri = Uri::parse("file:///Base.php").unwrap();
    let base_text = concat!(
        "<?php\n",                                // L0
        "class Base {\n",                         // L1
        "    public function __construct() {}\n", // L2
        "}\n",                                    // L3
    );
    let child_uri = Uri::parse("file:///Child.php").unwrap();
    let child_text = concat!(
        "<?php\n",                               // L0
        "class Child extends Base {\n",          // L1
        "    /** @var \\DateTimeImmutable */\n", // L2
        "    public \\DateTimeInterface $at;\n", // L3
        "}\n",                                   // L4
        "$child = new Child();\n",               // L5
    );

    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .stack_size(phpantom_lsp::PARSE_WORKER_STACK_SIZE)
        .spawn({
            let child_uri = child_uri.clone();
            move || {
                let backend = Backend::new_test_with_stubs(std::collections::HashMap::from([
                    ("DateTimeInterface", "<?php interface DateTimeInterface {}"),
                    (
                        "DateTimeImmutable",
                        "<?php class DateTimeImmutable implements DateTimeInterface {}",
                    ),
                ]));
                let locs = block_on(async {
                    open_php(&backend, &base_uri, base_text).await;
                    open_php(&backend, &child_uri, child_text).await;
                    references_at(&backend, &base_uri, 2, 25, false).await
                });
                let _ = tx.send(locs);
            }
        })
        .expect("spawn constructor-references thread");

    let locs = rx
        .recv_timeout(std::time::Duration::from_secs(30))
        .expect("Find References on a constructor should finish while a descendant loads");
    assert!(
        locs.iter()
            .any(|l| l.uri == child_uri && l.range.start.line == 5),
        "`new Child()` inherits the constructor, got {locs:?}"
    );
}

// ─── Property-receiver resolution (psysh corpus shapes) ─────────────────────
//
// Each receiver property is named `$ctx` (not `$holder`/`$context`) so the
// deleted name-vs-class-name fallback could never have matched; a found
// reference proves the receiver's type genuinely resolved.

#[tokio::test]
async fn test_member_references_through_property_receivers() {
    let backend = create_test_backend();
    let uri_ctx = Uri::parse("file:///Context.php").unwrap();
    let uri_use = Uri::parse("file:///users.php").unwrap();

    let text_ctx = concat!(
        "<?php\n",                                 // L0
        "namespace Psy;\n",                        // L1
        "class Context {\n",                       // L2
        "    public function getAll(): array {\n", // L3
        "        return [];\n",                    // L4
        "    }\n",                                 // L5
        "}\n",                                     // L6
    );
    let text_use = concat!(
        "<?php\n",                                           // L0
        "namespace Psy\\Sub;\n",                             // L1
        "use Psy\\Context;\n",                               // L2
        "class NativeTyped {\n",                             // L3
        "    private Context $ctx;\n",                       // L4
        "    public function go(): array {\n",               // L5
        "        return $this->ctx->getAll();\n",            // L6
        "    }\n",                                           // L7
        "}\n",                                               // L8
        "class DocblockTyped {\n",                           // L9
        "    /** @var Context */\n",                         // L10
        "    protected $ctx;\n",                             // L11
        "    public function go(): array {\n",               // L12
        "        return $this->ctx->getAll();\n",            // L13
        "    }\n",                                           // L14
        "}\n",                                               // L15
        "class CtorAssigned {\n",                            // L16
        "    private $ctx;\n",                               // L17
        "    public function __construct(Context $ctx) {\n", // L18
        "        $this->ctx = $ctx;\n",                      // L19
        "    }\n",                                           // L20
        "    public function go(): array {\n",               // L21
        "        return $this->ctx->getAll();\n",            // L22
        "    }\n",                                           // L23
        "}\n",                                               // L24
        "class SetterAssigned {\n",                          // L25
        "    protected $ctx;\n",                             // L26
        "    public function setContext(Context $ctx) {\n",  // L27
        "        $this->ctx = $ctx;\n",                      // L28
        "    }\n",                                           // L29
        "    public function go(): array {\n",               // L30
        "        return $this->ctx->getAll();\n",            // L31
        "    }\n",                                           // L32
        "}\n",                                               // L33
    );

    open_php(&backend, &uri_ctx, text_ctx).await;
    open_php(&backend, &uri_use, text_use).await;

    // Find references to getAll() from its declaration.
    let locs = references_at(&backend, &uri_ctx, 3, 21, false).await;
    let call_lines: Vec<u32> = locs
        .iter()
        .filter(|l| l.uri == uri_use)
        .map(|l| l.range.start.line)
        .collect();
    for expected in [6u32, 13, 22, 31] {
        assert!(
            call_lines.contains(&expected),
            "expected getAll() reference at users.php line {expected}, got {call_lines:?}"
        );
    }
}

/// A member reached through a value read out of the Reflection API is a
/// reference like any other, once the reflected read types.
///
/// The receiver is `$value`, so the deleted name-vs-class-name fallback
/// could not have matched `Shell` on spelling; the hit proves the type
/// travelled from `Configuration::$shell` through `getProperty('shell')`
/// and `getValue()`.
#[tokio::test]
async fn test_const_reference_through_a_reflected_property_read() {
    let backend = create_test_backend_with_full_stubs();
    let uri_shell = Uri::parse("file:///Shell.php").unwrap();
    let uri_config = Uri::parse("file:///Configuration.php").unwrap();
    let uri_use = Uri::parse("file:///probe.php").unwrap();

    let text_shell = concat!(
        "<?php\n",                     // L0
        "namespace Psy;\n",            // L1
        "class Shell {\n",             // L2
        "    const VERSION = 'v1';\n", // L3
        "}\n",                         // L4
    );
    let text_config = concat!(
        "<?php\n",                             // L0
        "namespace Psy;\n",                    // L1
        "class Configuration {\n",             // L2
        "    private ?Shell $shell = null;\n", // L3
        "}\n",                                 // L4
    );
    let text_use = concat!(
        "<?php\n",                                         // L0
        "namespace Psy;\n",                                // L1
        "function probe(Configuration $config): void {\n", // L2
        "    $refl = new \\ReflectionObject($config);\n",  // L3
        "    $reflected = $refl->getProperty('shell');\n", // L4
        "    $value = $reflected->getValue($config);\n",   // L5
        "    echo $value::VERSION;\n",                     // L6
        "}\n",                                             // L7
    );

    open_php(&backend, &uri_shell, text_shell).await;
    open_php(&backend, &uri_config, text_config).await;
    open_php(&backend, &uri_use, text_use).await;

    let locs = references_at(&backend, &uri_shell, 3, 11, false).await;
    let lines: Vec<u32> = locs
        .iter()
        .filter(|l| l.uri == uri_use)
        .map(|l| l.range.start.line)
        .collect();
    assert!(
        lines.contains(&6),
        "expected the VERSION read on probe.php line 6 to be a reference, got {lines:?}"
    );
}
#[tokio::test]
async fn function_references_match_a_call_spelled_in_another_case() {
    let backend = create_test_backend();
    let uri_a = Uri::parse("file:///helpers.php").unwrap();
    let uri_b = Uri::parse("file:///main.php").unwrap();

    let text_a = concat!(
        "<?php\n",                      // L0
        "function helper(): void {}\n", // L1
    );
    let text_b = concat!(
        "<?php\n",                   // L0
        "namespace App;\n",          // L1
        "function demo(): void {\n", // L2
        "    HELPER();\n",           // L3
        "    helper();\n",           // L4
        "}\n",                       // L5
    );

    open_php(&backend, &uri_a, text_a).await;
    open_php(&backend, &uri_b, text_b).await;

    let locs = references_at(&backend, &uri_a, 1, 10, false).await;
    let lines: Vec<u32> = locs.iter().map(|l| l.range.start.line).collect();
    assert_eq!(
        lines,
        vec![3, 4],
        "PHP resolves function names case-insensitively, so HELPER() calls helper()"
    );
}

#[tokio::test]
async fn function_references_from_a_use_function_import_reach_its_call_sites() {
    let backend = create_test_backend();
    let uri_a = Uri::parse("file:///helpers.php").unwrap();
    let uri_b = Uri::parse("file:///main.php").unwrap();

    let text_a = concat!(
        "<?php\n",                     // L0
        "namespace Support;\n",        // L1
        "function shout(): void {}\n", // L2
    );
    let text_b = concat!(
        "<?php\n",                        // L0
        "namespace App;\n",               // L1
        "use function Support\\shout;\n", // L2
        "function demo(): void {\n",      // L3
        "    shout();\n",                 // L4
        "}\n",                            // L5
    );

    open_php(&backend, &uri_a, text_a).await;
    open_php(&backend, &uri_b, text_b).await;

    // Started from the import, whose span text is the qualified name.
    let locs = references_at(&backend, &uri_b, 2, 22, false).await;
    assert!(
        locs.iter()
            .any(|l| l.uri == uri_b && l.range.start.line == 4),
        "expected the shout() call site, got {locs:?}"
    );
}

/// A package class that implements the interface is absent from the reverse
/// inheritance index until something parses its file, so a search scoped to
/// that index alone drops every access on it.  The scope has to settle a
/// receiver by walking up from the receiver's own class, so the search
/// answers the same whether or not the session happened to load the package
/// before it ran.
#[tokio::test]
async fn member_references_reach_an_implementor_nothing_has_parsed() {
    let installed_json = r#"{"packages": [{
        "name": "acme/services",
        "version": "1.0.0",
        "install-path": "../acme/services",
        "autoload": {"psr-4": {"Acme\\": ""}}
    }]}"#;

    let (backend, dir) = crate::common::create_psr4_workspace(
        r#"{"autoload": {"psr-4": {"App\\": "src/"}}}"#,
        &[
            ("vendor/composer/installed.json", installed_json),
            (
                "vendor/acme/services/ServiceInterface.php",
                r#"<?php

namespace Acme;

interface ServiceInterface
{
    public function handle(): void;
}
"#,
            ),
            (
                "vendor/acme/services/PackageService.php",
                r#"<?php

namespace Acme;

class PackageService implements ServiceInterface
{
    public function handle(): void {}
}
"#,
            ),
            (
                "src/AppService.php",
                r#"<?php

namespace App;

use Acme\ServiceInterface;

class AppService implements ServiceInterface
{
    public function handle(): void {}
}
"#,
            ),
            (
                "src/Consumer.php",
                r#"<?php

namespace App;

use Acme\PackageService;

class Consumer
{
    public function run(PackageService $service): void
    {
        $service->handle();
    }
}
"#,
            ),
        ],
    );

    // The vendor scan files the package's classes under their paths without
    // parsing them, the way a dependency is known before anything needs it.
    backend
        .initialized(tower_lsp_server::gen_lsp_types::InitializedParams {})
        .await;

    let declaration_path = dir.path().join("src/AppService.php");
    let declaration_uri = Uri::from_file_path(&declaration_path).unwrap().to_string();
    let declaration_content = std::fs::read_to_string(&declaration_path).unwrap();
    open_file(&backend, &declaration_uri, &declaration_content);

    let consumer_uri = Uri::from_file_path(dir.path().join("src/Consumer.php")).unwrap();

    // `handle` in `public function handle(): void {}`.
    let results = backend
        .find_references(
            &declaration_uri,
            &declaration_content,
            Position::new(8, 20),
            true,
        )
        .expect("should find method references");

    assert!(
        results
            .iter()
            .any(|loc| loc.uri == consumer_uri && loc.range.start.line == 10),
        "expected the call on the package implementor, got {results:?}"
    );
}

// ─── Find References on a symbol an installed package declares ──────────────

/// A package that declares a class, a function, and a method, uses them in
/// its own files and names the class in its XML configuration.  The project
/// uses the class too, and so does a package that does not require the
/// declaring one.  A package that requires it extends the class, and one
/// that requires that package calls the inherited method.
fn package_reference_workspace() -> (Backend, tempfile::TempDir) {
    let installed_json = r#"{"packages": [
        {
            "name": "acme/services",
            "version": "1.0.0",
            "install-path": "../acme/services",
            "autoload": {"psr-4": {"Acme\\": "src/"}, "files": ["src/functions.php"]}
        },
        {
            "name": "other/lib",
            "version": "1.0.0",
            "install-path": "../other/lib",
            "autoload": {"psr-4": {"Other\\": "src/"}}
        },
        {
            "name": "acme/media",
            "version": "1.0.0",
            "install-path": "../acme/media",
            "require": {"acme/services": "^1.0"},
            "autoload": {"psr-4": {"Acme\\Media\\": "src/"}}
        },
        {
            "name": "vendorx/gallery",
            "version": "1.0.0",
            "install-path": "../vendorx/gallery",
            "require": {"acme/media": "^1.0"},
            "autoload": {"psr-4": {"VendorX\\": "src/"}}
        }
    ]}"#;

    crate::common::create_psr4_workspace(
        r#"{"autoload": {"psr-4": {"App\\": "src/"}}}"#,
        &[
            (".git/HEAD", "ref: refs/heads/main\n"),
            (".gitignore", "/vendor/\n"),
            ("vendor/composer/installed.json", installed_json),
            (
                "vendor/acme/services/src/Mailer.php",
                "<?php\n\nnamespace Acme;\n\nclass Mailer\n{\n    public function send(): void {}\n}\n",
            ),
            (
                "vendor/acme/services/src/functions.php",
                "<?php\n\nnamespace Acme;\n\nfunction make_mailer(): Mailer\n{\n    return new Mailer();\n}\n",
            ),
            (
                "vendor/acme/services/src/Queue.php",
                "<?php\n\nnamespace Acme;\n\nclass Queue extends Mailer\n{\n    public function flush(): void\n    {\n        $this->send();\n        make_mailer()->send();\n    }\n}\n",
            ),
            (
                "vendor/acme/services/src/Unrelated.php",
                "<?php\n\nnamespace Acme;\n\nclass Unrelated\n{\n}\n",
            ),
            (
                "vendor/acme/services/etc/di.xml",
                "<?xml version=\"1.0\"?>\n<config>\n    <type name=\"Acme\\Mailer\"/>\n</config>\n",
            ),
            (
                "vendor/other/lib/src/Uses.php",
                "<?php\n\nnamespace Other;\n\nuse Acme\\Mailer;\n\nclass Uses\n{\n    public function run(Mailer $mailer): void\n    {\n        $mailer->send();\n    }\n}\n",
            ),
            (
                "vendor/acme/media/src/MediaMailer.php",
                "<?php\n\nnamespace Acme\\Media;\n\nclass MediaMailer extends \\Acme\\Mailer\n{\n    public function flush(): void\n    {\n        $this->send();\n    }\n}\n",
            ),
            (
                "vendor/vendorx/gallery/src/Gallery.php",
                "<?php\n\nnamespace VendorX;\n\nuse Acme\\Media\\MediaMailer;\n\nclass Gallery\n{\n    public function run(MediaMailer $mailer): void\n    {\n        $mailer->send();\n    }\n}\n",
            ),
            (
                "src/App.php",
                "<?php\n\nnamespace App;\n\nuse Acme\\Mailer;\n\nclass App\n{\n    public function run(Mailer $mailer): void\n    {\n        $mailer->send();\n    }\n}\n",
            ),
        ],
    )
}

fn workspace_file_uri(dir: &tempfile::TempDir, relative: &str) -> Uri {
    Uri::from_file_path(dir.path().join(relative)).unwrap()
}

fn lines_in(locations: &[Location], uri: &Uri) -> Vec<u32> {
    let mut lines: Vec<u32> = locations
        .iter()
        .filter(|location| location.uri == *uri)
        .map(|location| location.range.start.line)
        .collect();
    lines.sort_unstable();
    lines
}

#[tokio::test]
async fn class_references_from_a_package_declaration_reach_the_package() {
    let (backend, dir) = package_reference_workspace();
    backend
        .initialized(tower_lsp_server::gen_lsp_types::InitializedParams {})
        .await;

    let mailer = workspace_file_uri(&dir, "vendor/acme/services/src/Mailer.php");
    let content =
        std::fs::read_to_string(dir.path().join("vendor/acme/services/src/Mailer.php")).unwrap();
    open_php(&backend, &mailer, &content).await;

    // `Mailer` in `class Mailer`.
    let locations = references_at(&backend, &mailer, 4, 8, false).await;

    let queue = workspace_file_uri(&dir, "vendor/acme/services/src/Queue.php");
    let functions = workspace_file_uri(&dir, "vendor/acme/services/src/functions.php");
    let di_xml = workspace_file_uri(&dir, "vendor/acme/services/etc/di.xml");
    let app = workspace_file_uri(&dir, "src/App.php");
    let other = workspace_file_uri(&dir, "vendor/other/lib/src/Uses.php");
    let unrelated = workspace_file_uri(&dir, "vendor/acme/services/src/Unrelated.php");

    assert_eq!(lines_in(&locations, &queue), vec![4], "{locations:?}");
    assert_eq!(
        lines_in(&locations, &functions),
        vec![4, 6],
        "{locations:?}"
    );
    assert_eq!(lines_in(&locations, &di_xml), vec![2], "{locations:?}");
    assert_eq!(lines_in(&locations, &app), vec![4, 8], "{locations:?}");
    let media = workspace_file_uri(&dir, "vendor/acme/media/src/MediaMailer.php");
    assert_eq!(lines_in(&locations, &media), vec![4], "{locations:?}");
    // A package that does not require the declaring one is not read.
    assert!(lines_in(&locations, &other).is_empty(), "{locations:?}");
    assert!(lines_in(&locations, &unrelated).is_empty(), "{locations:?}");
}

#[tokio::test]
async fn member_references_from_a_package_declaration_reach_the_package() {
    let (backend, dir) = package_reference_workspace();
    backend
        .initialized(tower_lsp_server::gen_lsp_types::InitializedParams {})
        .await;

    let mailer = workspace_file_uri(&dir, "vendor/acme/services/src/Mailer.php");
    let content =
        std::fs::read_to_string(dir.path().join("vendor/acme/services/src/Mailer.php")).unwrap();
    open_php(&backend, &mailer, &content).await;

    // `send` in `public function send(): void {}`.
    let locations = references_at(&backend, &mailer, 6, 21, false).await;

    let queue = workspace_file_uri(&dir, "vendor/acme/services/src/Queue.php");
    let app = workspace_file_uri(&dir, "src/App.php");
    assert_eq!(lines_in(&locations, &queue), vec![8, 9], "{locations:?}");
    assert_eq!(lines_in(&locations, &app), vec![10], "{locations:?}");
    // The packages built on the declaring one, directly and through
    // another.
    let media = workspace_file_uri(&dir, "vendor/acme/media/src/MediaMailer.php");
    let gallery = workspace_file_uri(&dir, "vendor/vendorx/gallery/src/Gallery.php");
    assert_eq!(lines_in(&locations, &media), vec![8], "{locations:?}");
    assert_eq!(lines_in(&locations, &gallery), vec![10], "{locations:?}");

    // A second search reads the package again rather than whatever the
    // first one left behind.
    let again = references_at(&backend, &mailer, 6, 21, false).await;
    assert_eq!(again, locations);
}

#[tokio::test]
async fn package_references_reach_a_file_created_after_the_first_search() {
    let (backend, dir) = package_reference_workspace();
    backend
        .initialized(tower_lsp_server::gen_lsp_types::InitializedParams {})
        .await;

    let mailer = workspace_file_uri(&dir, "vendor/acme/services/src/Mailer.php");
    let content =
        std::fs::read_to_string(dir.path().join("vendor/acme/services/src/Mailer.php")).unwrap();
    open_php(&backend, &mailer, &content).await;

    // `send` in `public function send(): void {}`.
    references_at(&backend, &mailer, 6, 21, false).await;

    let relative = "vendor/acme/media/src/Courier.php";
    std::fs::write(
        dir.path().join(relative),
        "<?php\n\nnamespace Acme\\Media;\n\nclass Courier\n{\n    public function run(\\Acme\\Mailer $mailer): void\n    {\n        $mailer->send();\n    }\n}\n",
    )
    .unwrap();
    let courier = workspace_file_uri(&dir, relative);
    backend
        .did_change_watched_files(
            tower_lsp_server::gen_lsp_types::DidChangeWatchedFilesParams {
                changes: vec![tower_lsp_server::gen_lsp_types::FileEvent {
                    uri: courier.clone(),
                    kind: tower_lsp_server::gen_lsp_types::FileChangeType::Created,
                }],
            },
        )
        .await;

    let locations = references_at(&backend, &mailer, 6, 21, false).await;
    assert_eq!(lines_in(&locations, &courier), vec![8], "{locations:?}");
}

#[tokio::test]
async fn function_references_from_a_package_declaration_reach_the_package() {
    let (backend, dir) = package_reference_workspace();
    backend
        .initialized(tower_lsp_server::gen_lsp_types::InitializedParams {})
        .await;

    let functions = workspace_file_uri(&dir, "vendor/acme/services/src/functions.php");
    let content =
        std::fs::read_to_string(dir.path().join("vendor/acme/services/src/functions.php")).unwrap();
    open_php(&backend, &functions, &content).await;

    // `make_mailer` in `function make_mailer(): Mailer`.
    let locations = references_at(&backend, &functions, 4, 12, false).await;

    let queue = workspace_file_uri(&dir, "vendor/acme/services/src/Queue.php");
    assert_eq!(lines_in(&locations, &queue), vec![9], "{locations:?}");
}

// ─── Find References from an enum case's own declaration ────────────────────

#[test]
fn enum_case_references_from_the_declaration() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_enum_case_decl.php";
    let content = r#"<?php
enum Suit {
    case Hearts;
    case Spades;
}
function f(Suit $s): int {
    $a = Suit::Hearts;
    return match ($s) {
        Suit::Hearts => 1,
        Suit::Spades => 2,
    };
}
"#;
    open_file(&backend, uri, content);

    // Cursor on `Hearts` in `case Hearts;`.
    let results = backend
        .find_references(uri, content, Position::new(2, 10), false)
        .expect("should find references");
    let mut lines: Vec<u32> = results.iter().map(|l| l.range.start.line).collect();
    lines.sort_unstable();
    assert_eq!(
        lines,
        vec![6, 8],
        "both uses of Suit::Hearts, got: {results:#?}"
    );
}

// ─── `parent::CONST` resolves to the parent class ───────────────────────────

/// `parent::LIMIT` is matched against the class `parent` resolves to, so it
/// is found from `Base::LIMIT`, while an unrelated class's `LIMIT` is not.
/// (A redeclaring child is part of the same member family, as an override
/// is for a method, so its `self::LIMIT` is found too.)
#[test]
fn parent_constant_reference_resolves_to_the_parent_class() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_parent_const.php";
    let content = r#"<?php
class Base {
    const LIMIT = 1;
}
class Other {
    const LIMIT = 3;
}
class Child extends Base {
    public function f(): int {
        return parent::LIMIT + Other::LIMIT;
    }
}
"#;
    open_file(&backend, uri, content);

    let base = backend
        .find_references(uri, content, Position::new(2, 11), false)
        .expect("should find references");
    assert_eq!(
        base.iter()
            .map(|l| (l.range.start.line, l.range.start.character))
            .collect::<Vec<_>>(),
        vec![(9, 23)],
        "Base::LIMIT is used via parent:: and not via Other::, got: {base:#?}"
    );
}

// ─── CRLF line endings and multi-byte characters keep UTF-16 columns ────────

#[test]
fn references_on_crlf_file_with_multibyte_prefix_use_utf16_columns() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_crlf_utf16.php";
    let usage_prefix = "$s = '😀é'; $f->";
    let content = format!(
        "<?php\r\nclass Foo {{\r\n    public function bar(): void {{}}\r\n}}\r\n$f = new Foo();\r\n{usage_prefix}bar();\r\n"
    );
    open_file(&backend, uri, &content);

    let expected_column = usage_prefix.encode_utf16().count() as u32;
    // Cursor on `bar` in the declaration.
    let results = backend
        .find_references(uri, &content, Position::new(2, 21), false)
        .expect("should find references");
    assert_eq!(
        results
            .iter()
            .map(|l| (
                l.range.start.line,
                l.range.start.character,
                l.range.end.character
            ))
            .collect::<Vec<_>>(),
        vec![(5, expected_column, expected_column + 3)],
        "the usage range must be in UTF-16 units on its own line, got: {results:#?}"
    );
}

// ─── Declarations in files that access nothing ───────────────────────────────

/// A file is a candidate for declaring the member as much as for accessing
/// it, and the access narrowing must not take the declaration with it.
#[tokio::test]
async fn find_references_still_reports_a_declaration_in_a_file_that_accesses_nothing() {
    let backend = create_test_backend();
    let base_uri = Uri::parse("file:///Base.php").unwrap();
    let child_uri = Uri::parse("file:///Child.php").unwrap();
    let base_text = "<?php\nclass Base {\n    public function save(): void {}\n}\n";
    let child_text = "<?php\nclass Child extends Base {\n    public function store(): void {\n        $this->save();\n    }\n}\n";
    open_php(&backend, &base_uri, base_text).await;
    open_php(&backend, &child_uri, child_text).await;

    let (line, character) = crate::common::line_char_of(child_text, "save();");
    let locations = references_at(&backend, &child_uri, line, character, true).await;

    assert!(
        locations.iter().any(|loc| loc.uri == base_uri),
        "the declaration in Base.php has to be reported: {locations:?}"
    );
    assert!(
        locations.iter().any(|loc| loc.uri == child_uri),
        "the call in Child.php has to be reported: {locations:?}"
    );
}

// ─── Constants versus same-named methods and properties ─────────────────────

/// Line and character of `sub` inside the first occurrence of `needle`.
fn position_in(text: &str, needle: &str, sub: &str) -> (u32, u32) {
    let (line, character) = line_char_of(text, needle);
    (line, character + needle.find(sub).unwrap() as u32)
}

/// [`position_in`] as the [`Position`] a request carries.
fn point_at(text: &str, needle: &str, sub: &str) -> Position {
    let (line, character) = position_in(text, needle, sub);
    Position::new(line, character)
}

/// The references (declaration included) to the `sub` inside `needle`, as
/// sorted `(line, character)` starts.
async fn reference_starts(text: &str, needle: &str, sub: &str) -> Vec<(u32, u32)> {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    open_php(&backend, &uri, text).await;
    let (line, character) = position_in(text, needle, sub);
    let mut starts: Vec<(u32, u32)> = references_at(&backend, &uri, line, character, true)
        .await
        .iter()
        .map(|l| (l.range.start.line, l.range.start.character))
        .collect();
    starts.sort();
    starts.dedup();
    starts
}

const TAG: &str = concat!(
    "<?php\n",
    "class Tag {\n",
    "    const name = 'tag';\n",
    "    public string $name = 'tag';\n",
    "    public function name(): string {\n",
    "        return self::name . $this->name . $this->name();\n",
    "    }\n",
    "}\n",
    "echo Tag::name;\n",
);

#[tokio::test]
async fn constant_references_leave_out_a_same_named_method_and_property() {
    let expected = vec![
        position_in(TAG, "const name", "name"),
        position_in(TAG, "self::name", "name"),
        position_in(TAG, "Tag::name", "name"),
    ];
    for needle in ["const name", "self::name", "Tag::name"] {
        assert_eq!(
            reference_starts(TAG, needle, "name").await,
            expected,
            "references from {needle:?}"
        );
    }
}

#[tokio::test]
async fn method_and_property_references_leave_out_a_same_named_constant() {
    let constant = [
        position_in(TAG, "const name", "name"),
        position_in(TAG, "self::name", "name"),
        position_in(TAG, "Tag::name", "name"),
    ];
    // Each search still finds the member it started from.
    for (needle, own) in [
        ("function name", ("$this->name()", "name")),
        ("$this->name()", ("function name", "name")),
        ("$name = 'tag'", ("$name = 'tag'", "$name")),
    ] {
        let found = reference_starts(TAG, needle, "name").await;
        assert!(
            constant.iter().all(|c| !found.contains(c)),
            "references from {needle:?} should not include the constant: {found:?}"
        );
        assert!(
            found.contains(&position_in(TAG, own.0, own.1)),
            "references from {needle:?} should include {own:?}: {found:?}"
        );
    }
}

#[tokio::test]
async fn static_property_and_constant_references_stay_apart() {
    let text = concat!(
        "<?php\n",
        "class Config {\n",
        "    const path = '/etc';\n",
        "    public static string $path = '/tmp';\n",
        "}\n",
        "echo Config::path;\n",
        "echo Config::$path;\n",
    );
    assert_eq!(
        reference_starts(text, "Config::path", "path").await,
        vec![
            position_in(text, "const path", "path"),
            position_in(text, "Config::path", "path"),
        ],
    );
    assert_eq!(
        reference_starts(text, "Config::$path", "path").await,
        vec![
            position_in(text, "$path = '/tmp'", "$path"),
            position_in(text, "Config::$path", "$path"),
        ],
    );
}

#[tokio::test]
async fn enum_case_and_same_named_static_method_references_stay_apart() {
    let text = concat!(
        "<?php\n",
        "enum Suit {\n",
        "    case Hearts;\n",
        "    public static function Hearts(): self { return self::Hearts; }\n",
        "}\n",
        "Suit::Hearts();\n",
        "$s = Suit::Hearts;\n",
    );
    assert_eq!(
        reference_starts(text, "$s = Suit::Hearts", "Hearts").await,
        vec![
            position_in(text, "case Hearts", "Hearts"),
            position_in(text, "self::Hearts", "Hearts"),
            position_in(text, "$s = Suit::Hearts", "Hearts"),
        ],
    );
    assert_eq!(
        reference_starts(text, "Suit::Hearts()", "Hearts").await,
        vec![
            position_in(text, "function Hearts", "Hearts"),
            position_in(text, "Suit::Hearts()", "Hearts"),
        ],
    );
}

#[tokio::test]
async fn a_bare_docblock_member_reference_counts_for_the_member_it_goes_to() {
    let text = concat!(
        "<?php\n",
        "class Tag {\n",
        "    const name = 'tag';\n",
        "    /** @see Tag::name */\n",
        "    public function name(): string { return self::name; }\n",
        "}\n",
    );
    let see = position_in(text, "@see Tag::name", "name");
    for (needle, counts) in [("const name", true), ("function name", false)] {
        let found = reference_starts(text, needle, "name").await;
        assert_eq!(found.contains(&see), counts, "from {needle:?}: {found:?}");
    }
}

const ATTRIBUTE_WITH_PROMOTED_PARAMETER: &str = r#"<?php
namespace App\Attr;

#[\Attribute]
class Foo
{
    public function __construct(public ?string $bar = null) {}
}

#[Foo(bar: 'hello')]
class Baz
{
    public function read(Foo $foo): ?string { return $foo->bar; }
}
"#;

#[test]
fn promoted_property_references_include_attribute_named_arguments() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_attribute_named_arg.php";
    let content = ATTRIBUTE_WITH_PROMOTED_PARAMETER;
    open_file(&backend, uri, content);

    // From the promoted parameter.
    let results = backend
        .find_references(uri, content, Position::new(6, 49), true)
        .expect("should find references");
    assert_no_duplicates(&results, "attribute_named_arg_from_declaration");
    assert_eq!(reference_lines(&results), vec![6, 9, 12], "{results:#?}");
    let label = results
        .iter()
        .find(|loc| loc.range.start.line == 9)
        .unwrap();
    assert_eq!(
        (label.range.start.character, label.range.end.character),
        (6, 9),
        "the reference covers the label alone"
    );

    // From the label.
    let results = backend
        .find_references(uri, content, Position::new(9, 7), true)
        .expect("should find references");
    assert_eq!(reference_lines(&results), vec![6, 9, 12], "{results:#?}");
}

#[test]
fn attribute_named_argument_for_a_plain_parameter_names_no_property() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_attribute_plain_param.php";
    let content = r#"<?php
#[\Attribute]
class Route
{
    private string $path;

    public function __construct(string $path) { $this->path = $path; }
}

#[Route(path: '/home')]
class HomeController {}
"#;
    open_file(&backend, uri, content);

    // The property's references leave out the label, which names the
    // constructor's parameter rather than the property.
    let results = backend
        .find_references(uri, content, Position::new(4, 20), true)
        .expect("should find references");
    assert_eq!(reference_lines(&results), vec![4, 6], "{results:#?}");

    // And the label leads to no property.
    let results = backend
        .find_references(uri, content, Position::new(9, 9), true)
        .unwrap_or_default();
    assert!(
        results.iter().all(|loc| loc.range.start.line != 4),
        "{results:#?}"
    );
}

#[test]
fn attribute_named_argument_resolves_the_attribute_name_like_php() {
    let backend = create_test_backend();
    let global_uri = "file:///tmp/test_refs_attribute_global.php";
    let global = r#"<?php
#[\Attribute]
class Tag
{
    public function __construct(public string $name) {}
}
"#;
    let app_uri = "file:///tmp/test_refs_attribute_app.php";
    let app = r#"<?php
namespace App;

#[\Attribute]
class Tag
{
    public function __construct(public string $name) {}
}
"#;
    let user_uri = "file:///tmp/test_refs_attribute_user.php";
    let user = r#"<?php
namespace Other;

use App\Tag;

#[Tag(name: 'imported')]
class First {}

#[\Tag(name: 'global')]
class Second {}
"#;
    open_file(&backend, global_uri, global);
    open_file(&backend, app_uri, app);
    open_file(&backend, user_uri, user);

    let label_lines = |results: Vec<Location>| -> Vec<u32> {
        let mut lines: Vec<u32> = results
            .iter()
            .filter(|loc| loc.uri.as_str() == user_uri)
            .map(|loc| loc.range.start.line)
            .collect();
        lines.sort_unstable();
        lines
    };

    let results = backend
        .find_references(app_uri, app, Position::new(6, 46), true)
        .expect("should find references");
    assert_eq!(
        label_lines(results),
        vec![5],
        "the imported `Tag` is App\\Tag"
    );

    let results = backend
        .find_references(global_uri, global, Position::new(4, 46), true)
        .expect("should find references");
    assert_eq!(label_lines(results), vec![8], "`\\Tag` is the global class");
}

#[test]
fn attribute_named_argument_follows_the_inherited_constructor() {
    let backend = create_test_backend();
    let uri = "file:///tmp/test_refs_attribute_inherited_ctor.php";
    let content = r#"<?php
abstract class Base
{
    public function __construct(public int $level = 0) {}
}

#[\Attribute]
class Inherits extends Base {}

#[\Attribute]
class Overrides extends Base
{
    public function __construct(int $level = 0) { parent::__construct($level); }
}

#[Inherits(level: 1)]
#[Overrides(level: 2)]
class Target {}
"#;
    open_file(&backend, uri, content);

    let results = backend
        .find_references(uri, content, Position::new(3, 45), true)
        .expect("should find references");
    assert_eq!(
        reference_lines(&results),
        vec![3, 15],
        "only the constructor that promotes `$level` makes the label the property: {results:#?}"
    );
}

// ─── Named-argument labels ──────────────────────────────────────────────────

const LABELLED_FIELD: &str = concat!(
    "<?php\n",
    "class SelectField\n",
    "{\n",
    "    public function __construct(\n",
    "        public string $name = '',\n",
    "        public string $label = '',\n",
    "    ) {}\n",
    "}\n",
    "\n",
    "$a = new SelectField(name: 'dashboard', label: 'Dashboard');\n",
    "$b = new SelectField();\n",
    "$b->name = 'dashboard';\n",
    "echo $a->label;\n",
);

/// The label a constructor call writes names the promoted property just as
/// `$b->name` does, so both spellings belong to the same reference set.
#[tokio::test]
async fn property_references_include_the_label_that_fills_it() {
    let expected = vec![
        position_in(LABELLED_FIELD, "public string $name", "$name"),
        position_in(LABELLED_FIELD, "name: 'dashboard'", "name"),
        position_in(LABELLED_FIELD, "$b->name", "name"),
    ];
    for needle in ["public string $name", "$b->name"] {
        let found = reference_starts(LABELLED_FIELD, needle, "name").await;
        assert_eq!(found, expected, "from {needle:?}");
    }
}

/// The other label of the same constructor call names the other property, and
/// a search started from a label answers with that property's references.
#[tokio::test]
async fn label_references_are_the_promoted_property_s() {
    let expected = vec![
        position_in(LABELLED_FIELD, "public string $label", "$label"),
        position_in(LABELLED_FIELD, "label: 'Dashboard'", "label"),
        position_in(LABELLED_FIELD, "$a->label", "label"),
    ];
    for needle in ["label: 'Dashboard'", "$a->label"] {
        let found = reference_starts(LABELLED_FIELD, needle, "label").await;
        assert_eq!(found, expected, "from {needle:?}");
    }
}

/// A plain parameter's name is written at the call site as a label, so
/// renaming or finding references to the parameter reaches it as well as the
/// uses inside the function.
#[tokio::test]
async fn parameter_references_include_the_labels_at_the_call_sites() {
    let text = concat!(
        "<?php\n",
        "class Renderer\n",
        "{\n",
        "    public function render(string $field, int $count = 0): string\n",
        "    {\n",
        "        return $field . $count;\n",
        "    }\n",
        "}\n",
        "\n",
        "$out = (new Renderer())->render(field: 'x', count: 2);\n",
        "$out .= $out;\n",
    );
    let expected = vec![
        position_in(text, "string $field", "$field"),
        position_in(text, "return $field", "$field"),
        position_in(text, "field: 'x'", "field"),
    ];
    let found = reference_starts(text, "string $field", "$field").await;
    assert_eq!(found, expected);

    // Starting from the label answers with the same set.
    let from_label = reference_starts(text, "field: 'x'", "field").await;
    assert_eq!(from_label, expected);
}

/// A label at one call and a label of the same name at another call do not
/// name the same parameter, so a search for one leaves the other out.
#[tokio::test]
async fn parameter_labels_of_a_different_function_are_left_out() {
    let text = concat!(
        "<?php\n",
        "class Renderer { public function render(string $field): string { return $field; } }\n",
        "class Saver { public function save(string $field): bool { return true; } }\n",
        "\n",
        "(new Renderer())->render(field: 'x');\n",
        "(new Saver())->save(field: 'y');\n",
    );
    let expected = vec![
        position_in(text, "function render(string $field", "$field"),
        position_in(text, "return $field", "$field"),
        position_in(text, "render(field:", "field"),
    ];
    let found = reference_starts(text, "function render(string $field", "$field").await;
    assert_eq!(
        found, expected,
        "`Saver::save(field:)` names its own parameter"
    );
}

/// A constructor the class inherits is filled by labels written under the
/// child's name, which still bind the parent's promoted property.
#[test]
fn a_label_at_a_subclass_constructor_counts_for_the_inherited_property() {
    let parent = "<?php\nnamespace App;\nclass Field\n{\n    public function __construct(public string $name = '') {}\n}\n";
    let report = "<?php\nnamespace App;\nfunction report(): string\n{\n    $field = new DashboardField(name: 'dashboard');\n    return $field->name;\n}\n";
    let (backend, _dir) = crate::common::create_psr4_workspace(
        r#"{"autoload": {"psr-4": {"App\\": "src/"}}}"#,
        &[
            ("src/Field.php", parent),
            (
                "src/DashboardField.php",
                "<?php\nnamespace App;\nclass DashboardField extends Field {}\n",
            ),
            ("src/Report.php", report),
        ],
    );

    let parent_uri = workspace_uri(&backend, "src/Field.php").to_string();
    let report_uri = workspace_uri(&backend, "src/Report.php").to_string();
    open_file(&backend, &parent_uri, parent);
    open_file(&backend, &report_uri, report);

    let results = backend
        .find_references(
            &parent_uri,
            parent,
            point_at(parent, "string $name", "$name"),
            true,
        )
        .expect("should find references");

    assert_no_duplicates(&results, "inherited_promoted_property_labels");
    let lines: Vec<u32> = results
        .iter()
        .filter(|loc| loc.uri.as_str() == report_uri)
        .map(|loc| loc.range.start.line)
        .collect();
    assert_eq!(
        lines,
        vec![4, 5],
        "the label and the property read in Report.php both reference the inherited property: {results:?}"
    );
}

/// A property declared in the class body next to a same-named parameter that
/// is *not* promoted is not what the label fills: the label names the
/// parameter, so the property's references leave it out and the parameter's
/// take it in.
#[test]
fn a_label_is_not_a_reference_to_a_property_the_parameter_does_not_promote() {
    let class = concat!(
        "<?php\n",
        "namespace App;\n",
        "class Field\n",
        "{\n",
        "    public string $name;\n",
        "\n",
        "    public function __construct(string $name)\n",
        "    {\n",
        "        $this->name = $name;\n",
        "    }\n",
        "}\n",
        "\n",
        "$field = new Field(name: 'x');\n",
    );
    let (backend, _dir) = crate::common::create_psr4_workspace(
        r#"{"autoload": {"psr-4": {"App\\": "src/"}}}"#,
        &[("src/Field.php", class)],
    );
    let uri = workspace_uri(&backend, "src/Field.php").to_string();
    open_file(&backend, &uri, class);

    let property_lines = backend
        .find_references(
            &uri,
            class,
            point_at(class, "public string $name", "$name"),
            true,
        )
        .expect("should find the property's references")
        .iter()
        .map(|loc| loc.range.start.line)
        .collect::<Vec<_>>();
    assert_eq!(
        property_lines,
        vec![4, 8],
        "the property is declared and written; the label fills the parameter, not it: {property_lines:?}"
    );

    let parameter_lines = backend
        .find_references(
            &uri,
            class,
            point_at(class, "__construct(string $name", "$name"),
            true,
        )
        .expect("should find the parameter's references")
        .iter()
        .map(|loc| loc.range.start.line)
        .collect::<Vec<_>>();
    assert_eq!(
        parameter_lines,
        vec![6, 8, 12],
        "the parameter is declared, read in the body, and named by the label: {parameter_lines:?}"
    );
}

/// A template file outside any class types `$this` with a file-level
/// `@var` tag (Magento `.phtml`, plain PHP views).  A method called on that
/// `$this` is a reference to the hinted class's method, found from a search
/// that never opened the template.
#[test]
fn method_called_on_var_hinted_this_outside_a_class_is_a_reference() {
    let (backend, dir) = crate::common::create_psr4_workspace(
        r#"{
            "autoload": {
                "psr-4": {
                    "App\\": "src/"
                }
            }
        }"#,
        &[
            (
                "src/Block.php",
                r#"<?php
namespace App;

class Block {
    public function tiles(): array { return []; }
}
"#,
            ),
            (
                "templates/list.php",
                r#"<?php

use App\Block;

/** @var Block $this */
$this->tiles();
"#,
            ),
        ],
    );

    let block_path = dir.path().join("src/Block.php");
    let block_uri = crate::common::file_uri(&block_path);
    let block_content = std::fs::read_to_string(&block_path).unwrap();
    open_file(&backend, &block_uri, &block_content);

    let results = backend
        .find_references(&block_uri, &block_content, Position::new(4, 21), false)
        .unwrap_or_default();

    let template_lines: Vec<u32> = results
        .iter()
        .filter(|location| location.uri.as_str().ends_with("templates/list.php"))
        .map(|location| location.range.start.line)
        .collect();
    assert_eq!(
        template_lines,
        vec![5],
        "the `$this->tiles()` call in the template is a reference: {results:?}"
    );
}

/// A template that declares a helper class of its own still types its
/// top-level `$this` by the `@var` tag, not by the class it happens to
/// declare further down.
#[test]
fn var_hinted_this_outside_a_class_ignores_a_class_the_template_declares() {
    let (backend, dir) = crate::common::create_psr4_workspace(
        r#"{
            "autoload": {
                "psr-4": {
                    "App\\": "src/"
                }
            }
        }"#,
        &[
            (
                "src/Block.php",
                r#"<?php
namespace App;

class Block {
    public function tiles(): array { return []; }
}
"#,
            ),
            (
                "templates/list.php",
                r#"<?php

use App\Block;

/** @var Block $this */
$this->tiles();

class TemplateHelper {
    public function tiles(): array { return []; }
}
"#,
            ),
        ],
    );

    let block_path = dir.path().join("src/Block.php");
    let block_uri = crate::common::file_uri(&block_path);
    let block_content = std::fs::read_to_string(&block_path).unwrap();
    open_file(&backend, &block_uri, &block_content);

    let results = backend
        .find_references(&block_uri, &block_content, Position::new(4, 21), false)
        .unwrap_or_default();

    let template_lines: Vec<u32> = results
        .iter()
        .filter(|location| location.uri.as_str().ends_with("templates/list.php"))
        .map(|location| location.range.start.line)
        .collect();
    assert_eq!(
        template_lines,
        vec![5],
        "the `$this->tiles()` call is on the hinted `Block`: {results:?}"
    );
}

/// In a closure bound to a class, an access on a subclass reaches the private
/// member of the bound class, wherever the closure is written.
#[tokio::test]
async fn private_member_references_follow_the_class_a_closure_is_bound_to() {
    let backend = create_test_backend();
    let base_uri = Uri::parse("file:///base.php").unwrap();
    open_file(
        &backend,
        base_uri.as_str(),
        r#"<?php
class Base {
    private function secret(): int { return 1; }
    private static function make(): int { return 1; }
}
class Child extends Base {
    public function secret(): string { return ''; }
}
class Host {
    /** @param-closure-this Base $callback */
    public static function bind(callable $callback): void {}
}
"#,
    );
    let provider_uri = Uri::parse("file:///provider.php").unwrap();
    open_file(
        &backend,
        provider_uri.as_str(),
        r#"<?php
class Provider {
    public function boot(Child $child): void {
        Host::bind(function (Child $child) {
            $child->secret();
        });
        $child->secret();
    }
}
"#,
    );
    let static_uri = Uri::parse("file:///static.php").unwrap();
    open_file(
        &backend,
        static_uri.as_str(),
        r#"<?php
class StaticProvider {
    public function boot(): void {
        Host::bind(function () {
            Child::make();
        });
    }
}
"#,
    );
    let this_uri = Uri::parse("file:///this.php").unwrap();
    open_file(
        &backend,
        this_uri.as_str(),
        r#"<?php
class ThisProvider {
    public function boot(): void {
        Host::bind(function () {
            $this->secret();
        });
    }
}
"#,
    );

    let lines = |locations: &[Location]| -> Vec<(String, u32)> {
        let mut lines: Vec<(String, u32)> = locations
            .iter()
            .map(|l| (l.uri.path().to_string(), l.range.start.line))
            .collect();
        lines.sort();
        lines
    };
    let base = references_at(&backend, &base_uri, 2, 23, false).await;
    assert_eq!(
        lines(&base),
        [
            ("/provider.php".to_string(), 4),
            ("/this.php".to_string(), 4)
        ],
        "Base::secret()"
    );
    let child = references_at(&backend, &base_uri, 6, 22, false).await;
    assert_eq!(
        lines(&child),
        [("/provider.php".to_string(), 6)],
        "Child::secret()"
    );
    let make = references_at(&backend, &base_uri, 3, 31, false).await;
    assert_eq!(
        lines(&make),
        [("/static.php".to_string(), 4)],
        "Base::make()"
    );
}
