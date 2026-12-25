//! Integration tests for the `fix` CLI module.
//!
//! Tests exercise the unused-import and deprecated-call fixers with a real
//! `Backend` to verify end-to-end correctness: parse → detect → build
//! edits → apply edits → verify output.

use crate::common::create_test_backend;
use phpantom_lsp::Backend;

/// Parse a PHP file into the backend and run the unused-import fixer,
/// returning the fixed content (the original when the fixer held back).
fn fix_unused_imports(backend: &Backend, uri: &str, content: &str) -> String {
    backend.update_ast(uri, content);
    phpantom_lsp::fix::fix_unused_imports(backend, uri, content)
        .map_or_else(|| content.to_string(), |(fixed, _)| fixed)
}

// ── Single unused import ────────────────────────────────────────────────────

#[test]
fn removes_single_unused_import() {
    let backend = create_test_backend();
    let content = r#"<?php

namespace App;

use App\Models\User;

class Foo {}
"#;

    let result = fix_unused_imports(&backend, "file:///test.php", content);

    assert!(
        !result.contains("use App\\Models\\User"),
        "Unused import should be removed. Got:\n{result}"
    );
    assert!(
        result.contains("class Foo {}"),
        "Class declaration should remain"
    );
}

// ── Multiple unused imports ─────────────────────────────────────────────────

#[test]
fn removes_multiple_unused_imports() {
    let backend = create_test_backend();
    let content = r#"<?php

namespace App;

use App\Models\User;
use App\Models\Post;
use App\Models\Comment;

class Foo {}
"#;

    let result = fix_unused_imports(&backend, "file:///test.php", content);

    assert!(
        !result.contains("use App\\Models\\User"),
        "User import should be removed"
    );
    assert!(
        !result.contains("use App\\Models\\Post"),
        "Post import should be removed"
    );
    assert!(
        !result.contains("use App\\Models\\Comment"),
        "Comment import should be removed"
    );
    assert!(
        result.contains("class Foo {}"),
        "Class declaration should remain"
    );
}

// ── Used import is preserved ────────────────────────────────────────────────

#[test]
fn preserves_used_import() {
    let backend = create_test_backend();
    let content = r#"<?php

namespace App;

use App\Models\User;

class Foo {
    public function bar(): User {
        return new User();
    }
}
"#;

    let result = fix_unused_imports(&backend, "file:///test.php", content);

    assert!(
        result.contains("use App\\Models\\User"),
        "Used import should be preserved. Got:\n{result}"
    );
}

// ── Mix of used and unused imports ──────────────────────────────────────────

#[test]
fn removes_only_unused_from_mixed_imports() {
    let backend = create_test_backend();
    let content = r#"<?php

namespace App;

use App\Models\User;
use App\Models\Post;
use App\Models\Comment;

class Foo {
    public function bar(): User {
        return new User();
    }
}
"#;

    let result = fix_unused_imports(&backend, "file:///test.php", content);

    assert!(
        result.contains("use App\\Models\\User"),
        "Used import (User) should be preserved"
    );
    assert!(
        !result.contains("use App\\Models\\Post"),
        "Unused import (Post) should be removed"
    );
    assert!(
        !result.contains("use App\\Models\\Comment"),
        "Unused import (Comment) should be removed"
    );
}

// ── No imports at all ───────────────────────────────────────────────────────

#[test]
fn no_imports_returns_unchanged() {
    let backend = create_test_backend();
    let content = r#"<?php

namespace App;

class Foo {
    public function bar(): void {}
}
"#;

    let result = fix_unused_imports(&backend, "file:///test.php", content);
    assert_eq!(result, content);
}

// ── All imports used ────────────────────────────────────────────────────────

#[test]
fn all_imports_used_returns_unchanged() {
    let backend = create_test_backend();
    let content = r#"<?php

namespace App;

use App\Models\User;
use App\Models\Post;

class Foo {
    public function bar(): User {
        return new User();
    }
    public function baz(): Post {
        return new Post();
    }
}
"#;

    let result = fix_unused_imports(&backend, "file:///test.php", content);
    assert_eq!(result, content);
}

// ── Group import with one unused member ─────────────────────────────────────

