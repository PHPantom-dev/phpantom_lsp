//! Integration tests for `@psalm-this-out` / `@phpstan-self-out`: a method
//! call that changes the type the walker tracks for its receiver, the way
//! an assignment changes a variable's type.
use crate::common::message_text;

use crate::common::{create_test_backend, hover_at, hover_last, hover_text};
use tower_lsp_server::gen_lsp_types::*;

// ─── Helpers ────────────────────────────────────────────────────────────────

const MUTABLE_BOX: &str = r#"
/** @template T */
final class MutableBox {
    /** @param T $value */
    public function __construct(public mixed $value) {}

    /** @return T */
    public function get(): mixed { return $this->value; }

    /**
     * @template U
     * @param U $value
     * @psalm-this-out self<U>
     * @phpstan-self-out self<U>
     */
    public function replace(mixed $value): void {}
}

final class Pen { public function write(): string { return ''; } }
final class Pencil { public function sketch(): string { return ''; } }
"#;

// ─── Tests ──────────────────────────────────────────────────────────────────

/// After `$box->replace('x')`, the walker must read `$box` as
/// `MutableBox<string>` rather than the pre-call `MutableBox<int>` — the
/// same way it would after a reassignment.
#[test]
fn hover_shows_self_out_substituted_type_after_call() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let content = format!(
        r#"<?php
{MUTABLE_BOX}

/** @param MutableBox<int> $box */
function f(MutableBox $box): void {{
    $box->replace('x');
    $box;
}}
"#
    );

    // Hover on `$box;` on the last statement of `f`.
    let hover = hover_at(&backend, uri, &content, 26, 4).expect("expected hover");
    let text = hover_text(&hover);
    assert!(
        text.contains("MutableBox<string>"),
        "expected $box to read as MutableBox<string> after replace('x'), got: {text}"
    );
    assert!(
        !text.contains("MutableBox<int>"),
        "did not expect $box to still read as MutableBox<int>, got: {text}"
    );
}

/// Before the `replace()` call, `$box` must still read as the declared
/// `MutableBox<int>` — the mutation must not retroactively apply.
#[test]
fn hover_shows_unmutated_type_before_self_out_call() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let content = format!(
        r#"<?php
{MUTABLE_BOX}

/** @param MutableBox<int> $box */
function f(MutableBox $box): void {{
    $box;
    $box->replace('x');
}}
"#
    );

    // Hover on `$box;`, the statement before the `replace()` call.
    let hover = hover_at(&backend, uri, &content, 25, 4).expect("expected hover");
    let text = hover_text(&hover);
    assert!(
        text.contains("MutableBox<int>"),
        "expected $box to still read as MutableBox<int> before replace('x'), got: {text}"
    );
}

/// The mutation must reach *member* resolution too, not just the variable's
/// own hover: a member typed by the class's template parameter has to follow
/// the new binding.  Keeping the receiver's pre-call `class_info` would leave
/// `get()` and `$value` resolving to the old type argument, which then
/// reports a false "method not found" on the correct call.
#[test]
fn members_follow_the_receivers_new_template_binding() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let content = format!(
        r#"<?php
{MUTABLE_BOX}

/** @param MutableBox<Pen> $box */
function f(MutableBox $box): void {{
    $box->replace(new Pencil());
    $box->get();
    $box->get()->sketch();
    $box->value->sketch();
}}
"#
    );

    backend.update_ast(uri, &content);

    // `@return T` on get() must resolve through the post-call binding.
    let hover = hover_at(&backend, uri, &content, 26, 11).expect("expected hover");
    let text = hover_text(&hover);
    assert!(
        text.contains("Pencil"),
        "expected get() to return Pencil after the self-out call, got: {text}"
    );

    // ...and calling a Pencil-only method on the result must not be reported.
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri, &content, &mut diags);
    let unknown_members: Vec<&str> = diags
        .iter()
        .filter(|d| {
            d.code.as_ref().is_some_and(
                |c| matches!(c, Code::String(s) if s == "unknown_member" || s == "unknown_class"),
            )
        })
        .map(|d| message_text(&d.message))
        .collect();
    assert!(
        unknown_members.is_empty(),
        "expected no unknown-member reports after the self-out call, got: {unknown_members:?}"
    );
}

/// A method with template params but no `@psalm-this-out` /
/// `@phpstan-self-out` tag must leave the receiver's type untouched — the
/// walker should not treat every templated call as a mutation.
#[test]
fn no_self_out_mutation_without_the_tag() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let content = r#"<?php
/** @template T */
final class Box {
    /** @param T $value */
    public function __construct(public mixed $value) {}

    /**
     * @template U
     * @param U $value
     */
    public function peek(mixed $value): void {}
}

/** @param Box<int> $box */
function f(Box $box): void {
    $box->peek('x');
    $box;
}
"#;

    let hover = hover_at(&backend, uri, content, 16, 4).expect("expected hover");
    let text = hover_text(&hover);
    assert!(
        text.contains("Box<int>"),
        "expected $box to remain Box<int> without a self-out tag, got: {text}"
    );
    assert!(
        !text.contains("Box<string>"),
        "did not expect $box to be mutated without a self-out tag, got: {text}"
    );
}

const FLAG_BUILDER: &str = r#"
/** @template TReady = false */
final class Builder {
    /** @phpstan-self-out self<true> */
    public function ready(): void {}

    /** @return ($this is self<true> ? int : string) */
    public function result(): int|string { return 0; }
}
"#;

