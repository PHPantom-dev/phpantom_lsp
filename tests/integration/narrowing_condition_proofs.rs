//! What a condition *proves* about the values it names, and how that
//! proof reaches the scope.
//!
//! A successful `instanceof` filters the subject's union down to the
//! checked class rather than adding it beside the old members; a proof
//! about a `?->` chain's result is a proof about every receiver the chain
//! would have short-circuited on; a type guard is the only thing that
//! says what a value read from an unknown source is; and a null check on
//! an array element records the element that was checked, not the whole
//! array's value type.

use crate::common::{
    assert_assigned_types, assigned_type, create_test_backend, create_test_backend_with_full_stubs,
    hover_at, hover_text, slow_diagnostic_messages,
};
use phpantom_lsp::Backend;

// ─── Helpers ────────────────────────────────────────────────────────────────

/// Hover on the variable that the marker line `// <-- here` points at.
///
/// Keeps the tests readable when scaffolding shifts: the assertion names
/// the line by its marker rather than by a literal line number.
fn hover_marked(backend: &Backend, uri: &str, content: &str) -> String {
    let line = content
        .lines()
        .position(|l| l.contains("// <-- here"))
        .expect("fixture should carry a `// <-- here` marker") as u32;
    let text = content.lines().nth(line as usize).unwrap();
    let column = text.find('$').expect("marked line should name a variable") as u32 + 1;
    hover_text(&hover_at(backend, uri, content, line, column).expect("expected hover")).to_string()
}

/// The whole hover on the assignment to `var`, which shows each class of a
/// union in a block of its own.
fn hover_assignment(backend: &Backend, content: &str, var: &str) -> String {
    let needle = format!("{var} = ");
    let (line, text) = content
        .lines()
        .enumerate()
        .find(|(_, l)| l.trim_start().starts_with(&needle))
        .expect("the fixture should assign the variable");
    let column = (text.len() - text.trim_start().len()) as u32 + 1;
    let uri = "file:///hover_assignment.php";
    hover_text(&hover_at(backend, uri, content, line as u32, column).expect("expected hover"))
        .to_string()
}

const SCAFFOLD: &str = r#"
class Configuration {}
class Node {}
class AbstractNode {
    public function getNode(): Node { return new Node(); }
}
class Container {
    /** @return object|null */
    public function get(string $id) { return null; }
}
class Image {
    public ?int $fileId = null;
    public static function first(): ?Image { return null; }
}
"#;

// ─── instanceof filters the union, it does not extend it ────────────────────

/// `assert($x instanceof C)` on an `object|null` subject leaves `C`, not
/// `object|null|C`: the check rules out everything the class does not
/// cover, including the null.
#[test]
fn assert_instanceof_filters_a_broad_union() {
    let backend = create_test_backend();
    let uri = "file:///assert_instanceof.php";
    let content = format!(
        r#"<?php
{SCAFFOLD}
function f(Container $c): void {{
    $obj = $c->get('config');
    assert($obj instanceof Configuration);
    $obj; // <-- here
}}
"#
    );

    let text = hover_marked(&backend, uri, &content);
    assert!(
        text.contains("Configuration"),
        "expected Configuration, got: {text}"
    );
    assert!(
        !text.contains("object") && !text.contains("null"),
        "the check rules out the rest of the union, got: {text}"
    );
}

/// The `if (!$x instanceof C) { throw; }` guard proves exactly what the
/// `assert()` above does, so its fall-through must narrow the same way.
#[test]
fn negated_instanceof_guard_filters_a_broad_union() {
    let backend = create_test_backend();
    let uri = "file:///guard_instanceof.php";
    let content = format!(
        r#"<?php
{SCAFFOLD}
function f(Container $c): void {{
    $obj = $c->get('config');
    if (!$obj instanceof Configuration) {{
        throw new \RuntimeException('missing');
    }}
    $obj; // <-- here
}}
"#
    );

    let text = hover_marked(&backend, uri, &content);
    assert!(
        text.contains("Configuration"),
        "expected Configuration, got: {text}"
    );
    assert!(
        !text.contains("object") && !text.contains("null"),
        "the guard rules out the rest of the union, got: {text}"
    );
}

// ─── A proof about a `?->` chain is a proof about its receivers ─────────────

/// `$image?->fileId !== null` can only hold when `$image` is not null:
/// otherwise the chain short-circuits to `null` and the check fails.
#[test]
fn nullsafe_non_null_check_narrows_the_receiver() {
    let backend = create_test_backend();
    let uri = "file:///nullsafe_check.php";
    let content = format!(
        r#"<?php
{SCAFFOLD}
function f(): void {{
    $image = Image::first();
    if ($image?->fileId !== null) {{
        $image; // <-- here
    }}
}}
"#
    );

    let text = hover_marked(&backend, uri, &content);
    assert!(text.contains("Image"), "expected Image, got: {text}");
    assert!(
        !text.contains("null"),
        "the receiver cannot be null inside the branch, got: {text}"
    );
}

/// The same proof arrives through a guard clause: a falsy chain leaves
/// the function, so past it the receiver is non-null.
#[test]
fn nullsafe_truthy_guard_narrows_the_receiver() {
    let backend = create_test_backend();
    let uri = "file:///nullsafe_guard.php";
    let content = format!(
        r#"<?php
{SCAFFOLD}
function f(): void {{
    $image = Image::first();
    if (!$image?->fileId) {{
        return;
    }}
    $image; // <-- here
}}
"#
    );

    let text = hover_marked(&backend, uri, &content);
    assert!(text.contains("Image"), "expected Image, got: {text}");
    assert!(
        !text.contains("null"),
        "the receiver cannot be null past the guard, got: {text}"
    );
}