#[test]
fn removes_unused_member_from_group_import() {
    let backend = create_test_backend();
    let content = r#"<?php

namespace App;

use App\Models\{User, Post};

class Foo {
    public function bar(): User {
        return new User();
    }
}
"#;

    let result = fix_unused_imports(&backend, "file:///test.php", content);

    assert!(
        result.contains("User"),
        "Used member (User) should be preserved"
    );
    assert!(
        !result.contains("Post"),
        "Unused member (Post) should be removed from group"
    );
}

#[test]
fn removes_two_unused_members_at_the_end_of_a_group_import() {
    let backend = create_test_backend();
    let content = r#"<?php

namespace App;

use App\Models\{User, Post, Comment};

class Foo {
    public function bar(): User {
        return new User();
    }
}
"#;

    let result = fix_unused_imports(&backend, "file:///test.php", content);

    assert!(
        result.contains("use App\\Models\\{User};"),
        "Group should keep only User and stay closed: {result}"
    );
}

// ── Group import with all members unused ────────────────────────────────────

#[test]
fn removes_entire_group_import_when_all_unused() {
    let backend = create_test_backend();
    let content = r#"<?php

namespace App;

use App\Models\{User, Post};

class Foo {}
"#;

    let result = fix_unused_imports(&backend, "file:///test.php", content);

    assert!(
        !result.contains("use App\\Models"),
        "Entire group import should be removed. Got:\n{result}"
    );
    assert!(
        result.contains("class Foo {}"),
        "Class declaration should remain"
    );
}

// ── Blank line collapsing ───────────────────────────────────────────────────

#[test]
fn collapses_blank_lines_after_removing_all_imports() {
    let backend = create_test_backend();
    let content = "<?php\n\nnamespace App;\n\nuse App\\Models\\User;\n\nclass Foo {}\n";

    let result = fix_unused_imports(&backend, "file:///test.php", content);

    // Should not have double blank lines where the import was.
    assert!(
        !result.contains("\n\n\n"),
        "Should not leave triple newlines. Got:\n{result}"
    );
}

// ── Syntax errors ───────────────────────────────────────────────────────────

/// An import that only the broken code uses looks unused, so nothing is
/// removed until the file parses.
#[test]
fn leaves_the_imports_of_a_file_with_a_syntax_error_alone() {
    let backend = create_test_backend();
    let broken =
        "<?php\nuse App\\StoreOrder;\nuse App\\Another;\n\nfunction store(StoreOrder ) {}\n";
    let uri = "file:///broken.php";
    backend.update_ast(uri, broken);
    assert!(phpantom_lsp::fix::fix_unused_imports(&backend, uri, broken).is_none());

    let valid = broken.replace("StoreOrder )", "StoreOrder $order)");
    assert_eq!(
        fix_unused_imports(&backend, uri, &valid),
        valid.replace("use App\\Another;\n", "")
    );
}

// ── Static method reference keeps import ────────────────────────────────────

#[test]
fn preserves_import_used_in_static_call() {
    let backend = create_test_backend();
    let content = r#"<?php

namespace App;

use App\Utils\Helper;

class Foo {
    public function bar(): void {
        Helper::doSomething();
    }
}
"#;

    let result = fix_unused_imports(&backend, "file:///test.php", content);

    assert!(
        result.contains("use App\\Utils\\Helper"),
        "Import used in static call should be preserved"
    );
}

// ── Import used in type hint ────────────────────────────────────────────────

#[test]
fn preserves_import_used_in_parameter_type_hint() {
    let backend = create_test_backend();
    let content = r#"<?php

namespace App;

use App\Models\User;

class Foo {
    public function bar(User $user): void {}
}
"#;

    let result = fix_unused_imports(&backend, "file:///test.php", content);

    assert!(
        result.contains("use App\\Models\\User"),
        "Import used as parameter type hint should be preserved"
    );
}

// ── Import used in docblock ─────────────────────────────────────────────────

#[test]
fn preserves_import_referenced_in_phpdoc_return_tag() {
    let backend = create_test_backend();
    let content = r#"<?php

namespace App;

use App\Models\User;

class Foo {
    /** @return User */
    public function bar() {}
}
"#;

    let result = fix_unused_imports(&backend, "file:///test.php", content);

    assert!(
        result.contains("use App\\Models\\User"),
        "Import referenced in @return should be preserved"
    );
}