/// A conditional return keyed on `$this` is decided against the receiver's
/// template arguments as a preceding `@phpstan-self-out` left them.
#[test]
fn this_conditional_return_follows_self_out_binding() {
    let content = format!(
        r#"<?php
{FLAG_BUILDER}
function f(): void {{
    $b = new Builder();
    $b->ready();
    $r = $b->result();
    $r;
}}
"#
    );
    let text = hover_last(&create_test_backend(), &content, "$r;");
    assert!(
        text.contains("int") && !text.contains("string"),
        "expected result() to read as int once ready() bound TReady to true, got: {text}"
    );
}

/// Without the self-out call the template keeps its default, so the
/// condition's other branch is taken.
#[test]
fn this_conditional_return_uses_template_default_before_self_out() {
    let content = format!(
        r#"<?php
{FLAG_BUILDER}
function f(): void {{
    $b = new Builder();
    $r = $b->result();
    $r;
}}
"#
    );
    let text = hover_last(&create_test_backend(), &content, "$r;");
    assert!(
        text.contains("string") && !text.contains("int"),
        "expected result() to read as string while TReady is still false, got: {text}"
    );
}

/// The receiver is rebound where the call runs, whatever expression the call
/// sits in, just as it is after a call made as a statement of its own.
#[test]
fn a_call_inside_an_expression_rebinds_its_receiver() {
    let slot = r#"
/** @template T */
final class Slot {
    /**
     * @template U
     * @param U $value
     * @phpstan-self-out self<U>
     */
    public function swap(mixed $value): bool { return true; }
}
"#;
    for statement in [
        "$ok = $box->swap('x');",
        "if ($box->swap('x')) {}",
        "echo $box->swap('x') ? 1 : 0;",
    ] {
        let content = format!(
            r#"<?php
{slot}
/** @param Slot<int> $box */
function f(Slot $box): void {{
    {statement}
    $box;
}}
"#
        );
        let text = hover_last(&create_test_backend(), &content, "$box;");
        assert!(
            text.contains("Slot<string>"),
            "`{statement}`: expected $box to read as Slot<string> after the call, got: {text}"
        );
    }
}

/// A property receiver is rebound the way a variable is, whichever way the
/// property is reached.
#[test]
fn a_property_receiver_is_rebound() {
    let classes = r#"
/** @template T */
class BaseSlot {
    /**
     * @template U
     * @param U $value
     * @phpstan-self-out self<U>
     */
    public function swap(mixed $value): void {}
}
/**
 * @template T
 * @extends BaseSlot<T>
 */
class Slot extends BaseSlot {}
class Holder {
    /** @var Slot<int> */
    public Slot $slot;
    /** @var Slot<int>|null */
    public ?Slot $maybe = null;
    /** @var Slot<int> */
    public static Slot $shared;
    public Holder $next;
    public function next(): Holder { return new Holder(); }
    public function touch(): void {}
}
"#;
    // `self` in the inherited `@phpstan-self-out` is the class that wrote
    // it, as in PHPStan.
    for (statements, read, expected) in [
        ("$h->slot->swap('x');", "$h->slot;", "BaseSlot<string>"),
        ("($h->slot)->swap('x');", "$h->slot;", "BaseSlot<string>"),
        (
            "$h->next->slot->swap('x');",
            "$h->next->slot;",
            "BaseSlot<string>",
        ),
        (
            "Holder::$shared->swap('x');",
            "Holder::$shared;",
            "BaseSlot<string>",
        ),
        ("$h->maybe->swap('x');", "$h->maybe;", "BaseSlot<string>"),
        (
            "$h->maybe?->swap('x');",
            "$h->maybe;",
            "BaseSlot<string>|null",
        ),
        (
            "$n?->slot->swap('x');",
            "$n?->slot;",
            "BaseSlot<string>|null",
        ),
        ("$s?->swap('x');", "$s;", "BaseSlot<string>|null"),
        // Another property, or the same one of another object, is another object.
        ("$h->slot->swap('x');", "$h->next->slot;", "Slot<int>"),
        // The property may hold something else by the time it is read.
        (
            "$h->slot->swap('x'); $h->touch();",
            "$h->slot;",
            "Slot<int>",
        ),
        (
            "$h->slot->swap('x'); $h = new Holder();",
            "$h->slot;",
            "Slot<int>",
        ),
        // Each call may return a different object.
        (
            "$h->next()->slot->swap('x');",
            "$h->next()->slot;",
            "Slot<int>",
        ),
    ] {
        let content = format!(
            r#"<?php
{classes}
/** @param Slot<int>|null $s */
function f(Holder $h, ?Holder $n, ?Slot $s): void {{
    {statements}
    $result = {read}
    $result;
}}
"#
        );
        let text = hover_last(&create_test_backend(), &content, "$result;");
        assert!(
            text.contains(&format!("$result = {expected}\n"))
                || text.contains(&format!("$result = ?{}\n", expected.replace("|null", ""))),
            "`{statements} {read}`: expected {expected}, got: {text}"
        );
    }
}

/// The arguments of a `?->` call see the receiver as not null; what runs
/// after the call does not.
#[test]
fn a_nullsafe_call_with_arguments_leaves_a_property_receiver_nullable() {
    let content = r#"<?php
class Slot { public function put(string $value): int { return 1; } }
class Holder { public ?Slot $maybe = null; }
function f(Holder $h): void {
    $h->maybe?->put('x');
    $result = $h->maybe;
    $result;
}
"#;
    let text = hover_last(&create_test_backend(), content, "$result;");
    assert!(
        text.contains("?Slot") || text.contains("Slot|null"),
        "expected $h->maybe to stay nullable, got: {text}"
    );
}