/// A chain that passes an `instanceof` check held an object, so its
/// receivers were not null either.
#[test]
fn nullsafe_instanceof_guard_narrows_the_receiver() {
    let backend = create_test_backend();
    let uri = "file:///nullsafe_instanceof.php";
    let content = r#"<?php
class Journey {}
class Tier { public ?Journey $journey = null; }
function f(?Tier $tier): void {
    if (!$tier?->journey instanceof Journey) {
        return;
    }
    $tier; // <-- here
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(text.contains("Tier"), "expected Tier, got: {text}");
    assert!(
        !text.contains("null"),
        "the receiver cannot be null past the guard, got: {text}"
    );
}

/// `null > $x` is never true, so a chain that compared greater than a
/// value held a non-null value, written either way round.
#[test]
fn nullsafe_greater_than_narrows_the_receiver() {
    let backend = create_test_backend();
    for (name, condition) in [
        ("gt", "$image?->fileId > 0"),
        ("lt", "0 < $image?->fileId"),
        ("not_le", "!($image?->fileId <= 0)"),
    ] {
        let uri = format!("file:///nullsafe_order_{name}.php");
        let content = format!(
            r#"<?php
{SCAFFOLD}
function f(): void {{
    $image = Image::first();
    if ({condition}) {{
        $image; // <-- here
    }}
}}
"#
        );

        let text = hover_marked(&backend, &uri, &content);
        assert!(
            text.contains("Image"),
            "{condition}: expected Image, got: {text}"
        );
        assert!(
            !text.contains("null"),
            "{condition}: the receiver cannot be null inside the branch, got: {text}"
        );
    }
}

/// `null >= 0` and `null < 1` are both true, so the non-strict and the
/// lesser directions prove nothing about the receiver.
#[test]
fn nullsafe_non_strict_order_leaves_the_receiver_alone() {
    let backend = create_test_backend();
    for (name, condition) in [
        ("ge", "$image?->fileId >= 0"),
        ("lt", "$image?->fileId < 1"),
    ] {
        let uri = format!("file:///nullsafe_order_keep_{name}.php");
        let content = format!(
            r#"<?php
{SCAFFOLD}
function f(): void {{
    $image = Image::first();
    if ({condition}) {{
        $image; // <-- here
    }}
}}
"#
        );

        let text = hover_marked(&backend, &uri, &content);
        assert!(
            text.contains("?Image") || text.contains("null"),
            "{condition}: the receiver may still be null, got: {text}"
        );
    }
}

/// The else branch gets no such proof — a null receiver is exactly one of
/// the ways the check fails, so the declared type must survive intact.
#[test]
fn nullsafe_check_leaves_the_else_branch_alone() {
    let backend = create_test_backend();
    let uri = "file:///nullsafe_else.php";
    let content = format!(
        r#"<?php
{SCAFFOLD}
function f(): void {{
    $image = Image::first();
    if ($image?->fileId !== null) {{
        return;
    }}
    $image; // <-- here
}}
"#
    );

    let text = hover_marked(&backend, uri, &content);
    assert!(
        text.contains("?Image") || text.contains("null"),
        "a failing check leaves null in play, got: {text}"
    );
}

// ─── Variables a branch writes together share one null ─────────────────────

const REGISTRY: &str = r#"
class Reflection {}
class Acceptor {}
class Registry {
    public function find(string $name): ?Reflection { return null; }
    public function select(Reflection $r): Acceptor { return new Acceptor(); }
}
"#;

/// `$acceptor` is written on exactly the path that leaves `$reflection`
/// holding a value, so the two are null together or not at all.  Testing
/// one of them therefore settles the other, even though the branch that
/// correlated them is long over and the test never names `$acceptor`.
#[test]
fn variables_written_on_the_same_path_share_their_null() {
    let backend = create_test_backend();
    let uri = "file:///correlated_null.php";
    let content = format!(
        r#"<?php
{REGISTRY}
function f(Registry $registry, string $name): void {{
    $acceptor = null;
    $reflection = null;
    if ($name !== '') {{
        $reflection = $registry->find($name);
        if ($reflection !== null) {{
            $acceptor = $registry->select($reflection);
        }}
    }}

    if ($reflection !== null) {{
        $acceptor; // <-- here
    }}
}}
"#
    );

    let text = hover_marked(&backend, uri, &content);
    assert!(text.contains("Acceptor"), "expected Acceptor, got: {text}");
    assert!(
        !text.contains("null"),
        "the check on $reflection rules out $acceptor's null too, got: {text}"
    );
}

/// Two variables written under conditions of their own are not
/// correlated, however alike the two branches look.  Proving one is not
/// null says nothing about whether the other's branch ran.
#[test]
fn variables_written_in_separate_branches_stay_independent() {
    let backend = create_test_backend();
    let uri = "file:///independent_null.php";
    let content = format!(
        r#"<?php
{REGISTRY}
function f(bool $a, bool $b): void {{
    $acceptor = null;
    $reflection = null;
    if ($a) {{
        $reflection = new Reflection();
    }}
    if ($b) {{
        $acceptor = new Acceptor();
    }}

    if ($reflection !== null) {{
        $acceptor; // <-- here
    }}
}}
"#
    );

    let text = hover_marked(&backend, uri, &content);
    assert!(
        text.contains("null"),
        "$acceptor's branch may not have run, got: {text}"
    );
}

/// Writing to one of the pair on a path that leaves the other alone
/// breaks the correlation: past that branch, a value in `$reflection` no
/// longer means the branch that filled `$acceptor` is the one that ran.
#[test]
fn a_later_write_breaks_the_correlation() {
    let backend = create_test_backend();
    let uri = "file:///broken_correlation.php";
    let content = format!(
        r#"<?php
{REGISTRY}
function f(bool $a, bool $b): void {{
    $acceptor = null;
    $reflection = null;
    if ($a) {{
        $reflection = new Reflection();
        $acceptor = new Acceptor();
    }}
    if ($b) {{
        $reflection = new Reflection();
    }}

    if ($reflection !== null) {{
        $acceptor; // <-- here
    }}
}}
"#
    );

    let text = hover_marked(&backend, uri, &content);
    assert!(
        text.contains("null"),
        "the second branch fills only $reflection, got: {text}"
    );
}

/// Writing an element changes the array's value, so what a branch proved
/// the whole array held stops applying. Re-testing the condition that
/// filled the first key must not put the array back to the one-key shape
/// that branch left, dropping the keys written since: every `$flag` branch
/// writes its key into the array the last one left.
#[test]
fn an_element_write_breaks_a_proof_about_the_whole_array() {
    let backend = create_test_backend();
    let uri = "file:///element_write_correlation.php";
    let content = r#"<?php
function f(bool $flag): void {
    $data = [];
    if ($flag) { $data['a'] = 1; }
    if ($flag) { $data['b'] = 2; }
    if ($flag) { $data['c'] = 3; }
    $data; // <-- here
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(
        text.contains("$data = array{}|array{a: 1, b: 2, c: 3}"),
        "every branch's key stays in the shape, got: {text}"
    );
}

/// The same goes for a write under a key that is not known until runtime,
/// which adds each branch's value to the array's element type.
#[test]
fn a_dynamic_key_write_breaks_a_proof_about_the_whole_array() {
    let backend = create_test_backend();
    let uri = "file:///dynamic_write_correlation.php";
    let content = r#"<?php
function f(bool $flag, int $id): void {
    $data = [];
    if ($flag) { $data[$id] = ['a' => 1]; }
    if ($flag) { $data[$id] = ['b' => 2]; }
    if ($flag) { $data[$id] = ['c' => 3]; }
    $data; // <-- here
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(
        text.contains("array{a: 1}")
            && text.contains("array{b: 2}")
            && text.contains("array{c: 3}"),
        "every branch's write is still in the array, got: {text}"
    );
}

/// And for `array_push()`, which writes through its argument. Every `if`
/// tests the same flag, so either all three pushes ran or none did.
#[test]
fn an_array_push_breaks_a_proof_about_the_whole_array() {
    let backend = create_test_backend();
    let uri = "file:///array_push_correlation.php";
    let content = r#"<?php
function f(bool $flag): void {
    $data = [];
    if ($flag) { array_push($data, 'a'); }
    if ($flag) { array_push($data, 1); }
    if ($flag) { array_push($data, true); }
    $data; // <-- here
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(
        text.contains("array{'a', 1, true}"),
        "every branch's push is still in the array, got: {text}"
    );
}

// ─── A type guard on a value of unknown type establishes it ────────────────

/// `$row->version` on a bare `stdClass` resolves to nothing, and the
/// `assert(is_string(...))` is then the only statement that says what the
/// value is.  Skipping the guard for want of a prior type throws away the
/// one piece of information available.
#[test]
fn type_guard_types_a_value_read_from_an_unknown_source() {
    let backend = create_test_backend();
    let uri = "file:///guard_unknown.php";
    let content = r#"<?php
/** @param list<stdClass> $rows */
function f(array $rows): void {
    foreach ($rows as $row) {
        $version = $row->version;
        assert(is_string($version));
        $version; // <-- here
    }
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(text.contains("string"), "expected string, got: {text}");
}

/// The fall-through of a guard carries the same proof, so an unknown
/// subject is typed there too.
#[test]
fn type_guard_types_an_unknown_subject_past_a_guard_clause() {
    let backend = create_test_backend();
    let uri = "file:///guard_fallthrough.php";
    let content = r#"<?php
/** @param list<stdClass> $rows */
function f(array $rows): void {
    foreach ($rows as $row) {
        $version = $row->version;
        if (!is_string($version)) {
            continue;
        }
        $version; // <-- here
    }
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(text.contains("string"), "expected string, got: {text}");
}

/// The proof only holds where the branch does.  An entry the scope has no
/// type for stands for a value that could be anything, and joining that
/// with the branch's `Configuration` is still anything — otherwise a bare
/// `if` would type a variable the code never learned anything about.
#[test]
fn a_proof_about_an_unknown_subject_does_not_outlive_its_branch() {
    let backend = create_test_backend();
    let uri = "file:///guard_join.php";
    let content = format!(
        r#"<?php{SCAFFOLD}
/** @param list<stdClass> $rows */
function f(array $rows): void {{
    foreach ($rows as $row) {{
        $version = $row->version;
        if ($version instanceof Configuration) {{
        }}
        $version; // <-- here
    }}
}}
"#
    );

    let text = hover_marked(&backend, uri, &content);
    assert!(
        !text.contains("Configuration"),
        "the branch-local proof must not survive the join, got: {text}"
    );
}

/// The negated spelling proves the same thing on the implicit-else path,
/// and leaks the same way if the join adopts it.
#[test]
fn a_negated_proof_about_an_unknown_subject_does_not_outlive_its_branch() {
    let backend = create_test_backend();
    let uri = "file:///guard_join_negated.php";
    let content = format!(
        r#"<?php{SCAFFOLD}
/** @param list<stdClass> $rows */
function f(array $rows): void {{
    foreach ($rows as $row) {{
        $version = $row->version;
        if (!$version instanceof Configuration) {{
        }}
        $version; // <-- here
    }}
}}
"#
    );

    let text = hover_marked(&backend, uri, &content);
    assert!(
        !text.contains("Configuration"),
        "the implicit-else proof must not survive the join, got: {text}"
    );
}

/// A variable the code never assigned has no entry in the scope at all,
/// and a type check on it still says what it is past the guard.
#[test]
fn type_guard_types_a_never_assigned_variable_past_a_guard_clause() {
    let backend = create_test_backend();
    let uri = "file:///guard_never_assigned.php";
    let content = r#"<?php
function f(): void {
    if (!is_int($count)) {
        throw new \Exception();
    }
    $count; // <-- here
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(text.contains("int"), "expected int, got: {text}");
}

/// A class named in a string is fully qualified: PHP reads it without the
/// file's namespace or imports, so `is_a($o, 'Foo')` names the global
/// `Foo` even where a written `Foo` would mean the imported `App\Foo`.
#[test]
fn is_a_reads_a_class_name_string_as_fully_qualified() {
    let backend = create_test_backend();
    let content_checking = |class: &str| {
        format!(
            r#"<?php
namespace {{
    class Foo {{}}
}}
namespace App {{
    class Foo {{}}
}}
namespace Caller {{
    use App\Foo;
    function f(object $o): void {{
        if (is_a($o, '{class}')) {{
            $o; // <-- here
        }}
    }}
}}
"#
        )
    };

    let global = hover_marked(
        &backend,
        "file:///is_a_global.php",
        &content_checking("Foo"),
    );
    assert!(
        global.contains("Foo") && !global.contains("App"),
        "expected the global Foo, got: {global}"
    );
    let leading_slash = hover_marked(
        &backend,
        "file:///is_a_leading_slash.php",
        &content_checking("\\\\Foo"),
    );
    assert!(
        leading_slash.contains("Foo") && !leading_slash.contains("App"),
        "expected the global Foo, got: {leading_slash}"
    );
    let namespaced = hover_marked(
        &backend,
        "file:///is_a_namespaced.php",
        &content_checking("App\\\\Foo"),
    );
    assert!(
        namespaced.contains("namespace App;") && namespaced.contains("$o = Foo"),
        "expected App\\Foo, got: {namespaced}"
    );
}

// ─── Each branch contributes its end state, and only that ──────────────────

/// The implicit else of a check the subject already satisfies describes a
/// run that cannot happen, so the reassignment the branch made is the only
/// thing the join has to carry.
#[test]
fn a_reassignment_under_an_always_true_check_survives_the_join() {
    let backend = create_test_backend();
    let uri = "file:///branch_reassign.php";
    let content = format!(
        r#"<?php{SCAFFOLD}
function f(AbstractNode $v): void {{
    if ($v instanceof AbstractNode) {{
        $v = $v->getNode();
    }}
    $v; // <-- here
}}
"#
    );

    let text = hover_marked(&backend, uri, &content);
    assert!(text.contains("Node"), "expected Node, got: {text}");
    assert!(
        !text.contains("AbstractNode"),
        "the impossible else path carries no AbstractNode to the join, got: {text}"
    );
}

/// The other direction: a branch that only narrowed hands the join an
/// intersection its sibling path already covers, so the declared type is
/// what comes out.
#[test]
fn a_branch_local_intersection_collapses_back_at_the_join() {
    let backend = create_test_backend();
    let uri = "file:///branch_narrow.php";
    let content = format!(
        r#"<?php{SCAFFOLD}
interface Verbose {{}}
function f(Node $r): void {{
    if ($r instanceof Verbose) {{
    }}
    $r; // <-- here
}}
"#
    );

    let text = hover_marked(&backend, uri, &content);
    assert!(text.contains("Node"), "expected Node, got: {text}");
    assert!(
        !text.contains("Verbose"),
        "the branch-local intersection must not survive the join, got: {text}"
    );
}

// ─── A null check on an array element refines that element ─────────────────

/// A generic `array<int, string|null>` has no per-key slot to refine, so
/// the proof has to be recorded against the element the check named.
#[test]
fn isset_on_an_array_element_refines_that_element() {
    let backend = create_test_backend();
    let uri = "file:///isset_element.php";
    let content = r#"<?php
/** @param array<int, string|null> $m */
function f(array $m): void {
    if (isset($m[0])) {
        $x = $m[0];
        $x; // <-- here
    }
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(text.contains("string"), "expected string, got: {text}");
    assert!(
        !text.contains("null"),
        "the isset() rules out null for this element, got: {text}"
    );
}

/// The `!== null` and `assert(isset(...))` spellings carry the same proof
/// and must land in the same place.
#[test]
fn non_null_check_on_an_array_element_refines_that_element() {
    let backend = create_test_backend();
    let uri = "file:///element_not_null.php";
    let content = r#"<?php
/** @param array<int, string|null> $m */
function f(array $m): void {
    assert(isset($m[0]));
    $x = $m[0];
    $x; // <-- here
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(text.contains("string"), "expected string, got: {text}");
    assert!(
        !text.contains("null"),
        "the assertion rules out null for this element, got: {text}"
    );
}

/// A variable index can address any entry of a constant shape, so a guard
/// through one keeps the union of the shape's values rather than `mixed`.
#[test]
fn isset_guard_on_a_shape_read_with_a_variable_key_keeps_the_element_type() {
    let backend = create_test_backend();
    let uri = "file:///isset_shape_dynamic_key.php";
    let content = r#"<?php
class P { public int $id = 0; }
function f(P $a, P $b, int $k): void {
    $g = [$a];
    $g[] = $b;
    if (!isset($g[$k])) { return; }
    $x = $g[$k];
    $x; // <-- here
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(text.contains("$x = P"), "expected P, got: {text}");
}

// ─── An optional shape key may not be there at all ─────────────────────────

/// Reading a key the shape marks optional yields the `null` PHP gives for an
/// offset an array does not have, so code that has not checked for it sees
/// that it might be missing. A key the shape requires reads as itself.
#[test]
fn reading_an_optional_shape_key_may_yield_null() {
    let backend = create_test_backend();
    let uri = "file:///optional_shape_key.php";
    let content = r#"<?php
/** @param array{file: string, type?: string} $frame */
function f(array $frame): void {
    $required = $frame['file'];
    $optional = $frame['type'];
    $optional; // <-- here
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(
        text.contains("?string"),
        "the key may be absent, and reading a missing offset is null: {text}"
    );

    let required = hover_at(&backend, uri, content, 3, 5).expect("expected hover");
    let required = hover_text(&required);
    assert!(
        !required.contains("null"),
        "a required key is always there: {required}"
    );
}

/// `!empty($frame['type'])` proves the key is there and truthy, exactly as
/// `isset()` does — including in an expression position, where the proof has
/// to travel through the ternary's own narrowing rather than a branch body.
#[test]
fn not_empty_on_an_optional_shape_key_proves_it_is_there() {
    let backend = create_test_backend();
    let uri = "file:///not_empty_shape_key.php";
    let content = r#"<?php
/** @param array{file: string, type?: string} $frame */
function f(array $frame): void {
    $type = !empty($frame['type']) ? $frame['type'] : 'fallback';
    $type; // <-- here
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(text.contains("string"), "expected string, got: {text}");
    assert!(
        !text.contains("null"),
        "the check rules out both the missing key and a falsy value: {text}"
    );
}

/// `array_key_exists()` proves the key is there, so the read is no
/// longer the `null` a missing offset yields.
#[test]
fn array_key_exists_on_an_optional_shape_key_proves_it_is_there() {
    let backend = create_test_backend();
    let uri = "file:///key_exists_shape_key.php";
    let content = r#"<?php
/** @param array{file: string, type?: string} $frame */
function f(array $frame): void {
    if (array_key_exists('type', $frame)) {
        $type = $frame['type'];
        $type; // <-- here
    }
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(text.contains("string"), "expected string, got: {text}");
    assert!(
        !text.contains("null"),
        "the key is known to be present: {text}"
    );
}

/// A union of shapes is one of them at runtime, so a check that only some
/// of them can pass picks those out: the guard's fall-through has the
/// longer tuple, and a write to its last slot does not report the shorter
/// one gaining a slot.
#[test]
fn array_key_exists_picks_the_shapes_that_hold_the_key() {
    let backend = create_test_backend();
    let uri = "file:///key_exists_shape_union.php";
    let content = r#"<?php
/** @param array{string, null}|array{string, bool, int} $data */
function f(array $data): void {
    if (!array_key_exists(2, $data)) {
        return;
    }
    $data; // <-- here
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(
        text.contains("array{string, bool, int}") && !text.contains("null"),
        "only the shape holding key 2 passes the check: {text}"
    );
}

/// The subject may be a property rather than a local, and the guard may
/// be written as an early return.
#[test]
fn array_key_exists_guard_clause_proves_a_property_shape_key() {
    let backend = create_test_backend();
    let uri = "file:///key_exists_property.php";
    let content = r#"<?php
class Excluder {
    /** @var array{analyse?: list<string>} */
    private array $paths = [];

    public function f(): void {
        if (!array_key_exists('analyse', $this->paths)) {
            return;
        }
        $analyse = $this->paths['analyse'];
        $analyse; // <-- here
    }
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(
        text.contains("list<string>"),
        "expected list<string>, got: {text}"
    );
    assert!(
        !text.contains("null"),
        "the guard's fall-through proves the key is present: {text}"
    );
}

/// Presence is all `array_key_exists()` proves: a key declared nullable
/// keeps its `null`, which is where it differs from `isset()`.
#[test]
fn array_key_exists_does_not_rule_out_a_null_value() {
    let backend = create_test_backend();
    let uri = "file:///key_exists_nullable_value.php";
    let content = r#"<?php
/** @param array{type?: string|null} $frame */
function f(array $frame): void {
    if (array_key_exists('type', $frame)) {
        $type = $frame['type'];
        $type; // <-- here
    }
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(
        text.contains("null") || text.contains("?string"),
        "the value itself may still be null: {text}"
    );
}

/// A key held in a variable proves as much as the literal it holds, and a
/// failed check drops the optional key from the shape.
#[test]
fn array_key_exists_with_a_variable_key_marks_the_shape_key() {
    let backend = create_test_backend();
    let uri = "file:///key_exists_variable_key.php";
    let content = r#"<?php
/** @param array{0: int, 1?: string} $shape */
function f(array $shape): void {
    $k = 1;
    if (!array_key_exists($k, $shape)) {
        $shape; // <-- here
    }
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(
        text.contains("array{int}") || text.contains("array{0: int}"),
        "the missing key is gone from the shape: {text}"
    );
}

/// Whatever key `array_key_exists()` found, the array holding it is not
/// the `[]` a loop's first pass starts from, so reading the key back does
/// not give the `null` an empty array would.
#[test]
fn array_key_exists_with_an_unknown_key_rules_out_the_empty_array() {
    let backend = create_test_backend();
    let uri = "file:///key_exists_unknown_key.php";
    let content = r#"<?php
function f(array $items, array $counts): void {
    $results = [];
    foreach ($items as $item) {
        foreach ($counts as $n) {
            $key = $item->key();
            if (array_key_exists($key, $results)) {
                $row = $results[$key];
                $row; // <-- here
                $results[$key]['count'] += $n;
            } else {
                $results[$key] = ['count' => $n, 'item' => $item];
            }
        }
    }
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(
        text.contains("count"),
        "expected the row shape, got: {text}"
    );
    assert!(
        !text.contains("null"),
        "the key is known to be present: {text}"
    );
}

/// A write through the found key updates the element that is there
/// rather than creating one, so the array after the loop has no variant
/// holding only the written key.
#[test]
fn array_key_exists_with_an_unknown_key_writes_into_the_existing_element() {
    let backend = create_test_backend();
    let uri = "file:///key_exists_unknown_key_write.php";
    let content = r#"<?php
function f(array $items, array $counts): void {
    $results = [];
    foreach ($items as $item) {
        foreach ($counts as $n) {
            if ($item->matches($n)) {
                $key = $item->key();
                if (array_key_exists($key, $results)) {
                    $results[$key]['count'] += $n;
                } else {
                    $results[$key] = ['count' => $n, 'item' => $item];
                }
            }
        }
    }
    $results; // <-- here
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(
        text.contains("item: mixed"),
        "expected the row shape, got: {text}"
    );
    assert!(
        !text.contains("array{count: int|float}"),
        "no element holds only the written key: {text}"
    );
}

/// A successful `isset()` on an offset proves the key is one of the keys
/// the array holds.
#[test]
fn isset_on_an_offset_narrows_the_key_to_the_array_keys() {
    let backend = create_test_backend();
    let uri = "file:///isset_key_domain.php";
    let content = r#"<?php
function f(string $s): void {
    $arr = ['a' => 1, 'b' => 2, 3 => 3];
    if (isset($arr[$s])) {
        $s; // <-- here
    }
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(
        text.contains("'3'|'a'|'b'") || text.contains("'a'|'b'|'3'"),
        "expected the array's keys as strings, got: {text}"
    );
}

/// `array_key_exists()` narrows the key to the array's declared key type,
/// so passing it on as that type is not an error.
#[test]
fn array_key_exists_narrows_the_key_to_the_declared_key_type() {
    let backend = create_test_backend();
    let uri = "file:///key_exists_key_type.php";
    let content = r#"<?php
function takesString(string $s): void {}
/** @param array<string, int> $values */
function g(int|string $key, array $values): void {
    if (array_key_exists($key, $values)) {
        takesString($key);
    }
}
"#;

    let errors = argument_type_errors(&backend, uri, content);
    assert!(errors.is_empty(), "unexpected errors: {errors:?}");
}

/// Writing through a key the check narrowed to the shape's keys keeps the
/// shape rather than widening it to `array<K, V>`.
#[test]
fn writing_through_a_narrowed_key_keeps_the_shape() {
    let backend = create_test_backend();
    let uri = "file:///isset_key_write.php";
    let content = r#"<?php
function f(string $glue): void {
    $seen = ['|' => false, '&' => false];
    assert(isset($seen[$glue]));
    $seen[$glue] = true;
    $seen; // <-- here
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(
        text.contains("array{'|': bool, '&': bool}"),
        "expected the shape to survive the write, got: {text}"
    );
}

/// A check compared against `true` proves what the check does.
#[test]
fn a_check_compared_to_true_narrows_like_the_check() {
    let backend = create_test_backend();
    let uri = "file:///check_identical_true.php";
    let content = r#"<?php
/** @param list<int> $haystack */
function f(?int $x, array $haystack): void {
    if (in_array($x, $haystack, true) === true) {
        $x; // <-- here
    }
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(
        text.contains("int") && !text.contains("?int") && !text.contains("null"),
        "expected int, got: {text}"
    );
}

/// Failing `=== true` proves the check failed only when the check can
/// return nothing else truthy.
#[test]
fn a_check_not_identical_to_false_narrows_only_a_boolean_check() {
    let backend = create_test_backend_with_full_stubs();
    let uri = "file:///check_not_identical_false.php";
    let content = r#"<?php
function f(int|string $x): void {
    if (is_string($x) !== false) {
        $x; // <-- here
    }
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(
        text.contains("string") && !text.contains("int"),
        "expected string, got: {text}"
    );
}

// ─── An inline `@var` seeds the assignment, then flows ─────────────────────

/// The annotation describes what the assignment produced, not what the
/// variable is at every later read: an ordinary `!== null` guard has to
/// strip the null half the same way it would without the annotation.
#[test]
fn an_inline_var_annotation_submits_to_a_later_null_guard() {
    let backend = create_test_backend();
    let uri = "file:///var_then_guard.php";
    let content = r#"<?php
class Cache {
    /** @return mixed */
    public static function get(string $key) { return null; }
}
function f(): void {
    /** @var null|list<int> $cached */
    $cached = Cache::get('key');
    if ($cached !== null) {
        $cached; // <-- here
    }
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(
        text.contains("list<int>"),
        "expected list<int>, got: {text}"
    );
    assert!(
        !text.contains("null"),
        "the `!== null` guard rules out the null half, got: {text}"
    );
}

/// A reassignment below the annotation wins over it, exactly as it would
/// over any other type the walker had established.
#[test]
fn an_inline_var_annotation_yields_to_a_later_reassignment() {
    let backend = create_test_backend();
    let uri = "file:///var_then_reassign.php";
    let content = r#"<?php
class Ticket {}
function f(): void {
    /** @var array<int> $item */
    $item = [];
    $item = new Ticket();
    $item; // <-- here
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(text.contains("Ticket"), "expected Ticket, got: {text}");
    assert!(
        !text.contains("array"),
        "the reassignment replaces the annotated type, got: {text}"
    );
}

// ─── A truthy test rules out the members that are always falsy ─────────────

/// `?? []` on a nullable value leaves `string|array{}`, and `array{}` is
/// the empty array, which PHP always treats as false.  A truthy guard
/// therefore proves the value is the string half, and passing it on to a
/// function that wants a `string` is not a mistake.
#[test]
fn a_truthy_guard_rules_out_the_empty_array_shape() {
    let backend = create_test_backend();
    let uri = "file:///truthy_empty_shape.php";
    let content = r#"<?php
function f(?string $s): void {
    $value = $s ?? [];
    if ($value) {
        $value; // <-- here
    }
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(text.contains("string"), "expected string, got: {text}");
    assert!(
        !text.contains("array"),
        "an empty array shape cannot survive a truthy test, got: {text}"
    );
}

/// `!empty()` reaches the same rule through the same narrowing, so the
/// two spellings of the guard agree.
#[test]
fn a_not_empty_guard_rules_out_the_empty_array_shape() {
    let backend = create_test_backend();
    let uri = "file:///not_empty_empty_shape.php";
    let content = r#"<?php
function f(?string $s): void {
    $value = $s ?? [];
    if (!empty($value)) {
        $value; // <-- here
    }
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(text.contains("string"), "expected string, got: {text}");
    assert!(
        !text.contains("array"),
        "an empty array shape cannot survive a truthy test, got: {text}"
    );
}

/// A shape with a required field is a non-empty array, so it is truthy and
/// must survive the same guard the empty one is dropped by.
#[test]
fn a_truthy_guard_keeps_a_shape_that_has_a_required_field() {
    let backend = create_test_backend();
    let uri = "file:///truthy_filled_shape.php";
    let content = r#"<?php
/** @return array{id: int}|null */
function load(): ?array { return null; }
function f(): void {
    $row = load();
    if ($row) {
        $row; // <-- here
    }
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(
        text.contains("id"),
        "a shape with a required field is truthy, got: {text}"
    );
}

/// The falsy string and int literals go the same way: `'0'` and `0` are
/// false in PHP, so a truthy branch cannot be holding either.
#[test]
fn a_truthy_guard_rules_out_the_falsy_literals() {
    let backend = create_test_backend();
    let uri = "file:///truthy_literals.php";
    let content = r#"<?php
/** @return 'yes'|'0'|0|7 */
function pick() { return 7; }
function f(): void {
    $picked = pick();
    if ($picked) {
        $picked; // <-- here
    }
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(text.contains("yes"), "the truthy string stays, got: {text}");
    assert!(text.contains('7'), "the truthy int stays, got: {text}");
    assert!(
        !text.contains("'0'") && !text.contains('0'),
        "`'0'` and `0` are falsy in PHP, got: {text}"
    );
}

/// An `isset()` on a chain whose middle segment is a variable index proves
/// the optional shape key at the end of it is there, the same way a chain
/// of literal keys does. The subject key records the index variable, so the
/// proof survives to the read that follows.
#[test]
fn isset_narrows_a_chain_through_a_variable_index() {
    let backend = create_test_backend();
    let uri = "file:///isset_variable_index.php";
    let content = r#"<?php
/**
 * @param array{files?: array<string, array{violations?: list<string>}>} $state
 */
function f(array $state, string $path): void {
    if (!isset($state['files'][$path]['violations'])) {
        return;
    }
    $found = $state['files'][$path]['violations']; // <-- here
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(
        text.contains("list<string>"),
        "expected the shape's list, got: {text}"
    );
    assert!(
        !text.contains("null"),
        "an optional key proved present is not null, got: {text}"
    );
}

/// The same proof read from inside the `isset()` branch rather than after
/// a guard clause.
#[test]
fn isset_narrows_a_chain_through_a_variable_index_inside_the_branch() {
    let backend = create_test_backend();
    let uri = "file:///isset_variable_index_branch.php";
    let content = r#"<?php
/**
 * @param array{files?: array<string, array{violations?: list<string>}>} $state
 */
function f(array $state, string $path): void {
    if (isset($state['files'][$path]['violations'])) {
        $found = $state['files'][$path]['violations']; // <-- here
    }
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(
        text.contains("list<string>"),
        "expected the shape's list, got: {text}"
    );
    assert!(
        !text.contains("null"),
        "an optional key proved present is not null, got: {text}"
    );
}

/// The index variable is part of what the proof was made about, so writing
/// to it makes the recorded narrowing stale: the chain now addresses a
/// different element and the optional key is unproven again.
#[test]
fn writing_the_index_variable_drops_the_isset_proof() {
    let backend = create_test_backend();
    let uri = "file:///isset_variable_index_reassigned.php";
    let content = r#"<?php
/**
 * @param array{files?: array<string, array{violations?: list<string>}>} $state
 */
function f(array $state, string $path, string $other): void {
    if (!isset($state['files'][$path]['violations'])) {
        return;
    }
    $path = $other;
    $found = $state['files'][$path]['violations']; // <-- here
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(
        text.contains("$found = ?list<string>"),
        "a proof about a different element does not carry over, got: {text}"
    );
}

/// PHPStan leaves `str_replace()`'s `array|string` unchecked, and a check on
/// an offset of it says nothing that should make the argument check strict.
#[test]
fn an_offset_check_keeps_a_lenient_union_lenient() {
    let backend = create_test_backend_with_full_stubs();
    let uri = "file:///lenient_union_offset_check.php";
    let php = r#"<?php
function takesString(string $s): void {}
/** @param mixed $subject */
function compared($subject): void {
    $raw = str_replace(' ', '', $subject);
    if ($raw[0] !== '(') {
        takesString($raw);
    }
    takesString($raw);
}
/** @param mixed $subject */
function checked($subject, int $i): void {
    $raw = str_replace(' ', '', $subject);
    if (isset($raw[0])) {
        takesString($raw);
    }
    if (isset($raw[$i])) {
        takesString($raw);
    }
    takesString($raw);
}
/** @param string|array<string> $strict */
function control($strict): void {
    if (isset($strict[0])) {
        takesString($strict);
    }
}
"#;
    let errors = argument_type_errors(&backend, uri, php);
    assert_eq!(
        errors.len(),
        1,
        "only the declared union is strict, got: {errors:?}"
    );
}

// ─── The proof reaches the chain through the value it was stored in ─────────

const CHAIN_SCAFFOLD: &str = r#"
class Period {}
class Agreement {
    public function latestPeriod(): ?Period { return null; }
}
function accept(Agreement $agreement): void {}
"#;

/// Run the slow diagnostic pipeline and keep the argument-type errors a
/// lost narrowing produces.
fn argument_type_errors(backend: &Backend, uri: &str, php: &str) -> Vec<String> {
    slow_diagnostic_messages(backend, uri, php, "type_mismatch_argument")
}

/// The guard names only the chain's *result*, but a null `$agreement`
/// short-circuits the chain to `null`, so past the guard the receiver
/// cannot be null either.
#[test]
fn a_guard_on_a_stored_chain_result_narrows_the_receiver() {
    let backend = create_test_backend();
    let uri = "file:///chain_stored.php";
    let content = format!(
        r#"<?php
{CHAIN_SCAFFOLD}
function process(?Agreement $agreement): void {{
    $period = $agreement?->latestPeriod();
    if (!$period instanceof Period) {{
        return;
    }}
    accept($agreement);
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert!(
        errors.is_empty(),
        "the receiver cannot be null past the guard, got: {errors:?}"
    );
}

/// The branch that runs when the chain *did* yield null learns nothing:
/// a null receiver is exactly one of the ways it gets there.
#[test]
fn a_stored_chain_result_leaves_the_failing_path_alone() {
    let backend = create_test_backend();
    let uri = "file:///chain_stored_else.php";
    let content = format!(
        r#"<?php
{CHAIN_SCAFFOLD}
function process(?Agreement $agreement): void {{
    $period = $agreement?->latestPeriod();
    if ($period !== null) {{
        return;
    }}
    accept($agreement);
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert_eq!(
        errors.len(),
        1,
        "a failing chain leaves the receiver's null in play, got: {errors:?}"
    );
}

/// Writing to the receiver between the chain and the guard drops the
/// proof: what the guard rules out is the value the chain ran against,
/// not whatever the variable holds now.
#[test]
fn reassigning_the_receiver_drops_the_chain_proof() {
    let backend = create_test_backend();
    let uri = "file:///chain_reassigned.php";
    let content = format!(
        r#"<?php
{CHAIN_SCAFFOLD}
function process(?Agreement $agreement): void {{
    $period = $agreement?->latestPeriod();
    $agreement = null;
    if ($period !== null) {{
        accept($agreement);
    }}
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert_eq!(
        errors.len(),
        1,
        "the reassigned receiver is not what the guard proved, got: {errors:?}"
    );
}

// ─── Comparing a chain to a value that cannot be null proves it ran ─────────

const COMPARE_SCAFFOLD: &str = r#"
final class NodeX {
    public function getParent(): ?NodeX { return null; }
    public function getChild(): NodeX { return $this; }
    public function getInner(): object { return $this; }
    public function maybeInner(): ?object { return null; }
}
"#;

/// A `?->` chain that short-circuited would hold `null`, and `null` is
/// never identical to a value whose type excludes it — so the comparison
/// succeeding proves the chain ran, receivers and all.  The plain `->`
/// links written after the `?->` are part of the same chain.
#[test]
fn a_chain_compared_to_a_non_nullable_value_narrows_the_receiver() {
    let backend = create_test_backend();
    let uri = "file:///chain_identity.php";
    let content = format!(
        r#"<?php
{COMPARE_SCAFFOLD}
function strip(NodeX $n): void {{
    $parent = $n->getParent();
    if ($parent?->getChild()->getInner() === $n->getInner()) {{
        $parent; // <-- here
    }}
}}
"#
    );

    let text = hover_marked(&backend, uri, &content);
    assert!(text.contains("NodeX"), "expected NodeX, got: {text}");
    assert!(
        !text.contains("null") && !text.contains("?NodeX"),
        "the chain cannot have short-circuited inside the branch, got: {text}"
    );
}

/// The mirror image: a `!==` that failed is an `===` that held, so the
/// else branch carries the same proof.
#[test]
fn a_failing_inequality_narrows_the_receiver_in_the_else_branch() {
    let backend = create_test_backend();
    let uri = "file:///chain_identity_else.php";
    let content = format!(
        r#"<?php
{COMPARE_SCAFFOLD}
function strip(NodeX $n): void {{
    $parent = $n->getParent();
    if ($parent?->getChild()->getInner() !== $n->getInner()) {{
        return;
    }}
    $parent; // <-- here
}}
"#
    );

    let text = hover_marked(&backend, uri, &content);
    assert!(text.contains("NodeX"), "expected NodeX, got: {text}");
    assert!(
        !text.contains("null") && !text.contains("?NodeX"),
        "the chain cannot have short-circuited past the guard, got: {text}"
    );
}

/// Nothing is proven when the other side can be null too: both sides
/// being `null` is one of the ways the comparison succeeds.
#[test]
fn a_chain_compared_to_a_nullable_value_leaves_the_receiver_alone() {
    let backend = create_test_backend();
    let uri = "file:///chain_identity_nullable.php";
    let content = format!(
        r#"<?php
{COMPARE_SCAFFOLD}
function strip(NodeX $n): void {{
    $parent = $n->getParent();
    if ($parent?->getChild()->getInner() === $n->maybeInner()) {{
        $parent; // <-- here
    }}
}}
"#
    );

    let text = hover_marked(&backend, uri, &content);
    assert!(
        text.contains("?NodeX") || text.contains("null"),
        "a nullable comparand proves nothing, got: {text}"
    );
}

// ─── A `match (true)` arm's conditions hold inside its result ───────────────

const MATCH_SCAFFOLD: &str = r#"
function takesInt(int $i): void {}
/** @param list<int> $args */
function takesList(array $args): void {}
"#;

/// The `!== null` conjuncts of an arm's condition prove the values
/// non-null within that arm's result, exactly as the equivalent `if`
/// does.
#[test]
fn a_match_true_arm_narrows_inside_its_result() {
    let backend = create_test_backend();
    let uri = "file:///match_arm_narrowing.php";
    let content = format!(
        r#"<?php
{MATCH_SCAFFOLD}
function label(?int $buy, string $kind): void {{
    $value = match (true) {{
        $kind === 'xy' && $buy !== null => $buy,
        default => 0,
    }};
    takesInt($value);
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert!(
        errors.is_empty(),
        "the arm's own condition rules the null out, got: {errors:?}"
    );
}

/// The proof reaches the elements of an array the arm builds, not just a
/// value it returns directly.
#[test]
fn a_match_true_arm_narrows_the_array_it_builds() {
    let backend = create_test_backend();
    let uri = "file:///match_arm_array.php";
    let content = format!(
        r#"<?php
{MATCH_SCAFFOLD}
function label(?int $buy, ?int $pay): void {{
    $textArgs = match (true) {{
        $buy !== null && $pay !== null => [$buy, $pay],
        default => [],
    }};
    takesList($textArgs);
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert!(
        errors.is_empty(),
        "the elements are what the condition proved them to be, got: {errors:?}"
    );
}

/// An arm runs when *any* of its conditions matched, so a fact only one
/// of them establishes is not a fact in the body.
#[test]
fn an_arm_condition_that_only_sometimes_proves_it_narrows_nothing() {
    let backend = create_test_backend();
    let uri = "file:///match_arm_partial.php";
    let content = format!(
        r#"<?php
{MATCH_SCAFFOLD}
function label(?int $buy, ?int $pay): void {{
    $value = match (true) {{
        $buy !== null, $pay !== null => $buy,
        default => 0,
    }};
    takesInt($value);
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert_eq!(
        errors.len(),
        1,
        "only one of the two conditions rules the null out, got: {errors:?}"
    );
}

/// Reaching a later arm means every arm above it was tested and failed,
/// so the `default` sees the inverse of their conditions.
#[test]
fn a_later_arm_sees_the_inverse_of_the_arms_above_it() {
    let backend = create_test_backend();
    let uri = "file:///match_arm_default.php";
    let content = format!(
        r#"<?php
{MATCH_SCAFFOLD}
function label(?int $buy): void {{
    $value = match (true) {{
        $buy === null => 0,
        default => $buy,
    }};
    takesInt($value);
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert!(
        errors.is_empty(),
        "the arm above ruled the null out, got: {errors:?}"
    );
}

const MATCH_BODY_SCAFFOLD: &str = r#"
class Cat {}
class Dog {}
function takesString(string $s): void {}
function takesBoth(string $a, string $b): string { return $a . $b; }
function takesDog(Dog $dog): string { return ''; }
"#;

/// The failed arms narrow the code inside a later arm's body too, not
/// just the value the `match` produces.
#[test]
fn a_default_arm_body_sees_the_inverse_of_the_arms_above_it() {
    let backend = create_test_backend_with_full_stubs();
    let uri = "file:///match_arm_default_body.php";
    let content = r#"<?php
declare(strict_types=1);
namespace Repro;
final class MatchTrue
{
    public function label(?string $name): string
    {
        return match (true) {
            null === $name => 'none',
            default => \strtoupper($name),
        };
    }
}
"#;

    let errors = argument_type_errors(&backend, uri, content);
    assert!(
        errors.is_empty(),
        "the arm above ruled the null out, got: {errors:?}"
    );
}

/// Every failed arm contributes its inverse, so the `default` sees all of
/// them at once and a middle arm sees the ones above it.
#[test]
fn each_arm_body_sees_the_inverse_of_every_arm_above_it() {
    let backend = create_test_backend();
    let uri = "file:///match_arm_three.php";
    let content = format!(
        r#"<?php
{MATCH_BODY_SCAFFOLD}
function label(?string $a, ?string $b): string {{
    return match (true) {{
        null === $a => 'no a',
        null === $b => takesBoth($a, 'no b'),
        default => takesBoth($a, $b),
    }};
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert!(
        errors.is_empty(),
        "the arms above ruled both nulls out, got: {errors:?}"
    );
}

/// An arm with several conditions failed only when all of them did, so
/// every one of their inverses holds below it.
#[test]
fn every_condition_of_a_failed_arm_holds_inverted_below_it() {
    let backend = create_test_backend();
    let uri = "file:///match_arm_multi_condition.php";
    let content = format!(
        r#"<?php
{MATCH_BODY_SCAFFOLD}
function label(?string $a, ?string $b): string {{
    return match (true) {{
        null === $a, $b === null => 'missing',
        default => takesBoth($a, $b),
    }};
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert!(errors.is_empty(), "neither condition held, got: {errors:?}");
}

/// A failed `instanceof` arm excludes the class it checked.
#[test]
fn a_failed_instanceof_arm_excludes_its_class_below_it() {
    let backend = create_test_backend();
    let uri = "file:///match_arm_instanceof.php";
    let content = format!(
        r#"<?php
{MATCH_BODY_SCAFFOLD}
function label(Cat|Dog $pet): string {{
    return match (true) {{
        $pet instanceof Cat => 'cat',
        default => takesDog($pet),
    }};
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert!(
        errors.is_empty(),
        "the arm above ruled the Cat out, got: {errors:?}"
    );
}

/// `default` runs only once every other arm failed, wherever it is
/// written in the list.
#[test]
fn a_default_arm_written_first_still_sees_every_other_arm_fail() {
    let backend = create_test_backend();
    let uri = "file:///match_arm_default_first.php";
    let content = format!(
        r#"<?php
{MATCH_BODY_SCAFFOLD}
function label(?string $a): void {{
    match (true) {{
        default => takesString($a),
        null === $a => null,
    }};
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert!(
        errors.is_empty(),
        "the null arm is tested before the default runs, got: {errors:?}"
    );
}

/// Hover inside a later arm reads the same narrowed type the diagnostics
/// do.
#[test]
fn hover_in_a_later_arm_sees_the_inverse_of_the_arms_above_it() {
    let backend = create_test_backend();
    let uri = "file:///match_arm_hover.php";
    let content = format!(
        r#"<?php
{MATCH_BODY_SCAFFOLD}
function label(?string $a, Cat|Dog $pet): void {{
    match (true) {{
        null === $a, $pet instanceof Cat => null,
        default =>
            $a, // <-- here
    }};
}}
"#
    );

    let text = hover_marked(&backend, uri, &content);
    assert!(
        text.contains("string") && !text.contains("?string") && !text.contains("null"),
        "the arm above ruled the null out, got: {text}"
    );
}

/// A `default` written before the hovered arm adds nothing to its narrowing:
/// only the arms that actually failed above it do.
#[test]
fn hover_in_an_arm_below_a_default_sees_the_arms_above_it() {
    let backend = create_test_backend();
    let uri = "file:///match_arm_hover_after_default.php";
    let content = format!(
        r#"<?php
{MATCH_BODY_SCAFFOLD}
function label(?string $a): void {{
    match (true) {{
        default => null,
        null === $a => null,
        true =>
            $a, // <-- here
    }};
}}
"#
    );

    let text = hover_marked(&backend, uri, &content);
    assert!(
        text.contains("string") && !text.contains("?string") && !text.contains("null"),
        "the arm above ruled the null out, and the default before it changed nothing, got: {text}"
    );
}

/// The failed arms prove nothing about a variable they never tested.
#[test]
fn a_failed_arm_does_not_narrow_a_variable_it_did_not_test() {
    let backend = create_test_backend();
    let uri = "file:///match_arm_untested.php";
    let content = format!(
        r#"<?php
{MATCH_BODY_SCAFFOLD}
function label(?string $a, ?string $b): string {{
    return match (true) {{
        null === $a => 'no a',
        default => takesBoth($a, $b),
    }};
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert_eq!(
        errors.len(),
        1,
        "only `$a` was ruled non-null, got: {errors:?}"
    );
    assert!(
        errors[0].contains("$b"),
        "the error is about `$b`, got: {errors:?}"
    );
}

/// An arm's own condition does not leak into the arms below it: they run
/// when it failed, not when it held.
#[test]
fn an_arm_condition_does_not_narrow_the_arms_below_it() {
    let backend = create_test_backend();
    let uri = "file:///match_arm_no_leak.php";
    let content = format!(
        r#"<?php
{MATCH_BODY_SCAFFOLD}
function label(?string $a): void {{
    match (true) {{
        $a !== null => takesString($a),
        default => takesString($a),
    }};
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert_eq!(
        errors.len(),
        1,
        "the default runs only when `$a` is null, got: {errors:?}"
    );
}

/// An arm fails on every value other than `true`, so a condition that is
/// not a boolean proves nothing by failing: `5` fails it as well as `0`.
#[test]
fn a_failed_arm_with_a_non_boolean_condition_proves_nothing() {
    let backend = create_test_backend();
    let uri = "file:///match_arm_non_boolean.php";
    let content = format!(
        r#"<?php
declare(strict_types=1);
{MATCH_BODY_SCAFFOLD}
function label(int $count): void {{
    match (true) {{
        $count => null,
        default => takesString($count),
    }};
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert!(
        errors.len() == 1 && errors[0].contains("got int"),
        "`$count` is still any int below the arm, got: {errors:?}"
    );
}

/// The same for hover: an object is never `true`, so failing the arm does
/// not make it `null`.
#[test]
fn hover_below_a_failed_non_boolean_arm_keeps_the_type() {
    let backend = create_test_backend();
    let uri = "file:///match_arm_non_boolean_hover.php";
    let content = format!(
        r#"<?php
{MATCH_BODY_SCAFFOLD}
function label(?Cat $cat): void {{
    match (true) {{
        $cat => null,
        default =>
            $cat, // <-- here
    }};
}}
"#
    );

    let text = hover_marked(&backend, uri, &content);
    assert!(
        text.contains("Cat"),
        "an object fails the arm too, so it is not ruled out, got: {text}"
    );
}

/// The value of the `match` sees the same narrowing in a `default` written
/// first.
#[test]
fn the_match_value_from_a_default_written_first_sees_the_other_arms_fail() {
    let backend = create_test_backend();
    let uri = "file:///match_value_default_first.php";
    let content = format!(
        r#"<?php
{MATCH_BODY_SCAFFOLD}
function label(?string $a): void {{
    $label = match (true) {{
        default => $a,
        null === $a => 'none',
    }};
    takesString($label);
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert!(
        errors.is_empty(),
        "the null arm is tested before the default runs, got: {errors:?}"
    );
}

/// Two failed arms that test the same variable both narrow the value of the
/// `match`, rather than the later one replacing the earlier.
#[test]
fn the_match_value_sees_every_failed_arm_on_the_same_variable() {
    let backend = create_test_backend();
    let uri = "file:///match_value_two_arms.php";
    let content = format!(
        r#"<?php
{MATCH_BODY_SCAFFOLD}
function label(Cat|Dog|null $pet): string {{
    $dog = match (true) {{
        $pet instanceof Cat => new Dog(),
        null === $pet => new Dog(),
        default => $pet,
    }};
    return takesDog($dog);
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert!(
        errors.is_empty(),
        "both the Cat and the null were ruled out, got: {errors:?}"
    );
}

/// An arm runs when *any* of its conditions held, so its body sees what
/// either of them proves, not what both would.
#[test]
fn an_arm_body_sees_what_any_one_of_its_conditions_proves() {
    let backend = create_test_backend();
    let uri = "file:///match_arm_body_any_condition.php";
    let content = format!(
        r#"<?php
{MATCH_BODY_SCAFFOLD}
function label(Cat|Dog|null $pet): void {{
    match (true) {{
        $pet instanceof Cat, $pet instanceof Dog => takesDog($pet),
        default => null,
    }};
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert_eq!(
        errors.len(),
        1,
        "the Cat condition alone lets a Cat into the arm, got: {errors:?}"
    );
}

/// The value of the `match` reads the arm the same way: a condition on
/// another variable lets the arm run whatever this one holds.
#[test]
fn the_match_value_from_an_arm_with_several_conditions_sees_any_of_them() {
    let backend = create_test_backend();
    let uri = "file:///match_value_any_condition.php";
    let content = format!(
        r#"<?php
{MATCH_BODY_SCAFFOLD}
function label(Cat|Dog $pet, Cat|Dog $other): string {{
    $dog = match (true) {{
        $pet instanceof Dog, $other instanceof Dog => $pet,
        default => new Dog(),
    }};
    return takesDog($dog);
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert_eq!(
        errors.len(),
        1,
        "the arm also runs for a Cat `$pet` when `$other` is the Dog, got: {errors:?}"
    );
}

/// A `match ($x::class)` arm with a condition that names no class runs for
/// whatever class that condition holds, so it does not narrow the subject.
#[test]
fn a_class_match_arm_with_a_condition_naming_no_class_does_not_narrow() {
    let backend = create_test_backend();
    let uri = "file:///class_match_dynamic_condition.php";
    let content = format!(
        r#"<?php
{MATCH_BODY_SCAFFOLD}
function label(Cat|Dog $pet, string $cls): void {{
    match ($pet::class) {{
        Dog::class, $cls => takesDog($pet),
        default => null,
    }};
    $dog = match ($pet::class) {{
        Dog::class, $cls => $pet,
        default => new Dog(),
    }};
    takesDog($dog);
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert_eq!(
        errors.len(),
        2,
        "`$cls` may name the Cat, in the body and in the value, got: {errors:?}"
    );
}

/// Hover inside such an arm reads the join of the conditions too, which
/// still rules out what every one of them rules out.
#[test]
fn hover_in_an_arm_with_several_conditions_sees_their_join() {
    let backend = create_test_backend();
    let uri = "file:///match_arm_hover_any_condition.php";
    let content = format!(
        r#"<?php
{MATCH_BODY_SCAFFOLD}
function label(Cat|Dog|null $pet): void {{
    match (true) {{
        $pet instanceof Cat, $pet instanceof Dog =>
            $pet, // <-- here
        default => null,
    }};
}}
"#
    );

    let text = hover_marked(&backend, uri, &content);
    assert!(
        text.contains("Cat") && text.contains("Dog") && !text.contains("null"),
        "either class can reach the arm, and the null cannot, got: {text}"
    );
}

/// The left operand of an `&&` in an arm condition narrows the operands
/// to its right, as the same condition does in an `if`.
#[test]
fn an_and_chain_in_an_arm_condition_narrows_its_later_operands() {
    let backend = create_test_backend();
    let uri = "file:///match_arm_condition_and_chain.php";
    let content = format!(
        r#"<?php
{MATCH_BODY_SCAFFOLD}
function label(?string $s): void {{
    match (true) {{
        is_string($s) && takesString($s) => null,
        default => null,
    }};
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert!(
        errors.is_empty(),
        "the left operand ruled the null out, got: {errors:?}"
    );
}

/// The same for hover inside the right operand.
#[test]
fn hover_in_an_arm_condition_sees_its_and_chain_narrowing() {
    let backend = create_test_backend();
    let uri = "file:///match_arm_condition_and_chain_hover.php";
    let content = format!(
        r#"<?php
{MATCH_BODY_SCAFFOLD}
function label(?string $s): void {{
    match (true) {{
        is_string($s) &&
            $s => null, // <-- here
        default => null,
    }};
}}
"#
    );

    let text = hover_marked(&backend, uri, &content);
    assert!(
        text.contains("string") && !text.contains("?string") && !text.contains("null"),
        "the left operand ruled the null out, got: {text}"
    );
}

/// A `match` or ternary in the right operand of `&&` starts from what the
/// left operand proved, in its arm conditions and bodies alike.
#[test]
fn a_branch_inside_an_and_operand_sees_the_left_operands_proof() {
    let backend = create_test_backend();
    let uri = "file:///match_in_and_operand.php";
    let content = r#"<?php
class Foo { public bool $flag = true; }
function takesFoo(Foo $f): bool { return true; }

function inCondition(?Foo $x): void {
    $x !== null && match (true) { takesFoo($x) => 1, default => 0 };
}

function inBody(?Foo $x): void {
    $x !== null && match (true) { $x->flag => takesFoo($x), default => 0 };
}

function inTernary(?Foo $x): void {
    $x !== null && ($x->flag ? takesFoo($x) : false);
}

function returned(?Foo $x): bool {
    return $x === null || match (true) { takesFoo($x) => true, default => false };
}
"#;

    let errors = argument_type_errors(&backend, uri, content);
    assert!(
        errors.is_empty(),
        "the left operand ruled the null out, got: {errors:?}"
    );
}

/// A `match` passed straight into a call narrows its arms the way the
/// same `match` assigned to a variable first does.
#[test]
fn a_match_passed_as_an_argument_sees_its_failed_arms() {
    let backend = create_test_backend();
    let uri = "file:///match_value_as_argument.php";
    let content = format!(
        r#"<?php
{MATCH_BODY_SCAFFOLD}
function label(Cat|Dog $pet): string {{
    return takesDog(match (true) {{ $pet instanceof Cat => new Dog(), default => $pet }});
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert!(
        errors.is_empty(),
        "the arm above ruled the Cat out, got: {errors:?}"
    );
}

/// The same with the arm's own condition doing the narrowing.
#[test]
fn a_match_passed_as_an_argument_sees_its_arm_conditions() {
    let backend = create_test_backend();
    let uri = "file:///match_value_as_argument_own_arm.php";
    let content = format!(
        r#"<?php
{MATCH_BODY_SCAFFOLD}
function label(?string $a, Cat|Dog $pet): void {{
    takesString(match (true) {{ $a !== null => $a, default => 'none' }});
    takesDog(match (true) {{ $pet instanceof Dog => $pet, default => new Dog() }});
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert!(
        errors.is_empty(),
        "the arm's condition ruled the null out, got: {errors:?}"
    );
}

// ─── A helper that bails out on its condition proves the other half ─────────

const BAIL_SCAFFOLD: &str = r#"
class Admin {
    public function grantPermission(string $name): void {}
}
class User {
    public string $email = '';
}
function abort_if(bool $boolean, int $code): void {}
function abort_unless(bool $boolean, int $code): void {}
function throw_if(bool $condition, string $exception): void {}
function throw_unless(bool $condition, string $exception): void {}
function takesUser(User $user): void {}
function takesAdmin(Admin $admin): void {}
"#;

/// `abort_if($user === null, 404)` returns only when the condition was
/// false, so the null is gone from there on.
#[test]
fn abort_if_proves_the_inverse_of_its_condition() {
    let backend = create_test_backend();
    let uri = "file:///abort_if_null.php";
    let content = format!(
        r#"<?php
{BAIL_SCAFFOLD}
function show(?User $user): void {{
    abort_if($user === null, 404);
    $user; // <-- here
}}
"#
    );

    let text = hover_marked(&backend, uri, &content);
    assert!(
        text.contains("$user = User"),
        "the call returned, so the condition was false, got: {text}"
    );
}

/// `abort_unless($user instanceof Admin, 403)` returns only when the
/// condition held, so the subject is the checked class afterwards.
#[test]
fn abort_unless_proves_its_condition() {
    let backend = create_test_backend();
    let uri = "file:///abort_unless_instanceof.php";
    let content = format!(
        r#"<?php
{BAIL_SCAFFOLD}
function show(User|Admin $user): void {{
    abort_unless($user instanceof Admin, 403);
    $user; // <-- here
}}
"#
    );

    let text = hover_marked(&backend, uri, &content);
    assert!(text.contains("Admin"), "expected Admin, got: {text}");
    assert!(
        !text.contains("User"),
        "the check rules the other member out, got: {text}"
    );
}

/// The narrowing has to reach the member lookups that follow, not just
/// hover: `grantPermission()` only exists on the proven class.
#[test]
fn a_bailing_helper_narrows_the_calls_that_follow_it() {
    let backend = create_test_backend();
    let uri = "file:///abort_unless_members.php";
    let content = format!(
        r#"<?php
{BAIL_SCAFFOLD}
function show(?User $user, User|Admin $account): void {{
    abort_if($user === null, 404);
    takesUser($user);
    abort_unless($account instanceof Admin, 403);
    takesAdmin($account);
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert!(
        errors.is_empty(),
        "both helpers proved what their arguments need, got: {errors:?}"
    );
}

/// `throw_if` / `throw_unless` bail out the same way `abort_if` /
/// `abort_unless` do, so they prove the same thing.
#[test]
fn throw_if_and_throw_unless_narrow_like_their_abort_counterparts() {
    let backend = create_test_backend();
    let uri = "file:///throw_if_unless.php";
    let content = format!(
        r#"<?php
{BAIL_SCAFFOLD}
function show(?User $user, User|Admin $account): void {{
    throw_if($user === null, \RuntimeException::class);
    takesUser($user);
    throw_unless($account instanceof Admin, \RuntimeException::class);
    takesAdmin($account);
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert!(
        errors.is_empty(),
        "the throwing helpers prove what their arguments need, got: {errors:?}"
    );
}

/// The condition is found by parameter name, so re-ordered named
/// arguments narrow the same as positional ones.
#[test]
fn a_named_condition_argument_narrows_wherever_it_sits() {
    let backend = create_test_backend();
    let uri = "file:///abort_if_named.php";
    let content = format!(
        r#"<?php
{BAIL_SCAFFOLD}
function show(?User $user): void {{
    abort_if(code: 404, boolean: $user === null);
    $user; // <-- here
}}
"#
    );

    let text = hover_marked(&backend, uri, &content);
    assert!(
        text.contains("$user = User"),
        "the named condition proves the same thing, got: {text}"
    );
}

/// A helper reached through a namespace is not the global one, so it
/// proves nothing about its argument.
#[test]
fn a_namespaced_lookalike_proves_nothing() {
    let backend = create_test_backend();
    let uri = "file:///abort_if_namespaced.php";
    let content = format!(
        r#"<?php
{BAIL_SCAFFOLD}
namespace Other {{
    function abort_if(bool $boolean, int $code): void {{}}
}}
namespace App {{
    function show(?\User $user): void {{
        \Other\abort_if($user === null, 404);
        $user; // <-- here
    }}
}}
"#
    );

    let text = hover_marked(&backend, uri, &content);
    assert!(
        text.contains("?User"),
        "a different function proves nothing, got: {text}"
    );
}

// ─── An identity comparison carries the comparand's proof ───────────────────

/// `$a === $b` holding means both sides carried the same value, so a
/// nullable subject compared identical to a value that cannot be null
/// holds no null in that branch.
#[test]
fn identity_against_a_non_null_operand_strips_null() {
    let backend = create_test_backend();
    let uri = "file:///identity_non_null.php";
    let content = r#"<?php
class Ctx {
    public function name(): ?string { return null; }
}
function f(Ctx $ctx, string $wanted): void {
    $name = $ctx->name();
    if ($name === $wanted) {
        $name; // <-- here
    }
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(
        text.contains("string") && !text.contains("?string") && !text.contains("null"),
        "the identity rules out the null, got: {text}"
    );
}

/// Operand order does not change what the identity proves.
#[test]
fn identity_narrows_with_the_subject_on_the_right() {
    let backend = create_test_backend();
    let uri = "file:///identity_reversed.php";
    let content = r#"<?php
class Ctx {
    public function name(): ?string { return null; }
}
function f(Ctx $ctx, string $wanted): void {
    $name = $ctx->name();
    if ($wanted === $name) {
        $name; // <-- here
    }
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(
        text.contains("string") && !text.contains("?string") && !text.contains("null"),
        "the identity rules out the null, got: {text}"
    );
}

/// `$a !== $b` returning false is the same proof, so the fall-through of
/// a `!==` guard clause narrows too.
#[test]
fn a_not_identical_guard_clause_strips_null_on_fall_through() {
    let backend = create_test_backend();
    let uri = "file:///identity_guard.php";
    let content = r#"<?php
class Ctx {
    public function name(): ?string { return null; }
}
function f(Ctx $ctx, string $wanted): void {
    $name = $ctx->name();
    if ($name !== $wanted) {
        return;
    }
    $name; // <-- here
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(
        text.contains("string") && !text.contains("?string") && !text.contains("null"),
        "the guard's fall-through proves the identity held, got: {text}"
    );
}

/// A comparand that is itself nullable proves nothing: both sides could
/// have been null.
#[test]
fn identity_against_a_nullable_operand_proves_nothing() {
    let backend = create_test_backend();
    let uri = "file:///identity_nullable_operand.php";
    let content = r#"<?php
class Ctx {
    public function name(): ?string { return null; }
    public function other(): ?string { return null; }
}
function f(Ctx $ctx): void {
    $name = $ctx->name();
    if ($name === $ctx->other()) {
        $name; // <-- here
    }
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(
        text.contains("?string"),
        "both sides could have been null, got: {text}"
    );
}

/// A loose comparison proves nothing: `null == 0` and `null == false`
/// are both true.
#[test]
fn a_loose_comparison_does_not_strip_null() {
    let backend = create_test_backend();
    let uri = "file:///loose_comparison.php";
    let content = r#"<?php
class Ctx {
    public function count(): ?int { return null; }
}
function f(Ctx $ctx, int $wanted): void {
    $count = $ctx->count();
    if ($count == $wanted) {
        $count; // <-- here
    }
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(
        text.contains("?int"),
        "`null == 0` holds, so the loose check proves nothing, got: {text}"
    );
}

// ─── A type guard's negative branch strips the member it checked ────────────

/// `is_float()` failing rules out `float`, so the else branch of the check
/// (and a reassignment merged back from the taken branch) leaves plain
/// `int` to flow into an array literal.
#[test]
fn is_float_negative_branch_strips_float_from_a_declared_union() {
    let backend = create_test_backend();
    let uri = "file:///is_float_else.php";
    let content = r#"<?php
function f(int $offsetValue, int $max): void {
    /** @var int|float $newAutoIndex */
    $newAutoIndex = $offsetValue + 1;
    if (is_float($newAutoIndex)) {
        $newAutoIndex = $max;
    }
    $indexes = [$newAutoIndex];
    $indexes; // <-- here
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(
        text.contains("array{int}") || text.contains("array{0: int}"),
        "both paths leave an int, got: {text}"
    );
}

/// The mirror case: `is_int()` failing leaves `float`.
#[test]
fn is_int_negative_branch_strips_int_from_a_declared_union() {
    let backend = create_test_backend();
    let uri = "file:///is_int_else.php";
    let content = r#"<?php
/** @param int|float $value */
function f($value): void {
    if (is_int($value)) {
        return;
    }
    $value; // <-- here
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(text.contains("float"), "expected float, got: {text}");
    assert!(!text.contains("int"), "the int is ruled out, got: {text}");
}

// ─── `instanceof` against a value holding the class name ────────────────────

const DYNAMIC_SCAFFOLD: &str = r#"
class Stmt {}
class Continue_ extends Stmt { public ?int $num = null; }
class Break_ extends Stmt { public ?int $num = null; }
"#;

/// `$x instanceof $class` resolves against whatever `$class` holds, so a
/// `class-string<T>` narrows the subject to `T`.
#[test]
fn instanceof_a_class_string_variable_narrows_the_subject() {
    let backend = create_test_backend();
    let uri = "file:///dynamic_instanceof.php";
    let content = format!(
        r#"<?php
{DYNAMIC_SCAFFOLD}
/**
 * @param class-string<Continue_> $stmtClass
 */
function f(Stmt $statement, string $stmtClass): void {{
    if ($statement instanceof $stmtClass) {{
        $statement; // <-- here
    }}
}}
"#
    );

    let text = hover_marked(&backend, uri, &content);
    assert!(
        text.contains("Continue_"),
        "expected Continue_, got: {text}"
    );
}

/// A union of `class-string`s narrows to the union of the classes they
/// name, and the guard-clause form proves the same thing.
#[test]
fn a_negated_dynamic_instanceof_guard_narrows_past_it() {
    let backend = create_test_backend();
    let uri = "file:///dynamic_instanceof_guard.php";
    let content = format!(
        r#"<?php
{DYNAMIC_SCAFFOLD}
/**
 * @param list<Stmt> $stmts
 * @param class-string<Continue_>|class-string<Break_> $stmtClass
 */
function f(array $stmts, string $stmtClass): void {{
    foreach ($stmts as $statement) {{
        if (!$statement instanceof $stmtClass) {{
            continue;
        }}
        $statement; // <-- here
    }}
}}
"#
    );

    let text = hover_marked(&backend, uri, &content);
    assert!(
        text.contains("Continue_") || text.contains("Break_"),
        "expected one of the checked classes, got: {text}"
    );
    assert!(
        !text.contains("$statement = Stmt\n"),
        "the check filtered the union, got: {text}"
    );
}

/// An object-typed right-hand side stands for its own class, which is
/// what `$a instanceof $b` checks at runtime.
#[test]
fn instanceof_an_object_valued_operand_narrows_the_subject() {
    let backend = create_test_backend();
    let uri = "file:///dynamic_instanceof_object.php";
    let content = format!(
        r#"<?php
{DYNAMIC_SCAFFOLD}
function f(Stmt $statement, Break_ $other): void {{
    if ($statement instanceof $other) {{
        $statement; // <-- here
    }}
}}
"#
    );

    let text = hover_marked(&backend, uri, &content);
    assert!(text.contains("Break_"), "expected Break_, got: {text}");
}

/// An unsubstituted `@template T` names no loadable class, so the check
/// proves nothing.  Narrowing to it would leave the subject unresolvable
/// and report every later member access on it.
#[test]
fn instanceof_an_unsubstituted_template_operand_leaves_the_subject_alone() {
    let backend = create_test_backend();
    let uri = "file:///dynamic_instanceof_template.php";
    let content = r#"<?php
class Node {
    public function name(): string { return 'n'; }
}
interface Finder {
    /**
     * @template T of Node
     * @param class-string<T> $targetType
     * @return T[]
     */
    public function findChildren($targetType): array;
}
class Artifact implements Finder {
    /** @return list<Node> */
    public function children(): array { return []; }

    public function findChildren($targetType): array
    {
        foreach ($this->children() as $node) {
            if ($node instanceof $targetType) {
                echo 'match';
            }
            $found = $node;
            $found; // <-- here
        }
        return [];
    }
}
"#;

    let text = hover_marked(&backend, uri, content);
    assert!(
        text.contains("Node"),
        "the subject keeps its declared type, got: {text}"
    );
}

/// A plain `string` names no class, so the check proves nothing and the
/// subject keeps its declared type rather than being narrowed to noise.
#[test]
fn instanceof_an_unspecific_string_operand_proves_nothing() {
    let backend = create_test_backend();
    let uri = "file:///dynamic_instanceof_plain.php";
    let content = format!(
        r#"<?php
{DYNAMIC_SCAFFOLD}
function f(Stmt $statement, string $stmtClass): void {{
    if ($statement instanceof $stmtClass) {{
        $statement; // <-- here
    }}
}}
"#
    );

    let text = hover_marked(&backend, uri, &content);
    assert!(text.contains("Stmt"), "expected Stmt, got: {text}");
}

// ─── An `elseif`'s own condition narrows its later operands ─────────────────

const ELSEIF_SCAFFOLD: &str = r#"
class Ty {}
class ShapeTy extends Ty {
    public function propName(): string { return 'x'; }
}
"#;

/// The right-hand operand of an `&&` sees what the left one proved,
/// whether the condition belongs to the leading `if` or to an `elseif`.
#[test]
fn an_elseif_condition_narrows_its_own_and_chain() {
    let backend = create_test_backend();
    let uri = "file:///elseif_and_chain.php";
    let content = format!(
        r#"<?php
{ELSEIF_SCAFFOLD}
function f(Ty $t, bool $flag): void {{
    if ($flag) {{
        echo 'flag';
    }} elseif ($t instanceof ShapeTy && $t->propName() !== '') {{
        $t; // <-- here
    }}
}}
"#
    );

    let text = hover_marked(&backend, uri, &content);
    assert!(text.contains("ShapeTy"), "expected ShapeTy, got: {text}");
}

/// The same for a property subject, which is the shape the check is
/// usually written on.
#[test]
fn an_elseif_condition_narrows_a_property_subject_for_its_later_operands() {
    let backend = create_test_backend();
    let uri = "file:///elseif_property.php";
    let content = format!(
        r#"<?php
{ELSEIF_SCAFFOLD}
class Holder {{
    private Ty $type;

    public function __construct(Ty $type) {{ $this->type = $type; }}

    public function f(bool $flag): void {{
        if ($flag) {{
            echo 'flag';
        }} elseif ($this->type instanceof ShapeTy && $this->type->propName() !== '') {{
            $narrowed = $this->type;
            $narrowed; // <-- here
        }}
    }}
}}
"#
    );

    let text = hover_marked(&backend, uri, &content);
    assert!(text.contains("ShapeTy"), "expected ShapeTy, got: {text}");
}

// ─── An array element addressed by a variable is one subject ───────────────

/// `$types[$i]` written twice is the same read, so a guard on the first
/// narrows the second — the same way a constant offset already did.
#[test]
fn instanceof_narrows_an_array_element_addressed_by_a_variable() {
    let backend = create_test_backend();
    let uri = "file:///array_variable_index.php";
    let content = format!(
        r#"<?php
{ELSEIF_SCAFFOLD}
/** @param list<Ty> $types */
function f(array $types): void {{
    for ($i = 0; $i < count($types); $i++) {{
        if ($types[$i] instanceof ShapeTy && $types[$i]->propName() !== '') {{
            $element = $types[$i];
            $element; // <-- here
        }}
    }}
}}
"#
    );

    let text = hover_marked(&backend, uri, &content);
    assert!(text.contains("ShapeTy"), "expected ShapeTy, got: {text}");
}

/// An offset computed from a variable (`$stmts[$count - 2]`) addresses one
/// element just as a bare variable index does, so the guard carries.
#[test]
fn instanceof_narrows_an_array_element_addressed_by_a_computed_index() {
    let backend = create_test_backend();
    let uri = "file:///array_computed_index.php";
    let content = format!(
        r#"<?php
{ELSEIF_SCAFFOLD}
/** @param list<Ty> $types */
function f(array $types, int $count): void {{
    if (!$types[$count - 2] instanceof ShapeTy) {{
        return;
    }}
    $element = $types[$count - 2];
    $element; // <-- here
}}
"#
    );

    let text = hover_marked(&backend, uri, &content);
    assert!(text.contains("ShapeTy"), "expected ShapeTy, got: {text}");
}

/// Writing to a variable the offset reads makes the element key stale, so
/// the guard stops describing it.
#[test]
fn writing_to_an_index_operand_drops_the_computed_element_narrowing() {
    let backend = create_test_backend();
    let uri = "file:///array_computed_index_write.php";
    let content = format!(
        r#"<?php
{ELSEIF_SCAFFOLD}
/** @param list<Ty> $types */
function f(array $types, int $count): void {{
    if (!$types[$count - 2] instanceof ShapeTy) {{
        return;
    }}
    $count = 0;
    $element = $types[$count - 2];
    $element; // <-- here
}}
"#
    );

    let text = hover_marked(&backend, uri, &content);
    assert!(
        !text.contains("ShapeTy"),
        "a moved offset proves nothing, got: {text}"
    );
}

/// A different index is a different subject, so the guard proves nothing
/// about it.
#[test]
fn a_guard_on_one_index_does_not_narrow_another() {
    let backend = create_test_backend();
    let uri = "file:///array_other_index.php";
    let content = format!(
        r#"<?php
{ELSEIF_SCAFFOLD}
/** @param list<Ty> $types */
function f(array $types, int $i, int $j): void {{
    if ($types[$i] instanceof ShapeTy) {{
        $other = $types[$j];
        $other; // <-- here
    }}
}}
"#
    );

    let text = hover_marked(&backend, uri, &content);
    assert!(
        !text.contains("ShapeTy"),
        "a different index proves nothing, got: {text}"
    );
}

// ─── A check no value can pass leaves no state behind ────────────────────────

const ACCUMULATOR_SCAFFOLD: &str = r#"
class Scope {
    public function mergeWith(?Scope $other): Scope { return $this; }
}
class BranchEnd {
    public function getScope(): Scope { return new Scope(); }
}
"#;

/// The loop-fold accumulator: seed on the run where the variable is still
/// `null`, merge on every run after it.  On the first pass the merge arm
/// cannot be entered at all — `$acc` is exactly `null` there — so the
/// unresolvable `null->mergeWith()` it would perform must not join back
/// and erase the seed the other arm produced.
#[test]
fn a_loop_fold_accumulator_keeps_the_type_its_seed_branch_established() {
    let backend = create_test_backend();
    let uri = "file:///accumulator_guard.php";
    let content = format!(
        r#"<?php
{ACCUMULATOR_SCAFFOLD}
/** @param BranchEnd[] $ends */
function f(array $ends): void {{
    $acc = null;
    foreach ($ends as $end) {{
        if ($acc === null) {{
            $acc = $end->getScope();
            continue;
        }}
        $acc = $acc->mergeWith($end->getScope());
    }}
    $acc; // <-- here
}}
"#
    );

    let text = hover_marked(&backend, uri, &content);
    assert!(text.contains("Scope"), "expected Scope, got: {text}");
}

/// The same fold written as an `if`/`else` rather than a guard clause.
#[test]
fn a_loop_fold_accumulator_written_as_if_else_keeps_its_seed_type() {
    let backend = create_test_backend();
    let uri = "file:///accumulator_if_else.php";
    let content = format!(
        r#"<?php
{ACCUMULATOR_SCAFFOLD}
/** @param BranchEnd[] $ends */
function f(array $ends): void {{
    $acc = null;
    foreach ($ends as $end) {{
        if ($acc === null) {{
            $acc = $end->getScope();
        }} else {{
            $acc = $acc->mergeWith($end->getScope());
        }}
    }}
    $acc; // <-- here
}}
"#
    );

    let text = hover_marked(&backend, uri, &content);
    assert!(text.contains("Scope"), "expected Scope, got: {text}");
}

/// And as a ternary, where the dead arm is pruned by the expression
/// resolver rather than by the statement walker.
#[test]
fn a_ternary_fold_accumulator_drops_the_arm_its_condition_rules_out() {
    let backend = create_test_backend();
    let uri = "file:///accumulator_ternary.php";
    let content = format!(
        r#"<?php
{ACCUMULATOR_SCAFFOLD}
/** @param BranchEnd[] $ends */
function f(array $ends): void {{
    $acc = null;
    foreach ($ends as $end) {{
        $acc = $acc === null ? $end->getScope() : $acc->mergeWith($end->getScope());
    }}
    $acc; // <-- here
}}
"#
    );

    let text = hover_marked(&backend, uri, &content);
    assert!(text.contains("Scope"), "expected Scope, got: {text}");
}

/// The pruning is a statement about the *path*, not about the variable: a
/// guard whose subject really can be non-null still leaves the rest of the
/// body reachable.
#[test]
fn a_guard_that_rules_out_null_leaves_the_rest_of_the_body_reachable() {
    let backend = create_test_backend();
    let uri = "file:///accumulator_live_guard.php";
    let content = format!(
        r#"<?php
{ACCUMULATOR_SCAFFOLD}
function f(?Scope $acc, BranchEnd $end): void {{
    if ($acc === null) {{
        return;
    }}
    $acc = $acc->mergeWith($end->getScope());
    $acc; // <-- here
}}
"#
    );

    let text = hover_marked(&backend, uri, &content);
    assert!(text.contains("Scope"), "expected Scope, got: {text}");
}

// ─── get_class() identity narrows whatever instanceof would ─────────────────

/// A global function is as often written `\get_class(…)` as `get_class(…)`,
/// and the two spellings name the same function.
#[test]
fn a_fully_qualified_get_class_narrows_too() {
    let backend = create_test_backend();
    let uri = "file:///get_class_fqn.php";
    let content = r#"<?php
namespace App;

class Base {}
class Sub extends Base {}

function f(Base $x): void {
    if (\get_class($x) === Sub::class) {
        $x; // <-- here
    }
}
"#;

    let hover = hover_marked(&backend, uri, content);
    assert!(
        hover.contains("Sub"),
        "a leading backslash does not make it a different function, got: {hover}"
    );
}

// ─── `instanceof self` inside a trait ───────────────────────────────────────

/// A trait is never instantiated, so `self` inside one of its methods is
/// whichever class used it. Narrowing to the trait would leave only the
/// members the trait happens to declare itself, and a trait need not
/// declare what its own methods reach for: here `$value` is a private
/// property of each using class.
#[test]
fn instanceof_self_in_a_trait_narrows_to_the_classes_that_use_it() {
    let backend = create_test_backend();
    let uri = "file:///trait_instanceof_self.php";
    let content = r#"<?php
namespace App;

interface ValueType {}

trait ScalarValueTrait
{
    public function equals(ValueType $other): bool
    {
        if ($other instanceof self) {
            $other; // <-- here
            return $this->value === $other->value;
        }
        return false;
    }
}

class IntValue implements ValueType
{
    use ScalarValueTrait;
    public function __construct(private int $value) {}
}

class StringValue implements ValueType
{
    use ScalarValueTrait;
    public function __construct(private string $value) {}
}
"#;

    let hover = hover_marked(&backend, uri, content);
    assert!(
        hover.contains("IntValue") && hover.contains("StringValue"),
        "the branch proves `$other` is one of the using classes, got: {hover}"
    );
    assert!(
        !hover.contains("ScalarValueTrait"),
        "the trait itself is not a type any value has, got: {hover}"
    );
}

/// With no class in the project using the trait there is nothing to
/// answer with, so the trait itself stands in as it did before — a
/// partial answer would rule out members some unread user declares.
#[test]
fn instanceof_self_in_an_unused_trait_keeps_the_trait() {
    let backend = create_test_backend();
    let uri = "file:///trait_instanceof_self_unused.php";
    let content = r#"<?php
namespace App;

interface ValueType {}

trait LonelyTrait
{
    public function equals(ValueType $other): bool
    {
        if ($other instanceof self) {
            $other; // <-- here
            return true;
        }
        return false;
    }
}
"#;

    let hover = hover_marked(&backend, uri, content);
    assert!(
        hover.contains("LonelyTrait"),
        "with no using class the trait is still the best answer, got: {hover}"
    );
}

// ─── The proof reaches a test on the variable the branch filled ─────────────

const BRANCH_SCAFFOLD: &str = r#"
class Expr {}
class Variable extends Expr {
    public string $name = '';
}
class Holder {
    public Expr $value;
}
class Marker {}
function acceptVariable(Variable $v): void {}
"#;

/// The `!== null` guard names the variable the branch filled, not the
/// subject the branch narrowed — but reaching it proves the branch ran,
/// so the narrowing holds again.
#[test]
fn a_variable_filled_under_a_guard_stands_for_that_guard() {
    let backend = create_test_backend();
    let uri = "file:///branch_proof_variable.php";
    let content = format!(
        r#"<?php
{BRANCH_SCAFFOLD}
function process(Expr $expr): void {{
    $marker = null;
    if ($expr instanceof Variable) {{
        $marker = new Marker();
    }}
    echo 'gap';
    if ($marker !== null) {{
        acceptVariable($expr);
    }}
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert!(
        errors.is_empty(),
        "reaching the `!== null` guard proves the branch ran, got: {errors:?}"
    );
}

/// The same for a subject reached through a property path, which the
/// implicit else never records a narrowing for at all.
#[test]
fn a_variable_filled_under_a_guard_stands_for_a_property_path_proof() {
    let backend = create_test_backend();
    let uri = "file:///branch_proof_property.php";
    let content = format!(
        r#"<?php
{BRANCH_SCAFFOLD}
function process(Holder $holder): void {{
    $marker = null;
    if ($holder->value instanceof Variable && is_string($holder->value->name)) {{
        $marker = new Marker();
    }}
    echo 'gap';
    if ($marker !== null) {{
        acceptVariable($holder->value);
    }}
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert!(
        errors.is_empty(),
        "the property path the branch narrowed is narrowed again past the \
         guard, got: {errors:?}"
    );
}

/// A guard closer to the read has already proven more, and the recorded
/// branch proof must not widen it back.
#[test]
fn a_branch_proof_never_widens_a_closer_guard() {
    let backend = create_test_backend();
    let uri = "file:///branch_proof_no_widening.php";
    let content = format!(
        r#"<?php
{BRANCH_SCAFFOLD}
function process(Holder $holder, Expr $other): void {{
    $marker = null;
    if ($other instanceof Variable) {{
        $marker = new Marker();
    }}
    if ($marker !== null && $holder->value instanceof Variable) {{
        acceptVariable($holder->value);
    }}
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert!(
        errors.is_empty(),
        "the `&&` operand proves more than the branch did, got: {errors:?}"
    );
}

// ─── `count()` and element writes prove an array has entries ────────────────

/// `count($xs) > 0` is the ordinary way to ask whether an array has
/// entries, so the branch it guards has to carry that proof — which is
/// what a `foreach` inside it reads to know its body runs.
#[test]
fn a_positive_count_proves_the_array_has_entries() {
    let backend = create_test_backend();
    let uri = "file:///count_positive.php";
    let content = r#"<?php
/** @param string[] $xs */
function probe(array $xs): void {
    if (count($xs) > 0) {
        echo $xs; // <-- here
    }
}
"#;
    assert!(
        hover_marked(&backend, uri, content).contains("$xs = non-empty-array<string>"),
        "got: {}",
        hover_marked(&backend, uri, content)
    );
}

/// The same proof read off the other side of the comparison, and off the
/// fall-through of a guard clause that ruled the empty case out.
#[test]
fn a_zero_count_guard_leaves_the_array_non_empty_below_it() {
    let backend = create_test_backend();
    let uri = "file:///count_zero_guard.php";
    let content = r#"<?php
/** @param string[] $xs */
function probe(array $xs): void {
    if (count($xs) === 0) {
        throw new RuntimeException('empty');
    }
    echo $xs; // <-- here
}
"#;
    assert!(
        hover_marked(&backend, uri, content).contains("$xs = non-empty-array<string>"),
        "got: {}",
        hover_marked(&backend, uri, content)
    );

    let uri = "file:///count_zero_flipped.php";
    let content = r#"<?php
/** @param string[] $xs */
function probe(array $xs): void {
    if (0 < count($xs)) {
        echo $xs; // <-- here
    }
}
"#;
    assert!(
        hover_marked(&backend, uri, content).contains("$xs = non-empty-array<string>"),
        "got: {}",
        hover_marked(&backend, uri, content)
    );
}

/// A `count()` check on an entry of a union reads the entry off every
/// member of the union. Taking it from the shape member alone left
/// `$z['a']` as `array{}`, so ruling the empty array out left `never`.
#[test]
fn a_count_guard_on_an_entry_of_a_union_reads_every_member() {
    let backend = create_test_backend();
    let uri = "file:///count_union_entry.php";
    let content = r#"<?php
/** @param array{a: array{}}|non-empty-array<string, non-empty-list<string>> $z */
function probe(array $z): void {
    if (count($z['a']) === 0) {
        return;
    }
    $first = $z['a'];
    echo $first; // <-- here
}
"#;
    let hover = hover_marked(&backend, uri, content);
    assert!(
        hover.contains("$first = non-empty-list<string>"),
        "got: {hover}"
    );
}

/// Spreading an array a loop filled through a dynamic key, once `count()`
/// checks have ruled its empty entries out, passes the values the loop put
/// there, so the call returns what it declares. Iterating the grouped
/// arrays hands the checks one union to read the entries from.
#[test]
fn a_spread_of_an_array_filled_through_a_dynamic_key_is_not_never() {
    let backend = create_test_backend();
    let uri = "file:///count_spread_dynamic_key.php";
    let content = r#"<?php
class Type {
    public function equals(Type $other): bool { return true; }
    public static function union(Type ...$types): Type { return $types[0]; }
}
class ConstantType extends Type {}
/** @return Type[] */
function flatten(Type $t): array { return [$t]; }
function probe(Type $a, Type $b): void {
    $constants = ['a' => [], 'b' => []];
    $others = ['a' => [], 'b' => []];
    foreach (['a' => flatten($a), 'b' => flatten($b)] as $key => $types) {
        foreach ($types as $type) {
            if ($type instanceof ConstantType) {
                $constants[$key][] = $type;
            }
        }
    }
    foreach ([$constants, $others] as $grouped) {
        if (count($grouped['a']) === 0) {
            continue;
        } elseif (count($grouped['b']) === 0) {
            continue;
        }
        $aTypes = Type::union(...$grouped['a']);
        $aTypes->equals(Type::union(...$grouped['b']));
    }
}
"#;
    let errors = slow_diagnostic_messages(&backend, uri, content, "scalar_member_access");
    assert!(errors.is_empty(), "got: {errors:?}");
}

/// A bound `count()` cannot fall below says nothing: `count($xs) < 5` is
/// true of the empty array too.
#[test]
fn a_count_bound_that_proves_nothing_leaves_the_array_alone() {
    let backend = create_test_backend();
    let uri = "file:///count_weak_bound.php";
    let content = r#"<?php
/** @param string[] $xs */
function probe(array $xs): void {
    if (count($xs) < 5) {
        echo $xs; // <-- here
    }
}
"#;
    assert!(
        hover_marked(&backend, uri, content).contains("$xs = array<string>"),
        "got: {}",
        hover_marked(&backend, uri, content)
    );
}

/// A loop the caller proved runs cannot leave the `null` a sentinel was
/// seeded with: every iteration assigns it, and there is at least one.
#[test]
fn a_loop_over_a_counted_array_clears_the_null_sentinel() {
    let backend = create_test_backend();
    let uri = "file:///counted_loop_sentinel.php";
    let content = r#"<?php
class Pen {}
/** @param string[] $xs */
function probe(array $xs): void {
    $last = null;
    if (count($xs) > 0) {
        foreach ($xs as $x) {
            $last = new Pen();
        }
        echo $last; // <-- here
    }
}
"#;
    assert!(
        hover_marked(&backend, uri, content).contains("$last = Pen"),
        "got: {}",
        hover_marked(&backend, uri, content)
    );
}

/// An element write puts an entry there, so the array it wrote into has
/// one — and a `foreach` over it afterwards runs.
#[test]
fn an_element_write_proves_the_array_has_entries() {
    let backend = create_test_backend();
    let uri = "file:///write_non_empty.php";
    let content = r#"<?php
class Pen {}
function probe(string $key): void {
    $items = [];
    $items[] = $key;
    $last = null;
    foreach ($items as $item) {
        $last = new Pen();
    }
    echo $last; // <-- here
}
"#;
    assert!(
        hover_marked(&backend, uri, content).contains("$last = Pen"),
        "got: {}",
        hover_marked(&backend, uri, content)
    );
}

/// A write on only one path gives the promise back at the join, so the
/// sentinel survives a loop over what it produced.
#[test]
fn a_conditional_element_write_leaves_the_array_possibly_empty() {
    let backend = create_test_backend();
    let uri = "file:///conditional_write_empty.php";
    let content = r#"<?php
class Pen {}
function probe(string $key, bool $flag): void {
    $items = [];
    if ($flag) {
        $items[] = $key;
    }
    $last = null;
    foreach ($items as $item) {
        $last = new Pen();
    }
    echo $last; // <-- here
}
"#;
    assert!(
        hover_marked(&backend, uri, content).contains("$last = null|Pen"),
        "got: {}",
        hover_marked(&backend, uri, content)
    );
}

// ─── A disjunction inside a condition keeps each leg's own proof ────────────

const DISJUNCTION_SCAFFOLD: &str = r#"
class Expr {}
class Variable extends Expr {
    /** @var string|Expr */
    public $name;
}
class ForeachNode {
    public Expr $valueVar;
    public ?Expr $keyVar = null;
}
function acceptString(string $s): void {}
"#;

/// Entering the branch proves the whole disjunction, so a check further
/// down that rules out the `=== null` leg leaves the other one, and with
/// it the `is_string` the other leg carried.
#[test]
fn ruling_out_one_leg_of_a_guard_leaves_the_other_legs_proof() {
    let backend = create_test_backend();
    let uri = "file:///disjunction_leg.php";
    let content = format!(
        r#"<?php
{DISJUNCTION_SCAFFOLD}
function process(ForeachNode $stmt): void {{
    if (
        ($stmt->valueVar instanceof Variable && is_string($stmt->valueVar->name))
        && ($stmt->keyVar === null || ($stmt->keyVar instanceof Variable && is_string($stmt->keyVar->name)))
    ) {{
        if ($stmt->keyVar instanceof Variable) {{
            acceptString($stmt->keyVar->name);
        }}
    }}
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert!(
        errors.is_empty(),
        "the surviving leg proves the name is a string, got: {errors:?}"
    );
}

/// The same read through the ternary the source actually writes it with.
#[test]
fn a_ternary_reads_back_what_the_surviving_leg_proved() {
    let backend = create_test_backend();
    let uri = "file:///disjunction_ternary.php";
    let content = format!(
        r#"<?php
{DISJUNCTION_SCAFFOLD}
function process(ForeachNode $stmt): void {{
    if (
        ($stmt->valueVar instanceof Variable && is_string($stmt->valueVar->name))
        && ($stmt->keyVar === null || ($stmt->keyVar instanceof Variable && is_string($stmt->keyVar->name)))
    ) {{
        $keyVarName = $stmt->keyVar instanceof Variable ? $stmt->keyVar->name : null;
        acceptString($keyVarName ?? '');
    }}
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert!(
        errors.is_empty(),
        "the ternary's own check picks the leg that proved a string, got: {errors:?}"
    );
}

/// A leg proves nothing on its own: with no check to rule the other leg
/// out, the read still sees everything the disjunction allows. The
/// `is_string` one leg carries must not escape it, and neither must the
/// member path only that leg could read at all.
#[test]
fn a_disjunction_alone_proves_only_the_union_of_its_legs() {
    let backend = create_test_backend();
    let uri = "file:///disjunction_union.php";
    let content = format!(
        r#"<?php
{DISJUNCTION_SCAFFOLD}
function process(ForeachNode $stmt): void {{
    if (
        ($stmt->valueVar instanceof Variable && is_string($stmt->valueVar->name))
        && ($stmt->keyVar === null || ($stmt->keyVar instanceof Variable && is_string($stmt->keyVar->name)))
    ) {{
        acceptString($stmt->keyVar->name);
    }}
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert_eq!(
        errors.len(),
        1,
        "the null leg is still live, so the read is unproven, got: {errors:?}"
    );
}

// ─── Re-testing a condition re-applies what it proved ───────────────────────

const RETEST_SCAFFOLD: &str = r#"
class Acceptor {}
class Reflection {}
function selectAcceptor(array $args): Acceptor { return new Acceptor(); }
function acceptAcceptor(Acceptor $a): void {}
"#;

/// The second `count($args) > 0` re-establishes exactly what the first
/// one did, and the branch it guarded is the only thing that filled
/// `$acceptor` — so reaching the second test proves the fill happened.
#[test]
fn re_testing_a_count_guard_re_applies_what_the_branch_filled() {
    let backend = create_test_backend();
    let uri = "file:///retest_count.php";
    let content = format!(
        r#"<?php
{RETEST_SCAFFOLD}
function process(array $args): void {{
    $acceptor = null;
    if (count($args) > 0) {{
        $acceptor = selectAcceptor($args);
    }}
    echo 'gap';
    if (count($args) > 0) {{
        acceptAcceptor($acceptor);
    }}
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert!(
        errors.is_empty(),
        "re-testing the guard proves the branch ran, got: {errors:?}"
    );
}

const RETEST_CALL_SCAFFOLD: &str = r#"
class Node {}
class Identifier {
    public function isClass(): bool { return true; }
    public function isFunction(): bool { return true; }
}
function acceptNode(Node $node): void {}
"#;

/// The second `$identifier->isClass()` re-selects the branch the first one
/// guarded, so `$files` is the non-empty literal again and the `foreach`
/// over it provably runs — leaving `$node` a `Node`, not `Node|null`.
#[test]
fn re_testing_a_call_re_applies_what_the_branch_filled() {
    let backend = create_test_backend();
    let uri = "file:///retest_call.php";
    let content = format!(
        r#"<?php
{RETEST_CALL_SCAFFOLD}
class Locator {{
    /** @return list<string> */
    private function findFilesByFunction(): array {{ return []; }}
    private function fetch(string $file): Node {{ return new Node(); }}

    public function locate(Identifier $identifier): void {{
        if ($identifier->isClass()) {{
            $files = ['a.php'];
        }} elseif ($identifier->isFunction()) {{
            $files = $this->findFilesByFunction();
        }} else {{
            return;
        }}

        if ($identifier->isClass()) {{
            $node = null;
            foreach ($files as $file) {{
                $node = $this->fetch($file);
            }}
            acceptNode($node);
        }}
    }}
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert!(
        errors.is_empty(),
        "re-testing the call proves the literal branch ran, got: {errors:?}"
    );
}

/// A property path is tested exactly as a call is, so re-reading it
/// re-selects the branch it guarded.
#[test]
fn re_testing_a_property_path_re_applies_what_the_branch_filled() {
    let backend = create_test_backend();
    let uri = "file:///retest_property.php";
    let content = format!(
        r#"<?php
{RETEST_CALL_SCAFFOLD}
class Row {{
    public bool $active = true;
}}
function makeNode(): Node {{ return new Node(); }}
function process(Row $row): void {{
    $node = null;
    if ($row->active) {{
        $node = makeNode();
    }}
    echo 'gap';
    if ($row->active) {{
        acceptNode($node);
    }}
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert!(
        errors.is_empty(),
        "re-testing the path proves the branch ran, got: {errors:?}"
    );
}

/// Writing to the receiver between the two tests makes the second one a
/// question about a different object, so it recovers nothing.
#[test]
fn a_write_to_the_receiver_breaks_a_re_tested_call() {
    let backend = create_test_backend();
    let uri = "file:///retest_call_rewritten.php";
    let content = format!(
        r#"<?php
{RETEST_CALL_SCAFFOLD}
function makeNode(): Node {{ return new Node(); }}
function process(Identifier $identifier, Identifier $other): void {{
    $node = null;
    if ($identifier->isClass()) {{
        $node = makeNode();
    }}
    $identifier = $other;
    if ($identifier->isClass()) {{
        acceptNode($node);
    }}
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert_eq!(
        errors.len(),
        1,
        "the second test asks about a different object, got: {errors:?}"
    );
}

/// A different condition proves nothing about the branch that filled the
/// variable, so the sentinel is still live.
#[test]
fn an_unrelated_guard_does_not_re_apply_the_branchs_proof() {
    let backend = create_test_backend();
    let uri = "file:///retest_unrelated.php";
    let content = format!(
        r#"<?php
{RETEST_SCAFFOLD}
function process(array $args, bool $flag): void {{
    $acceptor = null;
    if (count($args) > 0) {{
        $acceptor = selectAcceptor($args);
    }}
    echo 'gap';
    if ($flag) {{
        acceptAcceptor($acceptor);
    }}
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert_eq!(
        errors.len(),
        1,
        "nothing rules the sentinel out here, got: {errors:?}"
    );
}

/// A bound further out than "has entries" splits nothing: falling past
/// `count($x) > 1` leaves one entry exactly as possible as none, so the
/// fall-through must not be read as an empty array.
#[test]
fn a_count_bound_above_one_proves_nothing_on_the_way_past() {
    let backend = create_test_backend();
    let uri = "file:///count_bound_two.php";
    let content = r#"<?php
function acceptString(string $s): void {}
/** @param string[] $names */
function process(array $names): void {
    if (count($names) > 1) {
        return;
    }
    if ($names === []) {
        return;
    }
    acceptString($names[0]);
}
"#;

    let errors = argument_type_errors(&backend, uri, content);
    assert!(
        errors.is_empty(),
        "one entry survives `count($names) > 1`, got: {errors:?}"
    );
}

/// An `elseif` branch inherits an `is_float()` guard's negative narrowing
/// from the preceding `if`, so a declared `int|float` subject reads as
/// plain `int` inside it, not the pre-guard union.
#[test]
fn is_float_negative_narrowing_carries_into_a_trailing_elseif() {
    let backend = create_test_backend();
    let uri = "file:///repro_elseif.php";
    let content = r#"<?php
class C {
    /** @var array<int, int> */
    private array $nextAutoIndexes = [];
    function f(int $offsetValue, bool $optional): void {
        /** @var int|float $newAutoIndex */
        $newAutoIndex = $offsetValue + 1;
        if (is_float($newAutoIndex)) {
            $newAutoIndex = (int) $newAutoIndex;
        } elseif (!$optional) {
            $this->nextAutoIndexes = [$newAutoIndex];
            $newAutoIndex; // <-- here
        }
    }
}
"#;
    let text = hover_marked(&backend, uri, content);
    assert_eq!(text, "```php\n<?php\n$newAutoIndex = int\n```");
}

/// An `int|float` subject computed through a swap-guarded, `min()`-merged
/// branch and then an `is_float()` guard survives as plain `int|null`,
/// not a union with `int` or `float` duplicated.
///
/// Two independent gaps produced the duplication: `int` widens into
/// `float` for compatibility checks (PHP's silent int→float coercion),
/// which let scalar-refinement absorption collapse `int|float` down to
/// bare `float`; and a ternary/`if`-without-`else` branch merge only
/// deduplicated entries by exact equality, so an entry that was merely a
/// *subset* of a sibling (a bare `float` beside a `Benevolent(int|float)`
/// division result) survived as a separate, undeduplicated alternative.
#[test]
fn int_float_subject_survives_a_swap_and_guard_chain_without_duplicating() {
    let backend = create_test_backend();
    let uri = "file:///repro_swap.php";
    let content = r#"<?php
function f(?int $rangeMin, ?int $rangeMax, int $c, bool $isConst): void {
    if ($isConst) {
        $min = $rangeMin !== null ? $rangeMin / $c : null;
    } else {
        $rangeMinSign = ($rangeMin ?? -INF) <=> 0;
        $rangeMaxSign = ($rangeMax ?? INF) <=> 0;

        $min1 = $c !== 0 ? $rangeMin / $c : $rangeMinSign * -0.1;
        $max1 = $c !== 0 ? $rangeMax / $c : $rangeMaxSign * -0.1;

        $min = min($min1, $max1);
    }

    if (is_float($min)) {
        $min = (int) ceil($min);
    }

    $min; // <-- here
}
"#;
    let text = hover_marked(&backend, uri, content);
    assert_eq!(text, "```php\n<?php\n$min = int|null\n```");
}

// ─── An `elseif` lookup table can be read either way round ─────────────────

/// How many arms [`elseif_table_fixture`] writes: enough that each column
/// collects more proofs than a short chain does.
const TABLE_ARMS: usize = 20;

/// A lookup table written as an `elseif` chain, with `{test}` asked past it
/// and `{subject}` hovered inside the test.
fn elseif_table_fixture(test: &str, subject: &str) -> String {
    let mut arms = String::new();
    for i in 0..TABLE_ARMS {
        let keyword = if i == 0 { "if" } else { "} elseif" };
        arms.push_str(&format!(
            "    {keyword} ($code === 'C{i}') {{\n        $name = 'N{i}';\n"
        ));
    }
    format!(
        r#"<?php
function f(string $code): void {{
{arms}    }} else {{
        $name = 'Unknown';
    }}
    if ({test}) {{
        {subject}; // <-- here
    }}
}}
"#
    )
}

/// One arm's value proves that arm's condition held.
#[test]
fn an_elseif_arms_value_proves_its_condition() {
    let backend = create_test_backend();
    let uri = "file:///elseif_table_one_arm.php";
    let content = elseif_table_fixture("$name === 'N17'", "$code");
    let text = hover_marked(&backend, uri, &content);
    assert_eq!(text, "```php\n<?php\n$code = 'C17'\n```");
}

/// Ruling out what the `else` assigned proves one of the conditions held,
/// whichever it was.
#[test]
fn ruling_out_the_else_value_proves_one_of_the_conditions() {
    let backend = create_test_backend();
    let uri = "file:///elseif_table_not_else.php";
    let content = elseif_table_fixture("$name !== 'Unknown'", "$code");
    let codes: Vec<String> = (0..TABLE_ARMS).map(|i| format!("'C{i}'")).collect();
    let text = hover_marked(&backend, uri, &content);
    assert_eq!(
        text,
        format!("```php\n<?php\n$code = {}\n```", codes.join("|"))
    );
}

/// A code no arm compared with can only have reached the `else`.
#[test]
fn a_value_no_elseif_arm_tested_for_reaches_the_else() {
    let backend = create_test_backend();
    let uri = "file:///elseif_table_other.php";
    let content = elseif_table_fixture("$code === 'other'", "$name");
    let text = hover_marked(&backend, uri, &content);
    assert_eq!(text, "```php\n<?php\n$name = 'Unknown'\n```");
}

/// Testing for the `else` arm's value recovers what the `else` knew and
/// nothing an arm proved.
#[test]
fn the_else_value_of_an_elseif_chain_recovers_only_the_else() {
    let backend = create_test_backend();
    let uri = "file:///elseif_chain_else_value.php";
    let content = r#"<?php
class Node {}
class A extends Node {}
class B extends Node {}
class C extends Node {}
function f(Node $node): void {
    if ($node instanceof A) {
        $kind = 'a';
    } elseif ($node instanceof B) {
        $kind = 'b';
    } elseif ($node instanceof C) {
        $kind = 'c';
    } else {
        $kind = null;
    }
    if ($kind === null) {
        $node; // <-- here
    }
}
"#;
    let text = hover_marked(&backend, uri, content);
    assert_eq!(text, "```php\n<?php\n$node = Node\n```");
}

// ─── What the branch a truthy test skips is left with ──────────────────────

/// The branch a truthy test skips knows the flag was `false`, exactly as
/// the branch it enters knows the flag was `true`. Leaving it `bool` makes
/// the check unfalsifiable: every proof keyed against the flag is one the
/// two paths agree about, so nothing below can tell them apart.
#[test]
fn the_else_branch_of_a_boolean_test_leaves_false() {
    let backend = create_test_backend();
    let uri = "file:///bool_else.php";
    let content = r#"<?php
function f(bool $isI): void {
    if ($isI) {
        return;
    }
    $isI; // <-- here
}
"#;
    let text = hover_marked(&backend, uri, content);
    assert_eq!(text, "```php\n<?php\n$isI = false\n```");
}

/// Each member keeps its own falsy values: the boolean half is `false`,
/// and a falsy `string` is one of the two strings PHP treats as false.
#[test]
fn a_falsy_branch_keeps_each_members_falsy_values() {
    let backend = create_test_backend();
    let uri = "file:///bool_union_else.php";
    let content = r#"<?php
/** @param bool|string $v */
function f($v): void {
    if ($v) {
        return;
    }
    $v; // <-- here
}
"#;
    let text = hover_marked(&backend, uri, content);
    assert_eq!(text, "```php\n<?php\n$v = false|''|'0'\n```");
}

/// A `while` runs until its subject is falsy, so a boolean loop condition
/// leaves `false` behind it.
#[test]
fn a_boolean_while_condition_leaves_false_below_the_loop() {
    let backend = create_test_backend();
    let uri = "file:///bool_while.php";
    let content = r#"<?php
function f(bool $more): void {
    while ($more) {
        $more = (bool) rand(0, 1);
    }
    $more; // <-- here
}
"#;
    let text = hover_marked(&backend, uri, content);
    assert_eq!(text, "```php\n<?php\n$more = false\n```");
}

/// What the flag's two halves buy: the branch it guards fills `$a`, and
/// re-testing the flag below the join is testing whether that branch ran.
/// Without a `false` on the path that skipped it the two paths look alike,
/// the join records nothing, and `$a` stays nullable where the source
/// proved it is not.
#[test]
fn re_testing_a_boolean_flag_recovers_what_its_branch_filled() {
    let backend = create_test_backend();
    let uri = "file:///bool_flag_proof.php";
    let content = r#"<?php
class A {}
function makeA(): A { return new A(); }
function f(bool $isI): void {
    $a = null;
    if ($isI) {
        $a = makeA();
    }
    if ($isI) {
        $a; // <-- here
    }
}
"#;
    let text = hover_marked(&backend, uri, content);
    assert_eq!(text, "```php\n<?php\n$a = A\n```");
}

/// The flag has to be the same one. A branch guarded by a *different*
/// boolean says nothing about what this one's branch wrote, however alike
/// the two reads look.
#[test]
fn a_different_boolean_flag_recovers_nothing() {
    let backend = create_test_backend();
    let uri = "file:///bool_flag_other.php";
    let content = r#"<?php
class A {}
function makeA(): A { return new A(); }
function f(bool $isI, bool $isJ): void {
    $a = null;
    if ($isI) {
        $a = makeA();
    }
    if ($isJ) {
        $a; // <-- here
    }
}
"#;
    let text = hover_marked(&backend, uri, content);
    assert_eq!(text, "```php\n<?php\n$a = null|A\n```");
}

/// A nullable boolean keeps both halves of what a falsy test leaves: the
/// `null` the declaration allows and the `false` the flag can be.
#[test]
fn a_nullable_boolean_keeps_both_falsy_halves() {
    let backend = create_test_backend();
    let uri = "file:///nullable_bool_else.php";
    let content = r#"<?php
function f(?bool $v): void {
    if ($v) {
        return;
    }
    $v; // <-- here
}
"#;
    let text = hover_marked(&backend, uri, content);
    assert_eq!(text, "```php\n<?php\n$v = false|null\n```");
}

/// An object is truthy whatever it holds, so it is the one member a falsy
/// branch can drop outright.
#[test]
fn a_falsy_branch_drops_the_members_that_are_always_truthy() {
    let backend = create_test_backend();
    let uri = "file:///object_union_else.php";
    let content = r#"<?php
class Pen {}
/** @param Pen|string $v */
function f($v): void {
    if ($v) {
        return;
    }
    $v; // <-- here
}
"#;
    let text = hover_marked(&backend, uri, content);
    assert_eq!(text, "```php\n<?php\n$v = ''|'0'\n```");
}

// ─── Ruling one leg of a disjunction out leaves the other ──────────────────

const FLAG_PAIR_SCAFFOLD: &str = r#"
class Ty {}
class ConstantArrayType extends Ty {}
function takesConstant(ConstantArrayType $c): void {}
"#;

/// Past `if (!$isI && !$isJ) { return; }` at least one of the two flags
/// held, so the arm that knows `$isI` is `false` knows `$isJ` is not —
/// and with it everything the check `$isJ` stands for proved. The path
/// that proved `$isJ` left `$isI` exactly as it found it, so recognising
/// it by its own value is not available: what identifies it is the value
/// it rules *out*.
#[test]
fn ruling_out_one_flag_of_a_guard_leaves_what_the_other_proved() {
    let backend = create_test_backend();
    let uri = "file:///disjunction_guard.php";
    let content = format!(
        r#"<?php
{FLAG_PAIR_SCAFFOLD}
function f(Ty $t1, Ty $t2): void {{
    $isI = $t1 instanceof ConstantArrayType;
    $isJ = $t2 instanceof ConstantArrayType;
    if (!$isI && !$isJ) {{
        return;
    }}
    takesConstant($isI ? $t1 : $t2);
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert!(
        errors.is_empty(),
        "the else arm ran because $isJ held, got: {errors:?}"
    );
}

/// The same proof read through an `if`/`else` rather than a ternary.
#[test]
fn ruling_out_one_flag_narrows_an_else_body() {
    let backend = create_test_backend();
    let uri = "file:///disjunction_guard_else.php";
    let content = format!(
        r#"<?php
{FLAG_PAIR_SCAFFOLD}
function f(Ty $t1, Ty $t2): void {{
    $isI = $t1 instanceof ConstantArrayType;
    $isJ = $t2 instanceof ConstantArrayType;
    if (!$isI && !$isJ) {{
        return;
    }}
    if ($isI) {{
        takesConstant($t1);
    }} else {{
        takesConstant($t2);
    }}
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert!(
        errors.is_empty(),
        "each arm knows which flag held, got: {errors:?}"
    );
}

/// Three flags leave nothing to pin down: `!$isI` still allows either of
/// the other two, so it says nothing about which one held.
#[test]
fn ruling_out_one_of_three_flags_proves_nothing() {
    let backend = create_test_backend();
    let uri = "file:///disjunction_guard_three.php";
    let content = format!(
        r#"<?php
{FLAG_PAIR_SCAFFOLD}
function f(Ty $t1, Ty $t2, Ty $t3): void {{
    $isI = $t1 instanceof ConstantArrayType;
    $isJ = $t2 instanceof ConstantArrayType;
    $isK = $t3 instanceof ConstantArrayType;
    if (!$isI && !$isJ && !$isK) {{
        return;
    }}
    takesConstant($isI ? $t1 : $t2);
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert_eq!(
        errors.len(),
        1,
        "$isK could be the one that held, got: {errors:?}"
    );
}

/// Writing to the other flag between the guard and the read drops what
/// the guard proved about the flag, and keeps what it proved about the
/// value the flag tested: `$t2` was not written.
#[test]
fn writing_the_other_flag_keeps_what_the_guard_proved_about_its_subject() {
    let backend = create_test_backend();
    let uri = "file:///disjunction_guard_reassigned.php";
    let content = format!(
        r#"<?php
{FLAG_PAIR_SCAFFOLD}
function takesTrue(true $b): void {{}}
function f(Ty $t1, Ty $t2, bool $other): void {{
    $isI = $t1 instanceof ConstantArrayType;
    $isJ = $t2 instanceof ConstantArrayType;
    if (!$isI && !$isJ) {{
        return;
    }}
    $isJ = $other;
    takesConstant($isI ? $t1 : $t2);
    if (!$isI) {{
        takesTrue($isJ);
    }}
}}
"#
    );

    let errors = argument_type_errors(&backend, uri, &content);
    assert_eq!(
        errors.len(),
        1,
        "only the reassigned flag lost what the guard proved, got: {errors:?}"
    );
    assert!(
        errors[0] == "Argument 1 ($b) expects true, got bool",
        "the reassigned flag is not what the guard proved, got: {errors:?}"
    );
}

// ─── What the branch an `instanceof` skips is left with ────────────────────

/// Re-testing an `instanceof` recovers what the first test's branch
/// filled. The branch that skipped it left the subject spanning the
/// checked class, so nothing in the *type* tells the two paths apart —
/// what does is the exclusion the failing check proves, which the skipped
/// path has to carry for the join to read.
#[test]
fn re_testing_an_instanceof_recovers_what_its_branch_filled() {
    let backend = create_test_backend();
    let uri = "file:///instanceof_proof.php";
    let content = r#"<?php
class A {}
class B extends A {}
function makeA(): A { return new A(); }
function f(A $id): void {
    $a = null;
    if ($id instanceof B) {
        $a = makeA();
    }
    if ($id instanceof B) {
        $a; // <-- here
    }
}
"#;
    let text = hover_marked(&backend, uri, content);
    assert_eq!(text, "```php\n<?php\n$a = A\n```");
}

/// The proof reaches an expression position too: a ternary re-testing the
/// condition narrows its then-arm the same way a second `if` does.
#[test]
fn re_testing_an_instanceof_in_a_ternary_recovers_what_its_branch_filled() {
    let backend = create_test_backend();
    let uri = "file:///instanceof_proof_ternary.php";
    let content = r#"<?php
class A {}
class B extends A {}
function makeA(): A { return new A(); }
function takesA(A $a): string { return ''; }
function f(A $id): string {
    $a = null;
    if ($id instanceof B) {
        $a = makeA();
    }
    return $id instanceof B ? takesA($a) : '';
}
"#;
    let errors = argument_type_errors(&backend, uri, content);
    assert!(
        errors.is_empty(),
        "the re-test proves the branch that filled $a ran, got: {errors:?}"
    );
}

/// A *different* class recovers nothing. `$id instanceof C` can hold on
/// the path that skipped the `B` branch, so it does not say which one ran.
#[test]
fn re_testing_a_different_class_recovers_nothing() {
    let backend = create_test_backend();
    let uri = "file:///instanceof_proof_other.php";
    let content = r#"<?php
class A {}
class B extends A {}
class C extends A {}
function makeA(): A { return new A(); }
function f(A $id): void {
    $a = null;
    if ($id instanceof B) {
        $a = makeA();
    }
    if ($id instanceof C) {
        $a; // <-- here
    }
}
"#;
    let text = hover_marked(&backend, uri, content);
    assert_eq!(text, "```php\n<?php\n$a = null|A\n```");
}

/// Testing a *supertype* of the checked class recovers nothing either: an
/// `A` that is not a `B` is still an `A`, so the test holds on both paths.
#[test]
fn re_testing_a_supertype_recovers_nothing() {
    let backend = create_test_backend();
    let uri = "file:///instanceof_proof_supertype.php";
    let content = r#"<?php
class A {}
class B extends A {}
function makeA(): A { return new A(); }
function f(A $id): void {
    $a = null;
    if ($id instanceof B) {
        $a = makeA();
    }
    if ($id instanceof A) {
        $a; // <-- here
    }
}
"#;
    let text = hover_marked(&backend, uri, content);
    assert_eq!(text, "```php\n<?php\n$a = null|A\n```");
}

/// Two paths whose values are unions sharing a member are not told apart
/// by that member: `$x === 2` holds whichever path ran.
fn overlapping_unions_fixture(test: &str) -> String {
    format!(
        r#"<?php
/**
 * @param 1|2 $a
 * @param 2|3 $b
 */
function f($a, $b, bool $c): void {{
    if ($c) {{
        $x = $a;
        $flag = 'A';
    }} else {{
        $x = $b;
        $flag = 'B';
    }}
    if ({test}) {{
        $flag; // <-- here
    }}
}}
"#
    )
}

#[test]
fn a_member_both_paths_hold_recovers_nothing() {
    let backend = create_test_backend();
    let uri = "file:///overlapping_unions_identical.php";
    let content = overlapping_unions_fixture("$x === 2");
    let text = hover_marked(&backend, uri, &content);
    assert_eq!(text, "```php\n<?php\n$flag = 'A'|'B'\n```");
}

#[test]
fn ruling_out_a_member_only_one_path_holds_recovers_nothing() {
    let backend = create_test_backend();
    let uri = "file:///overlapping_unions_not_identical.php";
    let content = overlapping_unions_fixture("$x !== 1");
    let text = hover_marked(&backend, uri, &content);
    assert_eq!(text, "```php\n<?php\n$flag = 'A'|'B'\n```");
}

/// Writing to the subject between the two tests drops the proof: the
/// second check is about a different value than the first one was.
#[test]
fn writing_the_instanceof_subject_drops_the_proof() {
    let backend = create_test_backend();
    let uri = "file:///instanceof_proof_reassigned.php";
    let content = r#"<?php
class A {}
class B extends A {}
function makeA(): A { return new A(); }
function f(A $id, A $other): void {
    $a = null;
    if ($id instanceof B) {
        $a = makeA();
    }
    $id = $other;
    if ($id instanceof B) {
        $a; // <-- here
    }
}
"#;
    let text = hover_marked(&backend, uri, content);
    assert_eq!(text, "```php\n<?php\n$a = null|A\n```");
}

/// The branch a truthy test skips is left with `null`, and the class the
/// value could have been is not still hanging off it: an entry that says
/// `null` while pointing at a resolved class reads as an object to
/// everything that consults the class, and the join with the branch's own
/// value then keeps only one of the two.
#[test]
fn a_skipped_object_branch_rejoins_as_the_nullable_it_started_as() {
    let backend = create_test_backend();
    let uri = "file:///object_falsy_join.php";
    let content = r#"<?php
class Customer {}
function takes(Customer $c): void {}
function f(?Customer $customer): void {
    if ($customer) {
        takes($customer);
    }
    $customer; // <-- here
}
"#;
    let text = hover_marked(&backend, uri, content);
    assert_eq!(text, "```php\n<?php\n$customer = null|Customer\n```");
}

// ─── A check against a class that cannot be loaded ─────────────────────────

/// The class still has a name: the branch holds it, the `else` drops it,
/// and the variable keeps every alternative once the chain joins.
#[test]
fn instanceof_an_unloadable_class_keeps_its_name() {
    let backend = create_test_backend();
    let content = r#"<?php
class Foo {}
class Other {}
function f(): void {
    /** @var Foo|Missing|Other $x */
    $x = make();
    if ($x instanceof Foo) {
    } elseif ($x instanceof Missing) {
        $x; // <-- here
    } else {
        $x;
    }
    $x;
}
"#;
    let text = hover_marked(&backend, "file:///unloadable_branch.php", content);
    assert!(
        text.contains("Missing") && !text.contains("Other") && !text.contains("Foo"),
        "expected Missing, got: {text}"
    );

    let lines: Vec<&str> = content.lines().collect();
    let hover_line = |line: usize| {
        let column = lines[line].find('$').unwrap() as u32 + 1;
        hover_text(
            &hover_at(
                &backend,
                "file:///unloadable_branch.php",
                content,
                line as u32,
                column,
            )
            .expect("expected hover"),
        )
        .to_string()
    };
    let else_text = hover_line(10);
    assert!(
        else_text.contains("Other") && !else_text.contains("Missing"),
        "expected Other in the else branch, got: {else_text}"
    );
    let joined = hover_line(12);
    assert!(
        joined.contains("Foo") && joined.contains("Missing") && joined.contains("Other"),
        "expected every alternative after the join, got: {joined}"
    );
}

// ─── A condition stored in a variable ──────────────────────────────────────

/// A boolean assigned from a condition stands for it: testing the boolean
/// narrows what the condition would have, and writing a subject drops it.
#[test]
fn a_stored_condition_narrows_where_the_boolean_is_tested() {
    let backend = create_test_backend_with_full_stubs();
    let content = r#"<?php
interface Server { public function ok(): bool; }
function f(object $c, ?int $limit, int $count, array|string $v): void {
    $ok = $c instanceof Server ? $c->ok() : false;
    $show = $limit !== null && $count > $limit;
    $isArray = is_array($v);
    if ($ok && $show && $isArray) {
        $c;
        $limit;
        $v;
    }
    $v = 'x';
    if ($isArray) {
        $v;
    }
}
"#;
    let uri = "file:///stored_condition.php";
    let lines: Vec<&str> = content.lines().collect();
    let hover_line = |line: usize| {
        let column = lines[line].find('$').unwrap() as u32 + 1;
        hover_text(&hover_at(&backend, uri, content, line as u32, column).expect("expected hover"))
            .to_string()
    };
    let c = hover_line(7);
    assert!(c.contains("Server"), "expected Server, got: {c}");
    let limit = hover_line(8);
    assert!(
        limit.contains("int") && !limit.contains("null") && !limit.contains("?int"),
        "expected int, got: {limit}"
    );
    let v = hover_line(9);
    assert!(
        v.contains("array") && !v.contains("string"),
        "expected array, got: {v}"
    );
    let rewritten = hover_line(13);
    assert!(
        rewritten.contains("'x'") || rewritten.contains("string"),
        "writing the subject drops the stored proof, got: {rewritten}"
    );
}

/// A stored check on a property narrows the property, whether it is one
/// check or a conjunction across two objects.
#[test]
fn a_stored_condition_narrows_the_property_it_checks() {
    let backend = create_test_backend();
    let content = r#"<?php
class Unsealed {}
interface Type {}
class Shape implements Type {
    /** @var array{Unsealed, Unsealed}|null */
    private ?array $unsealed = null;
    public function f(Type $type): void {
        if (!$type instanceof self) { return; }
        $both = $this->unsealed !== null && $type->unsealed !== null;
        $one = $this->unsealed !== null;
        if ($both) {
            [, $mine] = $this->unsealed;
            [, $theirs] = $type->unsealed;
        }
        if ($one) {
            [$single] = $this->unsealed;
        }
        $this->unsealed = null;
        if ($one) {
            $rewritten = $this->unsealed;
        }
    }
}
"#;
    let uri = "file:///stored_property_condition.php";
    let lines: Vec<&str> = content.lines().collect();
    let hover_line = |line: usize| {
        let column = lines[line].find('$').unwrap() as u32 + 1;
        hover_text(&hover_at(&backend, uri, content, line as u32, column).expect("expected hover"))
            .to_string()
    };
    for (line, name) in [(11, "$mine"), (12, "$theirs"), (15, "$single")] {
        let hover = hover_line(line);
        assert!(
            hover.contains("Unsealed") && !hover.contains("null"),
            "expected {name} to be Unsealed, got: {hover}"
        );
    }
    let rewritten = hover_line(19);
    assert!(
        !rewritten.contains("Unsealed"),
        "writing the property drops the stored proof, got: {rewritten}"
    );
}

// ─── `is_a()` ──────────────────────────────────────────────────────────────

/// A class held in a `class-string<Foo>` variable narrows as the literal
/// `Foo::class` does, a narrower class-string survives the check, and
/// `allow_string` keeps the class-name half of a `mixed` subject.
#[test]
fn is_a_reads_class_string_variables_and_keeps_narrower_subjects() {
    let backend = create_test_backend();
    let content = r#"<?php
class Foo {}
class Bar extends Foo {}
/**
 * @param class-string<Foo> $cs
 * @param class-string<Bar> $b
 * @param mixed $m
 */
function f(object $o, string $cs, string $b, $m): void {
    if (is_a($o, $cs)) {
        $o;
    }
    if (is_a($b, Foo::class, true)) {
        $b;
    }
    if (is_a($m, Foo::class, true)) {
        $m;
    }
}
"#;
    let uri = "file:///is_a_forms.php";
    let lines: Vec<&str> = content.lines().collect();
    let hover_line = |line: usize| {
        let column = lines[line].find('$').unwrap() as u32 + 1;
        hover_text(&hover_at(&backend, uri, content, line as u32, column).expect("expected hover"))
            .to_string()
    };
    let o = hover_line(10);
    assert!(
        o.contains("Foo") && !o.contains("object"),
        "expected Foo, got: {o}"
    );
    let b = hover_line(13);
    assert!(
        b.contains("class-string<Bar>"),
        "expected class-string<Bar>, got: {b}"
    );
    let m = hover_line(16);
    assert!(
        m.contains("Foo|class-string<Foo>"),
        "expected Foo|class-string<Foo>, got: {m}"
    );
}

// ─── Loose comparisons ─────────────────────────────────────────────────────

/// `==` against a literal narrows where it means the same as `===`, and a
/// numeric string does not pin a string subject.
#[test]
fn a_loose_comparison_narrows_where_it_is_an_identity() {
    let backend = create_test_backend();
    let content = r#"<?php
/** @param 'one'|'two' $s */
function f(string $s, float $x, string $t, array $a): void {
    if ($s == 'one') {
        $s;
    } else {
        $s;
    }
    if ($x == 3.5) {
        $x;
    }
    if ($t == '1') {
        $t;
    }
    if ($a == []) {
        $a;
    }
}
"#;
    let uri = "file:///loose_comparison.php";
    let lines: Vec<&str> = content.lines().collect();
    let hover_line = |line: usize| {
        let column = lines[line].find('$').unwrap() as u32 + 1;
        hover_text(&hover_at(&backend, uri, content, line as u32, column).expect("expected hover"))
            .to_string()
    };
    let one = hover_line(4);
    assert!(
        one.contains("'one'") && !one.contains("'two'"),
        "got: {one}"
    );
    let two = hover_line(6);
    assert!(
        two.contains("'two'") && !two.contains("'one'"),
        "got: {two}"
    );
    let x = hover_line(9);
    assert!(x.contains("3.5"), "expected 3.5, got: {x}");
    let t = hover_line(12);
    assert!(
        t.contains("string") && !t.contains("'1'"),
        "' 1' == '1' holds too, so the string stays: {t}"
    );
    let a = hover_line(15);
    assert!(a.contains("array{}"), "expected array{{}}, got: {a}");
}

// ─── `count()` pinned to one size ──────────────────────────────────────────

/// A list whose `count()` equals a written size, or the length of a fixed
/// shape, has exactly that many entries.
#[test]
fn a_count_check_gives_a_list_its_length() {
    let backend = create_test_backend();
    let content = r#"<?php
/**
 * @param list<int> $xs
 * @param array{int, int} $pair
 * @param list<string> $ys
 */
function f(array $xs, array $pair, array $ys): void {
    if (count($xs) === 3) {
        $xs;
    }
    if (count($pair) == count($ys)) {
        $ys;
    }
}
"#;
    let uri = "file:///count_size.php";
    let lines: Vec<&str> = content.lines().collect();
    let hover_line = |line: usize| {
        let column = lines[line].find('$').unwrap() as u32 + 1;
        hover_text(&hover_at(&backend, uri, content, line as u32, column).expect("expected hover"))
            .to_string()
    };
    let xs = hover_line(8);
    assert!(xs.contains("array{int, int, int}"), "got: {xs}");
    let ys = hover_line(11);
    assert!(ys.contains("array{string, string}"), "got: {ys}");
}

// ─── An assignment on the right of `&&`/`||` sees what the left proved ─────

/// `$e !== null && $x = $e` narrows `$e` for the assignment's right-hand
/// side, so `$x` ends up `Exception`, not `?Exception`.
#[test]
fn an_and_chain_assignment_sees_the_left_operands_proof() {
    let backend = create_test_backend();
    let content = r#"<?php
function f(?Exception $e): void {
    $e !== null && $x = $e;
    $x; // <-- here
}
"#;
    let text = hover_marked(&backend, "file:///and_assignment_narrowing.php", content);
    assert_eq!(text, "```php\n<?php\n$x = Exception\n```");
}

/// The mirror case for `||`: the right operand only runs when the left
/// operand is false, so the assignment sees the *inverse* of what the left
/// operand proved.
#[test]
fn an_or_chain_assignment_sees_the_left_operands_inverse_proof() {
    let backend = create_test_backend();
    let content = r#"<?php
function f(?Exception $e): void {
    $e === null || $x = $e;
    $x; // <-- here
}
"#;
    let text = hover_marked(&backend, "file:///or_assignment_narrowing.php", content);
    assert_eq!(text, "```php\n<?php\n$x = Exception\n```");
}

// ─── Type-check function names are case-insensitive ────────────────────────

/// PHP resolves function names case-insensitively, so a mixed-case type
/// check is the same check as its lowercase spelling.
#[test]
fn a_mixed_case_type_check_narrows_like_the_lowercase_one() {
    let backend = create_test_backend();
    let content = r#"<?php
function f(string|int $x, string|int $y): void {
    if (Is_String($x)) {
        $x;
    }
    if (\IS_INT($y)) {
    } else {
        $y;
    }
}
"#;
    let uri = "file:///mixed_case_guard.php";
    let lines: Vec<&str> = content.lines().collect();
    let hover_line = |line: usize| {
        let column = lines[line].find('$').unwrap() as u32 + 1;
        hover_text(&hover_at(&backend, uri, content, line as u32, column).expect("expected hover"))
            .to_string()
    };
    let x = hover_line(3);
    assert!(
        x.contains("string") && !x.contains("int"),
        "expected string, got: {x}"
    );
    let y = hover_line(7);
    assert!(
        y.contains("string") && !y.contains("int"),
        "expected string, got: {y}"
    );
}

/// A property path is narrowed by a mixed-case check too.
#[test]
fn a_mixed_case_type_check_narrows_a_property() {
    let backend = create_test_backend();
    let uri = "file:///mixed_case_guard_property.php";
    let content = r#"<?php
function takesString(string $s): void {}
class Holder {
    public ?string $value = null;
    public function f(): void {
        if (IS_STRING($this->value)) {
            takesString($this->value);
        }
    }
}
"#;

    let errors = argument_type_errors(&backend, uri, content);
    assert!(
        errors.is_empty(),
        "the check ruled the null out, got: {errors:?}"
    );
}

/// The class-string and `array_key_exists()` checks read their names
/// case-insensitively as well.
#[test]
fn mixed_case_class_string_and_key_checks_narrow() {
    let backend = create_test_backend();
    let content = r#"<?php
/** @param array{k?: int} $arr */
function f(string $name, array $arr): void {
    if (Class_Exists($name)) {
        $name;
    }
    if (Array_Key_Exists('k', $arr)) {
        $k = $arr['k'];
        $k;
    }
}
"#;
    let uri = "file:///mixed_case_class_string.php";
    let lines: Vec<&str> = content.lines().collect();
    let hover_line = |line: usize| {
        let column = lines[line].find('$').unwrap() as u32 + 1;
        hover_text(&hover_at(&backend, uri, content, line as u32, column).expect("expected hover"))
            .to_string()
    };
    let name = hover_line(4);
    assert!(
        name.contains("class-string"),
        "expected class-string, got: {name}"
    );
    let k = hover_line(8);
    assert!(
        k.contains("int") && !k.contains("null"),
        "expected the key to be present, got: {k}"
    );
}

/// So does the member-existence check.
#[test]
fn a_mixed_case_member_check_proves_the_member() {
    let backend = create_test_backend();
    let uri = "file:///mixed_case_property_exists.php";
    let content = r#"<?php
function takesString(string $s): void {}
class Response {
    public int $code = 0;
}
function check(Response $response): void {
    if (Property_Exists($response, 'message')) {
        takesString($response->message);
    }
}
"#;

    let diags = slow_diagnostic_messages(&backend, uri, content, "unknown_member");
    assert!(
        diags.is_empty(),
        "the check proves the property exists, got: {diags:?}"
    );
}

// ─── Comparing an array to an array literal ────────────────────────────────

/// `$arr === [null]` pins the array to the literal where it holds, and
/// past an early return rules the only null-element value out.
#[test]
fn an_array_literal_comparison_narrows_both_branches() {
    let backend = create_test_backend();
    let content = r#"<?php
function f(?string $val): void {
    $arr = [$val];
    if ($arr === [null]) {
        $arr;
        return;
    }
    $arr;
}
"#;
    let uri = "file:///array_literal_identity.php";
    let lines: Vec<&str> = content.lines().collect();
    let hover_line = |line: usize| {
        let column = lines[line].find('$').unwrap() as u32 + 1;
        hover_text(&hover_at(&backend, uri, content, line as u32, column).expect("expected hover"))
            .to_string()
    };
    let equal = hover_line(4);
    assert!(
        equal.contains("array{null}"),
        "expected array{{null}}, got: {equal}"
    );
    let unequal = hover_line(7);
    assert!(
        unequal.contains("array{string}"),
        "expected array{{string}}, got: {unequal}"
    );
}

/// The narrowed array is accepted where the element type it proved is
/// required.
#[test]
fn a_guard_against_an_array_literal_proves_the_remaining_shape() {
    let backend = create_test_backend();
    let uri = "file:///array_literal_guard.php";
    let content = r#"<?php
/** @param list{string} $arr */
function takesStringList(array $arr): void {}

function caller(?string $val): void
{
    $arr = [$val];
    if ($arr === [null]) {
        return;
    }
    takesStringList($arr);
}

function unguarded(?string $val): void
{
    $arr = [$val];
    takesStringList($arr);
}
"#;

    let errors = argument_type_errors(&backend, uri, content);
    assert_eq!(
        errors.len(),
        1,
        "only the unguarded call can pass a null element, got: {errors:?}"
    );
}

/// Ruling a literal out of a shape only narrows it when every other entry
/// already matches the literal: `[1, null]` excluded from
/// `array{int, ?string}` leaves the null possible beside any other int.
#[test]
fn an_array_literal_rules_out_an_entry_only_when_the_rest_are_pinned() {
    let backend = create_test_backend();
    let content = r#"<?php
/**
 * @param array{1, ?string} $pinned
 * @param array{int, ?string} $loose
 */
function f(array $pinned, array $loose): void {
    if ($pinned !== [1, null]) {
        $pinned;
    }
    if ($loose !== [1, null]) {
        $loose;
    }
}
"#;
    let uri = "file:///array_literal_pinned.php";
    let lines: Vec<&str> = content.lines().collect();
    let hover_line = |line: usize| {
        let column = lines[line].find('$').unwrap() as u32 + 1;
        hover_text(&hover_at(&backend, uri, content, line as u32, column).expect("expected hover"))
            .to_string()
    };
    let pinned = hover_line(7);
    assert!(
        pinned.contains("array{1, string}"),
        "expected array{{1, string}}, got: {pinned}"
    );
    let loose = hover_line(10);
    assert!(
        loose.contains("array{int, ?string}") || loose.contains("array{int, string|null}"),
        "expected the shape unchanged, got: {loose}"
    );
}

// ─── Class checks that nothing the subject holds can pass ───────────────────

/// Hover on the variable on each line marked `// <-- N`, in marker order.
fn hover_numbered(backend: &Backend, uri: &str, content: &str) -> Vec<String> {
    let mut marked: Vec<(usize, u32)> = content
        .lines()
        .enumerate()
        .filter_map(|(line, text)| {
            let at = text.find("// <-- ")?;
            let n = text[at + 7..].trim().parse().ok()?;
            Some((n, line as u32))
        })
        .collect();
    marked.sort();
    marked
        .into_iter()
        .map(|(_, line)| {
            let text = content.lines().nth(line as usize).unwrap();
            let column = text.find('$').expect("marked line should name a variable") as u32 + 1;
            hover_text(&hover_at(backend, uri, content, line, column).expect("expected hover"))
                .to_string()
        })
        .collect()
}

/// A class can extend only one parent, so an object of a class unrelated
/// to the checked class never passes the check unless one of the two is
/// an interface a subclass could add.  A final class cannot gain one.
#[test]
fn instanceof_an_unrelated_class_exhausts_the_subject() {
    let backend = create_test_backend();
    let content = r#"<?php
class A {}
class Sub extends A {}
class Other {}
interface I {}
final class Sealed {}
function f(Other $o, Other $p, Other $q, Sealed $r, A $t, ?Other $u): void {
    if ($p instanceof A) {
        $p; // <-- 1
    }
    if ($q instanceof I) {
        $q; // <-- 2
    }
    if ($r instanceof I) {
        $r; // <-- 3
    }
    if ($t instanceof Sub) {
        $t; // <-- 4
    }
    if ($u instanceof A) {
        $u; // <-- 5
    }
    if (!$o instanceof A) {
        throw new Exception();
    }
    $o; // <-- 6
}
"#;
    let hovers = hover_numbered(&backend, "file:///instanceof_unrelated.php", content);
    assert!(
        hovers[0].contains("never"),
        "Other is never an A: {}",
        hovers[0]
    );
    assert!(
        hovers[1].contains("Other") && hovers[1].contains('I'),
        "a subclass of Other may implement I: {}",
        hovers[1]
    );
    assert!(
        hovers[2].contains("never"),
        "a final class gains no interface: {}",
        hovers[2]
    );
    assert!(
        hovers[3].contains("Sub"),
        "a subclass passes: {}",
        hovers[3]
    );
    assert!(
        hovers[4].contains("never"),
        "null does not pass either: {}",
        hovers[4]
    );
    assert!(
        hovers[5].contains("never"),
        "the guard never falls through: {}",
        hovers[5]
    );
}

/// The class-string of a final class holds that one name, so comparing it
/// with the name rules it out of a union; the class-string of a class that
/// can be extended also holds its subclasses' names, so it stays.
#[test]
fn a_failed_comparison_with_a_class_name_rules_out_a_final_class_string() {
    let backend = create_test_backend();
    let content = r#"<?php
namespace Shop;
final class Car {}
final class Bike {}
class Boat {}
/**
 * @param class-string<Car|Bike> $written
 * @param class-string<Car|Bike> $literal
 * @param class-string<Boat|Car> $open
 */
function f(string $written, string $literal, string $open): void {
    if ($written === Car::class) {
        return;
    }
    $written; // <-- 1
    if ($literal === 'Shop\Car') {
        return;
    }
    $literal; // <-- 2
    if ($open === Boat::class) {
        return;
    }
    $open; // <-- 3
}
"#;
    let hovers = hover_numbered(&backend, "file:///class_string_identity.php", content);
    for hover in &hovers[..2] {
        assert!(
            hover.contains("class-string<Bike>") && !hover.contains("Car"),
            "expected class-string<Bike>, got: {hover}"
        );
    }
    assert!(
        hovers[2].contains("Boat") && hovers[2].contains("Car"),
        "a class that can be extended stays: {}",
        hovers[2]
    );
}

/// `get_debug_type()` names an object by its exact class, as `get_class()`
/// does, and a scalar by a type name no class name equals.
#[test]
fn get_debug_type_compared_with_a_class_name_narrows_the_subject() {
    let backend = create_test_backend();
    let content = r#"<?php
final class Car {}
final class Bike {}
function f(Car|Bike|int $x): void {
    if (get_debug_type($x) === Car::class) {
        $x; // <-- 1
    } else {
        $x; // <-- 2
    }
}
"#;
    let hovers = hover_numbered(&backend, "file:///get_debug_type_identity.php", content);
    assert!(
        hovers[0].contains("Car") && !hovers[0].contains("Bike") && !hovers[0].contains("int"),
        "expected Car, got: {}",
        hovers[0]
    );
    assert!(
        hovers[1].contains("Bike") && hovers[1].contains("int") && !hovers[1].contains("Car"),
        "expected Bike|int, got: {}",
        hovers[1]
    );
}

/// A closure that writes a by-reference capture with a value nothing can
/// type may run again with that value in it, so the capture starts out
/// unknown rather than as the `null` it held outside: an `instanceof` on
/// it narrows instead of ruling the branch out.
#[test]
fn a_by_reference_capture_written_with_an_unknown_value_is_unknown_on_entry() {
    let backend = create_test_backend();
    let content = r#"<?php
class Batch { public function add(): void {} }
class Query {
    /** @param callable(array): mixed $callback */
    public function chunk(callable $callback): bool { return true; }
}
function f(Query $query): void {
    $batch = null;
    $query->chunk(function (array $rows) use (&$batch): void {
        if ($batch instanceof Batch) {
            $batch; // <-- 1
            $batch->add();
            return;
        }
        $batch = unknown_function();
    });
}
function make(): Batch { return new Batch(); }
function g(Query $query): void {
    $batch = null;
    $query->chunk(function (array $rows) use (&$batch): void {
        if ($batch instanceof Batch) {
            $batch->add();
            return;
        }
        $batch = make();
    });
}
"#;
    let uri = "file:///by_ref_unknown_write.php";
    let hovers = hover_numbered(&backend, uri, content);
    assert!(
        hovers[0].contains("Batch") && !hovers[0].contains("never"),
        "a previous run may have stored a Batch: {}",
        hovers[0]
    );
    // Diagnostics walk the closure body on their own, and must enter it
    // the same way.
    let errors = slow_diagnostic_messages(&backend, uri, content, "scalar_member_access");
    assert!(errors.is_empty(), "got: {errors:?}");
}

// ─── Which repeated calls a comparison describes ────────────────────────────

/// `end()` and `reset()` move the cursor to the same element every time,
/// so a compared call describes the next one, until the array changes.
#[test]
fn a_compared_end_call_holds_until_the_array_changes() {
    let backend = create_test_backend_with_full_stubs();
    let uri = "file:///end_remembered.php";
    let kept = r#"<?php
/** @param non-empty-list<non-empty-string> $items */
function f(array $items): void {
    if (end($items) === 'x') {
        $last = end($items);
        $last; // <-- here
    }
}
"#;
    let text = hover_marked(&backend, uri, kept);
    assert!(text.contains("'x'"), "expected 'x', got: {text}");

    let rewritten = r#"<?php
/** @param non-empty-list<non-empty-string> $items */
function f(array $items): void {
    if (reset($items) === 'x') {
        array_unshift($items, 'y');
        $first = reset($items);
        $first; // <-- here
    }
}
"#;
    let text = hover_marked(&backend, uri, rewritten);
    assert!(
        text.contains("non-empty-string") && !text.contains("'x'"),
        "expected non-empty-string, got: {text}"
    );
}

/// `array_push()` returns the size of the array it just grew, so a second
/// call returns another one.
#[test]
fn a_compared_array_push_does_not_describe_the_next_one() {
    let backend = create_test_backend_with_full_stubs();
    let uri = "file:///array_push_repeated.php";
    let content = r#"<?php
/** @param list<int> $items */
function f(array $items): void {
    if (array_push($items, 1) === 3) {
        $size = array_push($items, 1);
        $size; // <-- here
    }
}
"#;
    let text = hover_marked(&backend, uri, content);
    assert!(!text.contains('3'), "expected int, got: {text}");
}

/// `ReflectionProperty::setRawValue()` writes the object it is handed, so
/// what the reflection's own methods returned still holds; a subclass that
/// overrides it may do anything to `$this`.
#[test]
fn a_method_that_writes_only_its_arguments_keeps_its_receivers_results() {
    let backend = create_test_backend_with_full_stubs();
    let uri = "file:///set_raw_value.php";
    let kept = r#"<?php
class Bar { public int $x = 1; }
function f(ReflectionProperty $property, Bar $bar): void {
    if ($property->getName() === 'x') {
        $property->setRawValue($bar, 2);
        $name = $property->getName();
        $name; // <-- here
    }
}
"#;
    let text = hover_marked(&backend, uri, kept);
    assert!(text.contains("'x'"), "expected 'x', got: {text}");

    let overridden = r#"<?php
class Bar { public int $x = 1; }
class MyProperty extends ReflectionProperty {
    public function setRawValue(object $object, mixed $value): void {}
    public function f(Bar $bar): void {
        if ($this->getName() === 'x') {
            $this->setRawValue($bar, 2);
            $name = $this->getName();
            $name; // <-- here
        }
    }
}
"#;
    let text = hover_marked(&backend, uri, overridden);
    assert!(!text.contains("'x'"), "expected string, got: {text}");
}

/// `SplFixedArray::setSize()` returns a `bool` but changes the array it is
/// called on.
#[test]
fn a_resizing_call_forgets_the_receivers_size() {
    let backend = create_test_backend_with_full_stubs();
    let uri = "file:///set_size.php";
    let content = r#"<?php
/** @param SplFixedArray<int> $a */
function f(SplFixedArray $a): void {
    if ($a->getSize() === 3) {
        $a->setSize(4);
        $size = $a->getSize();
        $size; // <-- here
    }
}
"#;
    let text = hover_marked(&backend, uri, content);
    assert!(!text.contains('3'), "expected int, got: {text}");
}

// ─── Proofs about an array's entries ────────────────────────────────────────

/// A variable key holding one literal reads that entry from every shape of
/// a union, not only from the first.
#[test]
fn a_literal_variable_key_reads_every_shape_of_a_union() {
    assert_assigned_types(
        r#"<?php
class Foo {}
/** @param array{0: string, ...<array-key, string>}|array{0: Foo, ...<array-key, Foo>} $items */
function f(array $items): void {
    $i = 0;
    $entry = $items[$i];
}
"#,
        &[("$entry", "string|Foo")],
    );
}

/// Checking an entry of `A[]|B[]` against `B` in a loop leaves the array
/// usable after the loop.
#[test]
fn an_entry_checked_in_a_loop_keeps_the_array() {
    let backend = create_test_backend_with_full_stubs();
    let content = r#"<?php
class Foo {}
/** @param string[]|Foo[] $items */
function f(array $items): void {
    foreach ([0, 1] as $i) {
        if (!array_key_exists($i, $items)) { return; }
        if (!$items[$i] instanceof Foo) { return; }
    }
    $after = $items;
}
"#;
    let ty = assigned_type(&backend, "file:///test.php", content, "$after");
    assert!(
        ty.contains("Foo") && !ty.contains("never"),
        "expected the array to survive, got: {ty}"
    );
}

/// `''` is the only empty `array-key`, so ruling it out leaves the
/// integers and the non-empty strings.
#[test]
fn ruling_out_the_empty_string_from_an_array_key() {
    assert_assigned_types(
        r#"<?php
/** @param array-key $key */
function f($key): void {
    if ($key === '') {
        $empty = $key;
        return;
    }
    $rest = $key;
}
"#,
        &[("$empty", "''"), ("$rest", "int|non-empty-string")],
    );
}

/// An `array-key` is accepted where a `string` is expected, and ruling out
/// `''` must not take that away.
#[test]
fn an_array_key_without_the_empty_string_is_still_accepted_as_a_string() {
    let php = r#"<?php
declare(strict_types=1);
function takesString(string $s): void {}
/** @param array-key $key */
function f($key): void {
    if ($key === '') {
        return;
    }
    takesString($key);
    if ($key !== '') {
        takesString($key);
    }
}
/** @param mixed[] $map */
function g(array $map): void {
    foreach ($map as $key => $_) {
        if (str_contains($key, '::')) {
            $name = 'method';
        } else {
            $name = $key;
        }
        if ($name === '') {
            throw new \Exception();
        }
        takesString($name);
    }
}
"#;
    let backend = create_test_backend();
    let errors = argument_type_errors(&backend, "file:///array_key_string.php", php);
    assert!(errors.is_empty(), "expected no mismatch, got: {errors:?}");
}

// ─── An array entry that may be missing ─────────────────────────────────────

/// A check that rules out every value an entry could hold still passes for
/// a key the array does not have, which reads as `null`. The array keeps
/// its type and the branch runs.
#[test]
fn a_check_no_entry_passes_leaves_the_array_and_the_branch() {
    for (name, condition) in [
        ("empty", "empty($users[$k])"),
        ("not", "!$users[$k]"),
        ("loose_null", "$users[$k] == null"),
        ("is_null", "is_null($users[$k])"),
        ("not_instanceof", "!($users[$k] instanceof User)"),
        ("not_object", "!is_object($users[$k])"),
        ("literal_key", "!$users['a']"),
        ("gettype", "gettype($users[$k]) === 'NULL'"),
    ] {
        let content = format!(
            r#"<?php
class User {{}}
/** @param array<string, User> $users */
function f(array $users, string $k): void {{
    if ({condition}) {{
        $inside = $users;
        $y = 1;
    }} else {{
        $y = 'hit';
    }}
    $after = $y;
    $whole = $users;
}}
"#
        );
        let backend = create_test_backend();
        let uri = format!("file:///missing_entry_{name}.php");
        let types =
            ["$inside", "$after", "$whole"].map(|v| assigned_type(&backend, &uri, &content, v));
        assert_eq!(types[0], "array<string, User>", "{condition}");
        assert!(
            types[1].contains('1') && types[1].contains("'hit'"),
            "{condition}: {}",
            types[1]
        );
        assert!(!types[2].contains("never"), "{condition}: {}", types[2]);
    }
}

/// The same through the `else` of a truthy check, a nested offset, a list,
/// and an object read like an array.
#[test]
fn a_check_no_entry_passes_leaves_every_kind_of_container() {
    let content = r#"<?php
class User {}
/**
 * @param array<string, array<string, User>> $nested
 * @param list<User> $list
 * @param array{a?: User} $optional
 * @param ArrayObject<string, User> $object
 * @param array<string, array{u: User}> $rows
 */
function f(array $nested, array $list, array $optional, ArrayObject $object, array $rows, string $k): void {
    if ($nested[$k]['x']) {} else {
        $inNested = $nested;
        $entry = $nested[$k]['x'];
    }
    if (!$list[0]) {
        $inList = $list;
    }
    if (!$optional['a']) {
        $inOptional = $optional;
    }
    if ($object[$k] === false) {
        $inObject = $object;
    }
    if (!$object[$k]) {
        $inFalsyObject = $object;
    }
    if (!$rows[$k]['u']) {
        $inRows = $rows;
    }
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$inNested", "array<string, array<string, User>>"),
            ("$entry", "null"),
            ("$inList", "list<User>"),
            ("$inOptional", "array{a?: User}"),
            ("$inObject", "ArrayObject<string, User>"),
            ("$inFalsyObject", "ArrayObject<string, User>"),
            ("$inRows", "array<string, array{u: User}>"),
        ],
    );
}

/// A key the shape requires is there, so a check none of its values passes
/// rules out the whole array.
#[test]
fn a_check_a_required_entry_cannot_pass_rules_out_the_array() {
    let content = r#"<?php
class User {}
/** @param array{a: User} $row */
function f(array $row): void {
    if (!$row['a']) {
        $inside = $row;
        $y = 1;
    } else {
        $y = 'hit';
    }
    $after = $y;
}
"#;
    assert_assigned_types(content, &[("$inside", "never"), ("$after", "'hit'")]);
}

// ─── is_countable() ─────────────────────────────────────────────────────────

#[test]
fn is_countable_keeps_arrays_and_countable_objects() {
    let content = r#"<?php
class Plain {}
final class Sealed {}
final class Counted implements Countable { public function count(): int { return 0; } }
function f(iterable $it, Traversable $t, mixed $m, Plain|Counted|int $u, Sealed|array $s, ?array $n, object $o): void {
    if (is_countable($it)) {
        $itIn = $it;
    } else {
        $itOut = $it;
    }
    if (is_countable($t)) {
        $tIn = $t;
    } else {
        $tOut = $t;
    }
    if (is_countable($m)) {
        $mIn = $m;
    }
    if (is_countable($u)) {
        $uIn = $u;
    } else {
        $uOut = $u;
    }
    if (is_countable($s)) {
        $sIn = $s;
    } else {
        $sOut = $s;
    }
    if (is_countable($n)) {
        $nIn = $n;
    } else {
        $nOut = $n;
    }
    if (is_countable($o)) {
        $oIn = $o;
    }
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$itIn", "array|(Traversable&Countable)"),
            ("$itOut", "Traversable"),
            ("$tIn", "Traversable&Countable"),
            ("$tOut", "Traversable"),
            ("$mIn", "array|Countable"),
            ("$uOut", "Plain|int"),
            ("$sIn", "array"),
            ("$sOut", "Sealed"),
            ("$nIn", "array"),
            ("$nOut", "null"),
            ("$oIn", "object&Countable"),
        ],
    );
    let hover = hover_assignment(&create_test_backend_with_full_stubs(), content, "$uIn");
    assert!(
        hover.contains("Plain&Countable") && hover.contains("Counted"),
        "both can be countable: {hover}"
    );
}

#[test]
fn count_accepts_what_is_countable_let_through() {
    let php = r#"<?php
function size(iterable $it): int { return is_countable($it) ? count($it) : 0; }
function walked(Traversable $t): int { return is_countable($t) ? count($t) : 0; }
function unchecked(Traversable $t): int { return count($t); }
"#;
    let backend = create_test_backend_with_full_stubs();
    let errors = argument_type_errors(&backend, "file:///is_countable.php", php);
    assert_eq!(errors.len(), 1, "only the unchecked call, got: {errors:?}");
}

// ─── `static` in an assertion that failed ───────────────────────────────────

/// The receiver may be of a subclass, so an object that is not a `static`
/// may still be of the class the receiver's type names. A class written by
/// name, or a final one, is exact.
#[test]
fn a_failed_static_assertion_rules_out_only_an_exact_class() {
    let content = r#"<?php
class User {
    /** @phpstan-assert-if-true static $x */
    public function same(object $x): bool { return $x instanceof static; }
    /** @phpstan-assert-if-true static $x */
    public static function is(object $x): bool { return $x instanceof static; }
    /** @phpstan-assert !static $x */
    public function differ(object $x): void {}
    public static function inner(User|Other $o): void {
        if (!static::is($o)) {
        $forwarded = $o;
    }
    }
}
final class Admin extends User {}
final class Other {}
function f(User $u, Admin $a, User|Other $o, Admin|Other $p, User|Other $q): void {
    if (!$u->same($o)) {
        $open = $o;
    }
    if (!$a->same($p)) {
        $final = $p;
    }
    if (!User::is($o)) {
        $named = $o;
    }
    $u->differ($q);
    $asserted = $q;
}
"#;
    assert_assigned_types(content, &[("$final", "Other"), ("$named", "Other")]);
    let backend = create_test_backend_with_full_stubs();
    for var in ["$open", "$forwarded", "$asserted"] {
        let hover = hover_assignment(&backend, content, var);
        assert!(
            hover.contains("User") && hover.contains("Other"),
            "{var} should keep both classes: {hover}"
        );
    }
}

/// A key an earlier check showed is there is not missing, so a check none
/// of its values passes is one the path cannot get past.
#[test]
fn a_proven_entry_that_no_value_passes_ends_the_path() {
    let content = r#"<?php
class User {}
/** @param array<string, User> $users */
function f(array $users, string $k): void {
    $y = 'start';
    if (isset($users[$k])) {
        if (!$users[$k]) {
            $y = 'dead';
        }
        $proven = $y;
    }
    if (is_object($users[$k])) {
    } elseif ($users[$k] instanceof User) {
    } else {
        $y = 'missing';
    }
    $chain = $y;
}
"#;
    assert_assigned_types(
        content,
        &[("$proven", "'start'"), ("$chain", "'start'|'missing'")],
    );
}

/// Where one branch wrote the key and the other knows nothing about it,
/// ruling out what was written leaves an unknown entry, not a missing one.
#[test]
fn an_entry_only_one_branch_describes_is_unknown_once_that_is_ruled_out() {
    let content = r#"<?php
function f(array $q, array $r, array $l, bool $b, string $k): void {
    if ($b) {
        $q['name'] = '';
        $r['name'] = '';
    } else {
        $q['other'] = 1;
    }
    if ('' !== $q['name']) {
        $compared = $q['name'];
    }
    $y = 'start';
    if ($r['name']) {
        $y = 'truthy';
    }
    $reached = $y;
    $l['id'] = 1;
    foreach ($r as $_) {
        if (empty($l[$k])) {
            continue;
        }
        if ($b) {
            $l['name'] = $l[$k];
        } else {
            $l['path'] = $l[$k];
            $l['name'] = '';
        }
        break;
    }
    if ('' !== $l['name']) {
        $listed = $l['name'];
    }
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$compared", "mixed"),
            ("$reached", "'start'|'truthy'"),
            ("$listed", "mixed"),
        ],
    );
}

/// Removing an entry below an `ArrayAccess` object goes through the object,
/// which is still what the variable or property holds.
#[test]
fn unset_below_an_array_access_object_keeps_the_object() {
    let content = r#"<?php
class Storage {
    /** @var \ArrayObject */
    protected $config;
    public function delete(string $c, string $n): void {
        if (isset($this->config[$c][$n])) {
            unset($this->config[$c][$n]);
            $property = $this->config;
            if (empty($this->config[$c])) {
                $emptied = $this->config;
            }
        }
    }
}
/** @param array{store: ArrayObject} $row */
function f(ArrayObject $o, array $row): void {
    unset($o['a']['b']);
    $variable = $o;
    unset($row['store']['a']['b']);
    $nested = $row['store'];
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$property", "ArrayObject"),
            ("$emptied", "ArrayObject"),
            ("$variable", "ArrayObject"),
            ("$nested", "ArrayObject"),
        ],
    );
}

// ─── A subclass of SimpleXMLElement can be falsy ────────────────────────────

#[test]
fn a_subclass_of_simple_xml_element_can_be_falsy() {
    let content = r#"<?php
class Feed extends SimpleXMLElement {}
class News extends Feed {}
class User {}
function f(Feed $feed, ?News $news, User|Feed $either, User $user, Feed $loose, Feed $null): void {
    $cast = (bool) $feed;
    $userCast = (bool) $user;
    if (!$feed) {
        $falsy = $feed;
    }
    if (empty($news)) {
        $nullable = $news;
    }
    if (!$either) {
        $kept = $either;
    }
    if ($loose == false) {
        $looseIn = $loose;
    }
    if ($null == null) {
        $nullIn = $null;
    }
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$cast", "bool"),
            ("$userCast", "true"),
            ("$falsy", "Feed"),
            ("$nullable", "News|null"),
            ("$kept", "Feed"),
            ("$looseIn", "Feed"),
            ("$nullIn", "Feed"),
        ],
    );
}

#[test]
fn array_filter_may_drop_a_subclass_of_simple_xml_element() {
    let content = r#"<?php
class Feed extends SimpleXMLElement {}
class User {}
/** @param array{feed: Feed, user: User} $row */
function f(array $row): void {
    $plain = array_filter($row);
    $returned = array_filter($row, fn ($v) => $v);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$plain", "array{feed?: Feed, user: User}"),
            ("$returned", "array{feed?: Feed, user: User}"),
        ],
    );
}

/// `class_exists()` and `is_subclass_of()` prove a value that may be an
/// int or a string (an `array-key`) is a class name.
#[test]
fn class_exists_narrows_an_array_key_to_a_class_string() {
    let backend = create_test_backend_with_full_stubs();
    let uri = "file:///array_key_class_exists.php";
    let content = r#"<?php
namespace Demo;

use Countable;
use InvalidArgumentException;

/**
 * @param array<mixed> $classes
 *
 * @return list<class-string<Countable>>
 */
function fromArrayKeys(array $classes): array
{
    $result = [];
    foreach (array_keys($classes) as $class) {
        if (!class_exists($class) || !is_subclass_of($class, Countable::class)) {
            throw new InvalidArgumentException('Invalid class');
        }
        $result[] = $class;
    }
    return $result;
}
"#;
    let errors = slow_diagnostic_messages(&backend, uri, content, "type_mismatch_return");
    assert!(errors.is_empty(), "got: {errors:?}");
}

/// Narrowing keeps the class a name is already known to name, and the
/// object half of a value whose guard accepts objects too. Each call
/// expects an `int`, so the message spells out the narrowed type.
#[test]
fn a_class_name_guard_narrows_only_the_string_half() {
    let backend = create_test_backend_with_full_stubs();
    let uri = "file:///class_name_guard_halves.php";
    let content = r#"<?php
class Foo {}
class Bar extends Foo {}
function want(int $v): void {}

/** @param int|class-string<Bar> $x */
function named($x): void {
    if (class_exists($x)) { want($x); }
    if (is_a($x, Foo::class, true)) { want($x); }
}
/** @param array-key $x */
function key_($x, string $class): void {
    if (class_exists($x)) { want($x); }
    if (is_subclass_of($x, Foo::class)) { want($x); }
    if (is_subclass_of($x, $class)) { want($x); }
}
/** @param ?string $x */
function nullable($x): void {
    if (is_a($x, Foo::class, true)) { want($x); }
    want($x);
}
/** @param Foo|string $x */
function either($x): void {
    if (is_a($x, Foo::class, true)) { want($x); }
}
/** @param object|string $x */
function any($x, string $class): void {
    if (is_a($x, $class, true)) { want($x); }
    if (interface_exists($x)) { want($x); }
}
function branches(bool $b, string $s, Foo $f): void {
    $x = $b ? 5 : $s;
    if (class_exists($x)) { want($x); }
    if ($b) { $y = $f; } elseif ($s) { $y = 5; } else { $y = $s . 'x'; }
    if (is_a($y, Foo::class, true)) { want($y); }
    if (class_exists($y)) { want($y); }
}
"#;
    let errors = slow_diagnostic_messages(&backend, uri, content, "type_mismatch_argument");
    let got: Vec<&str> = errors
        .iter()
        .filter(|e| e.starts_with("Argument 1 ($v)"))
        .filter_map(|e| e.split_once(" got ").map(|(_, ty)| ty))
        .collect();
    assert_eq!(
        got,
        [
            "class-string<Bar>",
            "class-string<Bar>",
            "class-string",
            "class-string<Foo>",
            "class-string",
            "class-string<Foo>",
            "?string",
            "Foo|class-string<Foo>",
            "object|class-string",
            "class-string",
            "class-string",
            "Foo|class-string<Foo>",
            "class-string",
        ],
        "{errors:?}"
    );
}