// ── Braced namespace ────────────────────────────────────────────────────────

#[test]
fn removes_unused_import_in_braced_namespace() {
    let backend = create_test_backend();
    let content = r#"<?php

namespace App {
    use App\Models\User;
    use App\Models\Post;

    class Foo {
        public function bar(): User {
            return new User();
        }
    }
}
"#;

    let result = fix_unused_imports(&backend, "file:///test.php", content);

    assert!(
        result.contains("use App\\Models\\User"),
        "Used import should be preserved in braced namespace"
    );
    assert!(
        !result.contains("use App\\Models\\Post"),
        "Unused import should be removed from braced namespace"
    );
}

// ── Trait use statement is not removed ───────────────────────────────────────

#[test]
fn does_not_remove_trait_use_statements() {
    let backend = create_test_backend();
    let content = r#"<?php

namespace App;

use App\Traits\HasName;

class Foo {
    use HasName;
}
"#;

    let result = fix_unused_imports(&backend, "file:///test.php", content);

    assert!(
        result.contains("use App\\Traits\\HasName"),
        "Namespace-level import for trait should be preserved (used by trait-use inside class)"
    );
}

// ── Idempotency ─────────────────────────────────────────────────────────────

#[test]
fn fix_is_idempotent() {
    let backend = create_test_backend();
    let content = r#"<?php

namespace App;

use App\Models\User;
use App\Models\Post;

class Foo {
    public function bar(): User {
        return new User();
    }
}
"#;

    let first_pass = fix_unused_imports(&backend, "file:///test.php", content);

    // Re-parse with the fixed content and fix again.
    let second_pass = fix_unused_imports(&backend, "file:///test.php", &first_pass);

    assert_eq!(
        first_pass, second_pass,
        "Running fix twice should produce the same result"
    );
}

// ── Blank lines around a removed import ─────────────────────────────────────

/// Removing an import from the middle of a contiguous block must not leave
/// a blank line between the survivors.
#[test]
fn removes_middle_import_without_blank_line() {
    let backend = create_test_backend();
    let content = "\
<?php
namespace Test;

use PHPMD\\Node\\AbstractCallableNode;
use PHPMD\\Node\\MethodNode;
use PHPMD\\Rule;
use PHPMD\\Rule\\Design\\CouplingBetweenObjects;

class Foo extends AbstractCallableNode {
    public function bar(MethodNode $m, CouplingBetweenObjects $c): void {}
}
";
    let uri = "file:///test.php";
    backend.update_ast(uri, content);
    let (result, fixes) = phpantom_lsp::fix::fix_unused_imports(&backend, uri, content).unwrap();

    assert_eq!(fixes.len(), 1, "should fix exactly one unused import");
    assert!(
        fixes[0].description.contains("Rule"),
        "should fix the Rule import"
    );

    let expected = "\
<?php
namespace Test;

use PHPMD\\Node\\AbstractCallableNode;
use PHPMD\\Node\\MethodNode;
use PHPMD\\Rule\\Design\\CouplingBetweenObjects;

class Foo extends AbstractCallableNode {
    public function bar(MethodNode $m, CouplingBetweenObjects $c): void {}
}
";
    assert_eq!(
        result, expected,
        "Removing a middle import should not leave a blank line"
    );
}

#[test]
fn removes_first_import_without_blank_line() {
    let backend = create_test_backend();
    let content = "\
<?php
namespace Test;

use PHPMD\\Node\\AbstractCallableNode;
use PHPMD\\Node\\MethodNode;
use PHPMD\\Rule;

class Foo {
    public function bar(MethodNode $m, Rule $r): void {}
}
";
    let uri = "file:///test.php";
    backend.update_ast(uri, content);
    let (result, fixes) = phpantom_lsp::fix::fix_unused_imports(&backend, uri, content).unwrap();

    assert_eq!(fixes.len(), 1);
    assert!(fixes[0].description.contains("AbstractCallableNode"));

    let expected = "\
<?php
namespace Test;

use PHPMD\\Node\\MethodNode;
use PHPMD\\Rule;

class Foo {
    public function bar(MethodNode $m, Rule $r): void {}
}
";
    assert_eq!(
        result, expected,
        "Removing the first import should not leave a blank line"
    );
}

#[test]
fn removes_last_import_without_blank_line() {
    let backend = create_test_backend();
    let content = "\
<?php
namespace Test;

use PHPMD\\Node\\AbstractCallableNode;
use PHPMD\\Node\\MethodNode;
use PHPMD\\Rule;

class Foo {
    public function bar(AbstractCallableNode $a, MethodNode $m): void {}
}
";
    let uri = "file:///test.php";
    backend.update_ast(uri, content);
    let (result, fixes) = phpantom_lsp::fix::fix_unused_imports(&backend, uri, content).unwrap();

    assert_eq!(fixes.len(), 1);
    assert!(fixes[0].description.contains("Rule"));

    let expected = "\
<?php
namespace Test;

use PHPMD\\Node\\AbstractCallableNode;
use PHPMD\\Node\\MethodNode;

class Foo {
    public function bar(AbstractCallableNode $a, MethodNode $m): void {}
}
";
    assert_eq!(
        result, expected,
        "Removing the last import should not leave a blank line"
    );
}

// ── Multi-line group imports ────────────────────────────────────────────────

#[test]
fn removes_unused_member_from_multiline_group_import() {
    let backend = create_test_backend();
    let content = r#"<?php

namespace App;

use App\Models\{
    User,
    Post,
};

class Foo {
    public function bar(): User {
        return new User();
    }
}
"#;

    let result = fix_unused_imports(&backend, "file:///test.php", content);

    assert!(
        result.contains("User"),
        "Used member (User) should be preserved. Got:\n{result}"
    );
    assert!(
        !result.contains("Post"),
        "Unused member (Post) should be removed from group. Got:\n{result}"
    );
    assert!(
        !result.contains("\n\n    \n") && !result.contains("{\n\n"),
        "Removing a member should not leave a blank line in the group. Got:\n{result}"
    );
}

#[test]
fn removes_entire_multiline_group_import_when_all_unused() {
    let backend = create_test_backend();
    let content = r#"<?php

namespace App;

use App\Models\{
    User,
    Post,
};

class Foo {}
"#;

    let result = fix_unused_imports(&backend, "file:///test.php", content);

    assert!(
        !result.contains("use App\\Models"),
        "Entire group import should be removed. Got:\n{result}"
    );
    assert!(
        result.contains("class Foo {}"),
        "Class declaration should remain. Got:\n{result}"
    );
}

#[test]
fn removes_sole_unused_member_of_multiline_group_import() {
    let backend = create_test_backend();
    let content = r#"<?php

namespace App;

use App\Models\{
    Post,
};

class Foo {}
"#;

    let result = fix_unused_imports(&backend, "file:///test.php", content);

    assert!(
        !result.contains("use App\\Models"),
        "A one-member group should be removed outright. Got:\n{result}"
    );
}

#[test]
fn preserves_used_members_of_multiline_group_import() {
    let backend = create_test_backend();
    let content = r#"<?php

namespace App;

use App\Models\{
    User,
    Post,
};

class Foo {
    public function bar(User $u, Post $p): void {}
}
"#;

    let result = fix_unused_imports(&backend, "file:///test.php", content);
    assert_eq!(result, content);
}

#[test]
fn removes_unused_aliased_member_from_group_import() {
    let backend = create_test_backend();
    let content = r#"<?php

namespace App;

use App\Models\{User, Post as BlogPost};

class Foo {
    public function bar(): User {
        return new User();
    }
}
"#;

    let result = fix_unused_imports(&backend, "file:///test.php", content);

    assert!(
        !result.contains("BlogPost"),
        "Unused aliased member should be removed. Got:\n{result}"
    );
    assert!(
        result.contains("use App\\Models\\{User}"),
        "Used member should be preserved. Got:\n{result}"
    );
}

// ── Blade templates ─────────────────────────────────────────────────────────

#[cfg(feature = "laravel")]
#[test]
fn blade_template_imports_are_fixed_against_the_template() {
    let backend = create_test_backend();
    let content = r#"@php
use App\Models\User;
use App\Models\Post;
@endphp

<div>{{ User::query()->count() }}</div>
"#;

    let result = fix_unused_imports(&backend, "file:///views/test.blade.php", content);

    assert!(
        result.contains("use App\\Models\\User;"),
        "Used import should be preserved. Got:\n{result}"
    );
    assert!(
        !result.contains("use App\\Models\\Post;"),
        "Unused import should be removed. Got:\n{result}"
    );
    assert!(
        result.contains("<div>{{ User::query()->count() }}</div>"),
        "The template's markup should be untouched. Got:\n{result}"
    );
}

/// A template's `@use` directives are hoisted out of the virtual PHP it
/// lowers to, so the fixer removes an unused one from the template's own
/// text: the whole directive, or the one member of a group it lists.
#[cfg(feature = "laravel")]
#[test]
fn unused_use_directives_are_removed_from_the_template() {
    let dir = tempfile::tempdir().expect("failed to create temp dir");
    let path = dir.path().join("page.blade.php");
    let content = "@use('App\\Models\\User')\n\
                   @use('App\\Models\\Post')\n\
                   @use('App\\Models\\{Tag, Team}')\n\
                   \n\
                   <div>{{ User::query()->count() }} {{ Team::first() }}</div>\n";
    std::fs::write(&path, content).expect("failed to write the template");
    let uri = tower_lsp_server::gen_lsp_types::Uri::from_file_path(&path)
        .expect("a file URI")
        .to_string();

    let result = fix_unused_imports(&create_test_backend(), &uri, content);

    assert_eq!(
        result,
        "@use('App\\Models\\User')\n\
         @use('App\\Models\\{Team}')\n\
         \n\
         <div>{{ User::query()->count() }} {{ Team::first() }}</div>\n"
    );
}

// ── Deprecated calls ────────────────────────────────────────────────────────

/// Parse a PHP file into the backend and run the deprecated-call fixer,
/// returning the fixed content and the number of fixes applied.
fn fix_deprecated(backend: &Backend, uri: &str, content: &str) -> (String, usize) {
    backend.update_ast(uri, content);
    let (result, fixes) = phpantom_lsp::fix::fix_deprecated(backend, uri, content);
    (result, fixes.len())
}

const DEPRECATED_FUNCTIONS: &str = r#"<?php

namespace App;

use JetBrains\PhpStorm\Deprecated;

#[Deprecated(replacement: 'sum(%parametersList%)')]
function add(int $a, int $b): int { return $a + $b; }

function sum(int $a, int $b): int { return $a + $b; }

"#;

#[test]
fn replaces_deprecated_function_calls() {
    let backend = create_test_backend();
    let content = format!("{DEPRECATED_FUNCTIONS}echo add(1, 2);\necho add($x, 3);\n");

    let (result, fixes) = fix_deprecated(&backend, "file:///test.php", &content);

    assert_eq!(fixes, 2);
    assert!(
        result.ends_with("echo sum(1, 2);\necho sum($x, 3);\n"),
        "Both calls should be replaced. Got:\n{result}"
    );
}

/// A replacement carries its arguments over as written, so the call
/// nested in the outer one's arguments is rewritten on a later pass.
#[test]
fn replaces_deprecated_calls_nested_in_each_other() {
    let backend = create_test_backend();
    let content = format!("{DEPRECATED_FUNCTIONS}echo add(add(1, 2), add(3, 4));\n");

    let (result, fixes) = fix_deprecated(&backend, "file:///test.php", &content);

    assert_eq!(fixes, 3);
    assert!(
        result.ends_with("echo sum(sum(1, 2), sum(3, 4));\n"),
        "Every nested call should be replaced. Got:\n{result}"
    );
}

#[test]
fn replaces_deprecated_method_call_including_its_subject() {
    let backend = create_test_backend();
    let content = r#"<?php

namespace App;

use JetBrains\PhpStorm\Deprecated;

class Clock {
    #[Deprecated(replacement: '%class%->now()')]
    public function current(): int { return 0; }

    public function now(): int { return 0; }
}

function tick(Clock $clock): int {
    return $clock->current();
}
"#;

    let (result, fixes) = fix_deprecated(&backend, "file:///test.php", content);

    assert_eq!(fixes, 1);
    assert!(
        result.contains("return $clock->now();"),
        "The call should be replaced. Got:\n{result}"
    );
}

#[test]
fn leaves_deprecated_calls_without_a_replacement() {
    let backend = create_test_backend();
    let content = r#"<?php

namespace App;

use JetBrains\PhpStorm\Deprecated;

#[Deprecated('use something else')]
function old(): int { return 1; }

echo old();
"#;

    let (result, fixes) = fix_deprecated(&backend, "file:///test.php", content);

    assert_eq!(fixes, 0);
    assert_eq!(result, content);
}

#[test]
fn deprecated_fix_is_idempotent() {
    let backend = create_test_backend();
    let content = format!("{DEPRECATED_FUNCTIONS}echo add(add(1, 2), 3);\n");

    let (first_pass, _) = fix_deprecated(&backend, "file:///test.php", &content);
    let (second_pass, fixes) = fix_deprecated(&backend, "file:///test.php", &first_pass);

    assert_eq!(fixes, 0);
    assert_eq!(first_pass, second_pass);
}

/// The `fix` command runs every rule on the text the one before it left:
/// replacing a deprecated function's calls leaves its import unused, and
/// the import goes in the same run.
#[tokio::test]
async fn fix_command_removes_the_import_a_replaced_call_left_unused() {
    let dir = tempfile::tempdir().expect("failed to create temp dir");
    let root = dir.path();
    std::fs::write(
        root.join("lib.php"),
        r#"<?php

namespace Lib;

use JetBrains\PhpStorm\Deprecated;

#[Deprecated(replacement: '\\Lib\\sum(%parametersList%)')]
function add(int $a, int $b): int { return $a + $b; }

function sum(int $a, int $b): int { return $a + $b; }
"#,
    )
    .unwrap();
    let app = root.join("app.php");
    std::fs::write(
        &app,
        r#"<?php

namespace App;

use function Lib\add;

echo add(1, 2);
"#,
    )
    .unwrap();

    let exit_code = phpantom_lsp::fix::run(phpantom_lsp::fix::FixOptions {
        workspace_root: root.to_path_buf(),
        path_filter: None,
        rules: Vec::new(),
        dry_run: false,
        use_colour: false,
        with_phpstan: false,
        output_format: phpantom_lsp::analyse::OutputFormat::Json,
        global_config: None,
    })
    .await;

    assert_eq!(exit_code, 0);
    assert_eq!(
        std::fs::read_to_string(&app).unwrap(),
        "<?php\n\nnamespace App;\n\necho \\Lib\\sum(1, 2);\n"
    );
}

/// A template's calls are found in the PHP it lowers to and rewritten in
/// the template's own text.
#[cfg(feature = "laravel")]
#[test]
fn replaces_deprecated_calls_in_a_template() {
    let backend = create_test_backend();
    backend.update_ast(
        "file:///lib.php",
        &format!("{DEPRECATED_FUNCTIONS}\n").replace("namespace App;", "namespace Lib;"),
    );
    let dir = tempfile::tempdir().expect("failed to create temp dir");
    let path = dir.path().join("page.blade.php");
    let content = "<div>{{ \\Lib\\add(\\Lib\\add(1, 2), 3) }}</div>\n";
    std::fs::write(&path, content).expect("failed to write the template");
    let uri = tower_lsp_server::gen_lsp_types::Uri::from_file_path(&path)
        .expect("a file URI")
        .to_string();

    let (result, fixes) = fix_deprecated(&backend, &uri, content);

    assert_eq!(fixes, 2);
    assert_eq!(result, "<div>{{ sum(sum(1, 2), 3) }}</div>\n");
}

/// A Tempest view's expressions are reordered in the PHP it lowers to, so
/// its rewrites go through the view's source map too.
#[test]
#[cfg(feature = "tempest")]
fn replaces_deprecated_calls_in_a_tempest_view() {
    let backend = create_test_backend();
    backend.update_ast(
        "file:///lib.php",
        &format!("{DEPRECATED_FUNCTIONS}\n").replace("namespace App;", "namespace Lib;"),
    );
    let dir = tempfile::tempdir().expect("failed to create temp dir");
    let path = dir.path().join("page.view.php");
    let content = "<div :title=\"\\Lib\\add(1, 2)\" :if=\"true\">{{ \\Lib\\add(3, 4) }}</div>\n";
    std::fs::write(&path, content).expect("failed to write the view");
    let uri = tower_lsp_server::gen_lsp_types::Uri::from_file_path(&path)
        .expect("a file URI")
        .to_string();

    let (result, fixes) = fix_deprecated(&backend, &uri, content);

    assert_eq!(fixes, 2);
    assert_eq!(
        result,
        "<div :title=\"sum(1, 2)\" :if=\"true\">{{ sum(3, 4) }}</div>\n"
    );
}

// ── Files outside the project ───────────────────────────────────────────────

/// A symlink out of the project lets the walk index the linked code, but
/// `fix` only rewrites the project's own files.
#[cfg(unix)]
#[tokio::test]
async fn fix_leaves_files_behind_a_symlink_out_of_the_project_alone() {
    let with_unused_import = "<?php\n\nnamespace App;\n\nuse Foo\\Bar;\n\nclass Sym {}\n";
    let base = tempfile::tempdir().unwrap();
    let root = base.path().join("ws");
    let outside = base.path().join("outside");
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(
        root.join("composer.json"),
        r#"{"autoload": {"psr-4": {"App\\": "src/"}}}"#,
    )
    .unwrap();
    std::fs::write(root.join("src/Sym.php"), with_unused_import).unwrap();
    std::fs::write(outside.join("Out.php"), with_unused_import).unwrap();
    std::os::unix::fs::symlink(&outside, root.join("src/leak")).unwrap();

    let code = phpantom_lsp::fix::run(phpantom_lsp::fix::FixOptions {
        workspace_root: root.clone(),
        path_filter: None,
        rules: Vec::new(),
        dry_run: false,
        use_colour: false,
        with_phpstan: false,
        output_format: phpantom_lsp::analyse::OutputFormat::Json,
        global_config: None,
    })
    .await;

    assert_eq!(code, 0);
    let fixed = std::fs::read_to_string(root.join("src/Sym.php")).unwrap();
    assert!(!fixed.contains("use Foo\\Bar;"), "got:\n{fixed}");
    assert_eq!(
        std::fs::read_to_string(outside.join("Out.php")).unwrap(),
        with_unused_import
    );
}

// ── PHPStan rules ───────────────────────────────────────────────────────────

/// `--with-phpstan` runs PHPStan once, removes each type it reports a
/// function never returns, and lets the native rules clean up after it:
/// the import only the removed type used goes in the same run.
#[cfg(unix)]
#[tokio::test]
async fn with_phpstan_removes_unused_return_types() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(
        root.join("composer.json"),
        r#"{"autoload": {"psr-4": {"App\\": "src/"}}}"#,
    )
    .unwrap();
    std::fs::write(root.join("phpstan.neon"), "").unwrap();
    std::fs::write(
        root.join("src/Shop.php"),
        r#"<?php

namespace App;

use Lib\Missing;

class Shop
{
    /**
     * @return Missing|string|null
     */
    public function name(): Missing|string|null
    {
        return 'shop';
    }
}
"#,
    )
    .unwrap();
    // Stands in for PHPStan: records its arguments and reports the two
    // types `name()` never returns, the way PHPStan's JSON format does.
    let phpstan = root.join("fake-phpstan");
    std::fs::write(
        &phpstan,
        r#"#!/bin/sh
echo "$@" > args.txt
cat <<'JSON'
{"totals": {"errors": 0, "file_errors": 2}, "files": {"src/Shop.php": {"errors": 2, "messages": [
  {"message": "Method App\\Shop::name() never returns Lib\\Missing so it can be removed from the return type.", "line": 12, "ignorable": true, "identifier": "return.unusedType"},
  {"message": "Method App\\Shop::name() never returns null so it can be removed from the return type.", "line": 12, "ignorable": true, "identifier": "return.unusedType"}
]}}, "errors": []}
JSON
exit 1
"#,
    )
    .unwrap();
    std::fs::set_permissions(&phpstan, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(
        root.join(".phpantom.toml"),
        format!("[phpstan]\ncommand = {:?}\n", phpstan.to_str().unwrap()),
    )
    .unwrap();

    let code = phpantom_lsp::fix::run(phpantom_lsp::fix::FixOptions {
        workspace_root: root.to_path_buf(),
        path_filter: None,
        rules: Vec::new(),
        dry_run: false,
        use_colour: false,
        with_phpstan: true,
        output_format: phpantom_lsp::analyse::OutputFormat::Json,
        global_config: None,
    })
    .await;

    assert_eq!(code, 0);
    assert_eq!(
        std::fs::read_to_string(root.join("src/Shop.php")).unwrap(),
        r#"<?php

namespace App;

class Shop
{
    /**
     * @return string
     */
    public function name(): string
    {
        return 'shop';
    }
}
"#
    );
    // Without a path to fix, PHPStan analyses the paths its config sets.
    let args = std::fs::read_to_string(root.join("args.txt")).unwrap();
    assert!(!args.contains("src"), "got: {args}");
}

/// `--with-phpstan` removes the members PHPStan reports unused, together
/// with a return type fix on a line below one of them.
#[cfg(unix)]
#[tokio::test]
async fn with_phpstan_removes_unused_members() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(
        root.join("composer.json"),
        r#"{"autoload": {"psr-4": {"App\\": "src/"}}}"#,
    )
    .unwrap();
    std::fs::write(root.join("phpstan.neon"), "").unwrap();
    std::fs::write(
        root.join("src/Shop.php"),
        r#"<?php

namespace App;

class Shop
{
    private const LEGACY = 'x';

    /** @var int */
    private $count, $total;

    /**
     * Old helper.
     */
    private function old(): void
    {
    }

    public function name(): string|null
    {
        return 'shop';
    }
}
"#,
    )
    .unwrap();
    let phpstan = root.join("fake-phpstan");
    std::fs::write(
        &phpstan,
        r#"#!/bin/sh
cat <<'JSON'
{"totals": {"errors": 0, "file_errors": 5}, "files": {"src/Shop.php": {"errors": 5, "messages": [
  {"message": "Constant App\\Shop::LEGACY is unused.", "line": 7, "ignorable": true, "identifier": "classConstant.unused", "tip": "See: https://phpstan.org/developing-extensions/always-used-class-constants"},
  {"message": "Property App\\Shop::$count is unused.", "line": 10, "ignorable": true, "identifier": "property.unused", "tip": "See: https://phpstan.org/developing-extensions/always-read-written-properties"},
  {"message": "Property App\\Shop::$total is unused.", "line": 10, "ignorable": true, "identifier": "property.unused", "tip": "See: https://phpstan.org/developing-extensions/always-read-written-properties"},
  {"message": "Method App\\Shop::old() is unused.", "line": 15, "ignorable": true, "identifier": "method.unused"},
  {"message": "Method App\\Shop::name() never returns null so it can be removed from the return type.", "line": 19, "ignorable": true, "identifier": "return.unusedType"}
]}}, "errors": []}
JSON
exit 1
"#,
    )
    .unwrap();
    std::fs::set_permissions(&phpstan, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(
        root.join(".phpantom.toml"),
        format!("[phpstan]\ncommand = {:?}\n", phpstan.to_str().unwrap()),
    )
    .unwrap();

    let code = phpantom_lsp::fix::run(phpantom_lsp::fix::FixOptions {
        workspace_root: root.to_path_buf(),
        path_filter: None,
        rules: Vec::new(),
        dry_run: false,
        use_colour: false,
        with_phpstan: true,
        output_format: phpantom_lsp::analyse::OutputFormat::Json,
        global_config: None,
    })
    .await;

    assert_eq!(code, 0);
    assert_eq!(
        std::fs::read_to_string(root.join("src/Shop.php")).unwrap(),
        r#"<?php

namespace App;

class Shop
{
    public function name(): string
    {
        return 'shop';
    }
}
"#
    );
}

/// A PHPStan rule is refused without `--with-phpstan`, and an unknown one
/// is refused with it.
#[tokio::test]
async fn phpstan_rules_are_validated() {
    let dir = tempfile::tempdir().unwrap();
    for (rule, with_phpstan) in [
        ("phpstan.return.unusedType", false),
        ("phpstan.nonexistent", true),
    ] {
        let code = phpantom_lsp::fix::run(phpantom_lsp::fix::FixOptions {
            workspace_root: dir.path().to_path_buf(),
            path_filter: None,
            rules: vec![rule.to_string()],
            dry_run: true,
            use_colour: false,
            with_phpstan,
            output_format: phpantom_lsp::analyse::OutputFormat::Json,
            global_config: None,
        })
        .await;
        assert_eq!(code, 1, "{rule}");
    }
}
