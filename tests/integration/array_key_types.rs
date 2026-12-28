//! Key and element types read off arrays: what a `foreach` binds, what a
//! list-destructuring position picks, and what the key-reading builtins
//! report for an array whose key type the caller established.
use crate::common::message_text;

use crate::common::{create_test_backend_with_full_stubs, type_at_marker};
use tower_lsp_server::gen_lsp_types::*;

/// Assert the marked type of every `(marker, expected)` pair in one file.
fn assert_marked_types(content: &str, expected: &[(&str, &str)]) {
    let backend = create_test_backend_with_full_stubs();
    let uri = "file:///array_key_types.php";
    backend.update_ast(uri, content);
    for (marker, want) in expected {
        assert_eq!(
            &type_at_marker(&backend, uri, content, marker),
            want,
            "marker {marker}"
        );
    }
}

/// A `@phpstan-type` alias names an array type like any other, so iterating
/// a variable typed through one has to see the array behind the alias.
/// Resolving the variable straight out of scope used to skip the expansion
/// that every other branch of the same function performs.
#[test]
fn foreach_over_an_aliased_array_narrows_the_key() {
    let content = r#"<?php
/**
 * @phpstan-type LinesToIgnore array<string, array<int, string>>
 */
class Analyser
{
    /** @param LinesToIgnore $lines */
    public function viaAlias(array $lines): void
    {
        foreach ($lines as $file => $inner) {
            echo /*ALIAS*/$file;
            echo count($inner);
        }
    }

    /** @param array<string, array<int, string>> $plain */
    public function spelledOut(array $plain): void
    {
        foreach ($plain as $file => $inner) {
            echo /*PLAIN*/$file;
            echo count($inner);
        }
    }
}
"#;
    assert_marked_types(content, &[("ALIAS", "string"), ("PLAIN", "string")]);
}

/// A hole in a destructuring pattern names nothing but still consumes its
/// position, so everything after it shifts along.
#[test]
fn a_skipped_destructuring_position_shifts_the_rest() {
    let content = r#"<?php
class Aaa {}
class Bbb {}
class Ccc {}

/** @return array{Aaa, Bbb, Ccc} */
function triple(): array { return [new Aaa(), new Bbb(), new Ccc()]; }

/** @return list<array{Aaa, Bbb}> */
function pairs(): array { return []; }

function probe(): void
{
    [$first, , ] = triple();
    echo /*FIRST*/$first->foo;
    [, $second, ] = triple();
    echo /*SECOND*/$second->foo;
    [, , $third] = triple();
    echo /*THIRD*/$third->foo;

    foreach (pairs() as [, $right]) {
        echo /*RIGHT*/$right->foo;
    }
}
"#;
    assert_marked_types(
        content,
        &[
            ("FIRST", "Aaa"),
            ("SECOND", "Bbb"),
            ("THIRD", "Ccc"),
            ("RIGHT", "Bbb"),
        ],
    );
}

/// `array_map` keeps the input's keys, so an input that never named its key
/// type produces a result that cannot name one either — `array<T>`, not the
/// `array<int, T>` that would claim keys the input never promised.
#[test]
fn array_map_over_an_open_key_domain_keeps_it_open() {
    let content = r#"<?php
class Tag {}
class Alias {}

class Holder
{
    /** @return array<Tag> */
    public function openKeys(): array { return []; }

    /** @return array<int, Tag> */
    public function intKeys(): array { return []; }

    /** @return array<string, Tag> */
    public function stringKeys(): array { return []; }

    /** @return list<Tag> */
    public function listKeys(): array { return []; }

    public function probe(): void
    {
        $open = array_map(fn ($t) => new Alias(), $this->openKeys());
        echo /*OPEN*/$open;
        $ints = array_map(fn ($t) => new Alias(), $this->intKeys());
        echo /*INTS*/$ints;
        $strings = array_map(fn ($t) => new Alias(), $this->stringKeys());
        echo /*STRINGS*/$strings;
        $sequential = array_map(fn ($t) => new Alias(), $this->listKeys());
        echo /*LIST*/$sequential;
    }
}
"#;
    assert_marked_types(
        content,
        &[
            ("OPEN", "array<Alias>"),
            ("INTS", "array<int, Alias>"),
            ("STRINGS", "array<string, Alias>"),
            ("LIST", "list<Alias>"),
        ],
    );
}

/// The key-reading builtins answer from whatever pinned the input's keys
/// down: an array shape, an element read out of a nested array, or an
/// `array_fill_keys` call that turned a list of names into keys.
#[test]
fn array_keys_reports_the_key_type_of_every_pinned_input() {
    let content = r#"<?php
/**
 * @param array<string, array<string, int>> $nested
 * @param list<string> $names
 * @param array<Tag> $openKeys
 */
function probe(array $nested, array $names, array $openKeys): void
{
    $shape = ['alpha' => 1, 'beta' => 2];
    $fromShape = array_keys($shape);
    echo /*SHAPE*/$fromShape;

    $fromDim = array_keys($nested['old']);
    echo /*DIM*/$fromDim;

    $fromFilled = array_keys(array_fill_keys($names, true));
    echo /*FILLED*/$fromFilled;

    $fromOpen = array_keys($openKeys);
    echo /*OPEN*/$fromOpen;
}
class Tag {}
"#;
    assert_marked_types(
        content,
        &[
            ("SHAPE", "array{'alpha', 'beta'}"),
            ("DIM", "list<string>"),
            ("FILLED", "list<string>"),
            // `array<T>` says nothing about its keys, so the only honest
            // answer is the whole key domain PHP allows.
            ("OPEN", "list<array-key>"),
        ],
    );
}

/// An argument the text-driven resolver cannot read (the array-union `+`,
/// which it has no rule for) still binds `array_keys()`'s key template,
/// because the binding falls back to the type the walker resolved for that
/// very expression.
#[test]
fn array_keys_reads_an_argument_only_the_walker_can_resolve() {
    let content = r#"<?php
class Holder {}
/**
 * @param array<string, Holder> $a
 * @param array<string, Holder> $b
 * @param array<int, Holder> $ints
 */
function probe(array $a, array $b, array $ints): void
{
    foreach (array_keys($a + $b) as $key) {
        echo /*MERGED*/$key;
    }
    foreach (array_keys($a + $ints) as $mixed) {
        echo /*MIXED*/$mixed;
    }
}
"#;
    assert_marked_types(content, &[("MERGED", "string"), ("MIXED", "string|int")]);
}

/// A single-quoted key holding a backslash is the characters it spells:
/// `'~\n~'` is a four-character string, not the newline a double-quoted
/// literal would decode, so nothing about it can be an integer key.
#[test]
fn a_backslash_in_a_single_quoted_array_key_leaves_it_a_string_key() {
    let content = r#"<?php
function probe(): void
{
    $replacements = ['~\n~' => '|n', '~\r~' => '|r'];
    foreach (array_keys($replacements) as $key) {
        echo /*KEY*/$key;
    }

    $decoded = ["\x38" => 'eight'];
    foreach (array_keys($decoded) as $index) {
        echo /*DECODED*/$index;
    }
}
"#;
    assert_marked_types(content, &[("KEY", r"'~\\n~'|'~\\r~'"), ("DECODED", "8")]);
}

/// A key type nobody wrote down is benevolent: `int|string` here is PHP's
/// whole key domain standing in for an unknown, not a union the array
/// declared, so holding a call to both branches of it is a false positive.
#[test]
fn an_unknown_foreach_key_satisfies_a_single_branch_parameter() {
    let content = r#"<?php
declare(strict_types=1);

function takesString(string $s): void {}

function probe(array $bare): void
{
    foreach ($bare as $key => $value) {
        takesString($key);
        echo $value;
    }
}

/** @param int|string $declared */
function spelledOut($declared): void
{
    takesString($declared);
}
"#;
    let backend = create_test_backend_with_full_stubs();
    let uri = "file:///benevolent_foreach_key.php";
    backend.update_ast(uri, content);
    let mut diagnostics = Vec::new();
    backend.collect_argument_type_diagnostics(uri, content, &mut diagnostics);
    let messages: Vec<String> = diagnostics
        .into_iter()
        .map(|d| format!("{}: {}", d.range.start.line, message_text(&d.message)))
        .collect();
    assert!(
        messages.iter().any(|m| m.starts_with("16:")),
        "a declared `int|string` still has to satisfy both branches: {messages:?}"
    );
    assert!(
        !messages.iter().any(|m| m.starts_with("8:")),
        "an unknown foreach key must not be held to both branches: {messages:?}"
    );
}

/// A docblock that names only a value type (`mixed[]`, `T[]`, `array<T>`)
/// leaves the keys open, so iterating one binds the whole key domain PHP
/// allows rather than the `int` half of it. `list<T>` does promise `int`
/// keys, and a spelled-out key type is reported verbatim.
#[test]
fn foreach_over_an_open_key_domain_binds_the_whole_key_domain() {
    let content = r#"<?php
class Tag {}

/**
 * @param mixed[] $config
 * @param Tag[] $tags
 * @param array<Tag> $open
 * @param non-empty-array<Tag> $filled
 * @param list<Tag> $sequential
 * @param array<string, Tag> $named
 */
function probe(
    array $config,
    array $tags,
    array $open,
    array $filled,
    array $sequential,
    array $named,
): void {
    foreach ($config as $type => $ignoredA) {
        echo /*SHORTHAND_MIXED*/$type;
    }
    foreach ($tags as $tagKey => $ignoredB) {
        echo /*SHORTHAND*/$tagKey;
    }
    foreach ($open as $openKey => $ignoredC) {
        echo /*OPEN*/$openKey;
    }
    foreach ($filled as $filledKey => $ignoredD) {
        echo /*FILLED*/$filledKey;
    }
    foreach ($sequential as $listKey => $ignoredE) {
        echo /*LIST*/$listKey;
    }
    foreach ($named as $namedKey => $ignoredF) {
        echo /*NAMED*/$namedKey;
    }
}
"#;
    assert_marked_types(
        content,
        &[
            ("SHORTHAND_MIXED", "int|string"),
            ("SHORTHAND", "int|string"),
            ("OPEN", "int|string"),
            ("FILLED", "int|string"),
            ("LIST", "int<0, max>"),
            ("NAMED", "string"),
        ],
    );
}

/// The whole-key-domain union an open key domain binds is invented rather
/// than declared, so a single branch of it satisfies a parameter — and an
/// `is_int` guard still narrows the survivor to the other branch.
#[test]
fn an_open_key_domain_foreach_key_is_benevolent_but_narrowable() {
    let content = r#"<?php
declare(strict_types=1);

function takesString(string $s): void {}

/**
 * @param mixed[] $config
 * @param mixed[] $guarded
 */
function probe(array $config, array $guarded): void
{
    foreach ($config as $type => $value) {
        takesString($type);
        echo $value;
    }
    foreach ($guarded as $key => $value) {
        if (is_int($key)) {
            continue;
        }
        echo /*NARROWED*/$key;
        takesString($key);
    }
}
"#;
    let backend = create_test_backend_with_full_stubs();
    let uri = "file:///open_key_domain_foreach.php";
    backend.update_ast(uri, content);
    assert_eq!(
        type_at_marker(&backend, uri, content, "NARROWED"),
        "string",
        "an `is_int` guard has to narrow the survivor path"
    );
    let mut diagnostics = Vec::new();
    backend.collect_argument_type_diagnostics(uri, content, &mut diagnostics);
    let messages: Vec<String> = diagnostics
        .into_iter()
        .map(|d| format!("{}: {}", d.range.start.line, message_text(&d.message)))
        .collect();
    assert!(
        messages.is_empty(),
        "an open key domain must not be held to both branches: {messages:?}"
    );
}

/// Collecting an invented union into an array keeps its leniency: the
/// element type of the array is still the union nobody wrote, so a declared
/// element type that covers one branch of it is satisfied. A member the code
/// did spell out is enforced as usual, whichever side contributed it.
#[test]
fn a_benevolent_element_keeps_its_leniency_inside_a_container() {
    let content = r#"<?php
declare(strict_types=1);

/**
 * @param mixed[] $config
 * @return string[]
 */
function appended(array $config): array
{
    $out = [];
    foreach ($config as $key => $value) {
        $out[] = $key;
    }
    return $out;
}

/**
 * @param mixed[] $config
 * @return string[]
 */
function keyed(array $config): array
{
    $out = [];
    foreach ($config as $key => $value) {
        $out[$key] = $key;
    }
    return $out;
}

/**
 * @param mixed[] $config
 * @return string[]
 */
function alsoSpelledOut(array $config): array
{
    $out = [];
    foreach ($config as $key => $value) {
        $out[] = $key;
        $out[] = 5;
    }
    return $out;
}

/**
 * @param array<string, int> $config
 * @return string[]
 */
function declaredElement(array $config): array
{
    $out = [];
    foreach ($config as $key => $value) {
        $out[] = $value;
    }
    return $out;
}
"#;
    let backend = create_test_backend_with_full_stubs();
    let uri = "file:///benevolent_container_element.php";
    backend.update_ast(uri, content);
    let mut diagnostics = Vec::new();
    backend.collect_return_type_diagnostics(uri, content, &mut diagnostics);
    let messages: Vec<String> = diagnostics
        .into_iter()
        .map(|d| message_text(&d.message).to_string())
        .collect();
    assert!(
        messages.iter().any(|m| m.contains("list<int|string>")),
        "a spelled-out `int` beside the invented union is still enforced: {messages:?}"
    );
    assert!(
        messages.iter().any(|m| m.contains("list<int>")),
        "an element the docblock declared is still enforced: {messages:?}"
    );
    assert_eq!(
        messages.len(),
        2,
        "an array collected out of open key-domain keys must not be reported: {messages:?}"
    );
}

/// The *key* position of a collected array keeps its leniency too, not just
/// the value beside it. Writing an unknown key into an accumulator and
/// reading it back out again is the same key it always was, so holding the
/// read to both branches reports a call the write itself does not.
#[test]
fn a_benevolent_key_keeps_its_leniency_inside_a_container() {
    let content = r#"<?php
declare(strict_types=1);

function takesInt(int $i): void {}

function collected(array $bare): void
{
    $out = [];
    foreach ($bare as $key => $value) {
        takesInt($key);
        $out[$key] = $value;
    }
    foreach ($out as $collectedKey => $collectedValue) {
        takesInt($collectedKey);
        echo $collectedValue;
    }
}

/** @param array<string, int> $declared */
function declaredKey(array $declared): void
{
    $out = [];
    foreach ($declared as $key => $value) {
        $out[$key] = $value;
    }
    foreach ($out as $collectedKey => $collectedValue) {
        takesInt($collectedKey);
        echo $collectedValue;
    }
}
"#;
    let backend = create_test_backend_with_full_stubs();
    let uri = "file:///benevolent_container_key.php";
    backend.update_ast(uri, content);
    let mut diagnostics = Vec::new();
    backend.collect_argument_type_diagnostics(uri, content, &mut diagnostics);
    let messages: Vec<String> = diagnostics
        .into_iter()
        .map(|d| format!("{}: {}", d.range.start.line, message_text(&d.message)))
        .collect();
    assert!(
        messages.iter().any(|m| m.starts_with("26:")),
        "a key the docblock declared `string` is still enforced: {messages:?}"
    );
    assert_eq!(
        messages.len(),
        1,
        "an unknown key must stay lenient through being collected: {messages:?}"
    );
}

/// An array the walk watched being built inside a loop keeps its element
/// type when a later iteration reads it back through a destructuring
/// `foreach`. The first walk of the outer loop reaches the inner `foreach`
/// before anything has been written to the accumulator, and the element
/// types that walk cannot resolve used to be unioned into the accumulator
/// for good, so the tuple slots came back `mixed` however many times the
/// loop was re-walked.
#[test]
fn a_loop_carried_tuple_slot_keeps_the_type_the_write_put_there() {
    let content = r#"<?php
class Trin
{
    public function and(Trin $other): Trin { return $this; }
}
class Ty
{
    public function isConstant(): bool { return true; }
}

function makeTrin(): Trin { return new Trin(); }

/** @param list<Ty> $inputs */
function build(array $inputs): void
{
    $offsetTypes = [];
    foreach ($inputs as $input) {
        if ($input->isConstant()) {
            $offsetTypes['k'] = [makeTrin(), $input];
        } else {
            foreach ($offsetTypes as $key => [$carried, $value]) {
                echo /*CARRIED*/$carried->foo;
                $offsetTypes[$key] = [$carried->and(makeTrin()), $input];
            }
        }
    }

    foreach ($offsetTypes as $key => [$hasOffsetValue, $offsetType]) {
        echo /*SLOT_ZERO*/$hasOffsetValue->foo;
        echo /*SLOT_ONE*/$offsetType->foo;
    }
}
"#;
    assert_marked_types(
        content,
        &[
            ("CARRIED", "Trin"),
            ("SLOT_ZERO", "Trin"),
            ("SLOT_ONE", "Ty"),
        ],
    );
}

/// A write through a written-out index updates that one slot of a
/// tuple-style shape. Folding it into the generic key/value pair instead
/// unioned every slot together, so reading any single slot back gave the
/// union of all of them.
#[test]
fn a_write_to_one_tuple_slot_leaves_the_others_alone() {
    let content = r#"<?php
class Expr {}
class Term {}

/** @param list<Term> $terms
 *  @param list<Term> $more
 *  @return list<Term> */
function conjoin(array $terms, array $more): array { return $terms; }

/**
 * @param list<Expr> $nodes
 * @param list<Term> $terms
 */
function merge(array $nodes, array $terms, string $key): void
{
    $alternatives = [];
    foreach ($nodes as $node) {
        if (!isset($alternatives[$key])) {
            $alternatives[$key] = [$node, $terms];
            continue;
        }
        $alternatives[$key][1] = conjoin($alternatives[$key][1], $terms);
    }

    // Indexing straight through both dimensions has to select the slot
    // rather than union the tuple together.
    $slotZero = $alternatives[$key][0];
    echo /*SLOT_ZERO*/$slotZero->foo;
    $slotOne = $alternatives[$key][1];
    echo count(/*SLOT_ONE*/$slotOne);
}
"#;
    assert_marked_types(
        content,
        &[("SLOT_ZERO", "Expr"), ("SLOT_ONE", "list<Term>")],
    );
}

/// `isset($arr['k'])` on an array that may also be the empty `[]` proves
/// the key is there, so a member access on that offset resolves against
/// the value type. A guaranteed-miss alternative used to contribute
/// `mixed` to the offset's type, and `mixed` survives the null strip the
/// check exists to license, so the access was reported unresolvable.
#[test]
fn isset_on_a_possibly_empty_array_types_the_offset_it_guards() {
    let content = r#"<?php
class Ty {
    public function describe(): string { return ''; }
}

class Helper {
    /** @return array<string, ?Ty> */
    private function getOptions(bool $flag): array { return []; }

    public function probe(bool $hasOptions): string
    {
        $options = $hasOptions ? $this->getOptions($hasOptions) : [];
        if (isset($options['default'])) {
            $defaultType = $options['default'];
        } else {
            $defaultType = new Ty();
        }
        return $defaultType->describe();
    }
}
"#;
    let backend = create_test_backend_with_full_stubs();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///isset_possibly_empty.php";
    backend.update_ast(uri, content);
    let mut diagnostics = Vec::new();
    backend.collect_slow_diagnostics(uri, content, &mut diagnostics);
    let unresolved: Vec<String> = diagnostics
        .into_iter()
        .filter(|d| {
            d.code
                .as_ref()
                .is_some_and(|c| matches!(c, Code::String(s) if s == "unresolved_member_access"))
        })
        .map(|d| message_text(&d.message).to_string())
        .collect();
    assert!(
        unresolved.is_empty(),
        "the guarded offset resolves to Ty: {unresolved:?}"
    );
}

/// A loop over an array's own keys that writes the element at each key
/// rewrites every element, whether the loop ran or not: an empty array
/// has no elements left behind to contradict the claim. The walker used
/// to join the post-loop element type with the pre-loop one instead, as
/// it would for a loop that might skip some keys. Writing entries the
/// array already has does not make it non-empty, since the loop may not
/// have run at all.
#[test]
fn foreach_over_array_keys_rewrites_every_element() {
    let content = r#"<?php
/**
 * @param array<string, array{string, bool, string}> $pairs
 */
function add_flag(array $pairs): void {
    foreach (array_keys($pairs) as $cn) {
        $pairs[$cn][3] = ['I'];
    }
    echo /*PAIRS*/$pairs;
}
"#;
    assert_marked_types(
        content,
        &[(
            "PAIRS",
            "array<string, array{string, bool, string, array{'I'}}>",
        )],
    );
}

/// Same as above, iterating the array's keys via `$key => $_` instead of
/// `array_keys()`.
#[test]
fn foreach_key_value_rewrites_every_element() {
    let content = r#"<?php
/**
 * @param array<string, array{string, bool, string}> $pairs
 */
function add_flag(array $pairs): void {
    foreach ($pairs as $cn => $_) {
        $pairs[$cn][3] = ['I'];
    }
    echo /*PAIRS*/$pairs;
}
"#;
    assert_marked_types(
        content,
        &[(
            "PAIRS",
            "array<string, array{string, bool, string, array{'I'}}>",
        )],
    );
}

/// A write through the key a `foreach` bound lands on an entry the array
/// already has, so a list stays a list. Reassigning the key, or letting the
/// value variable the nested loop walks gain a key of its own, ends that
/// promise, and the write goes back to possibly adding an entry.
#[test]
fn writes_through_a_foreach_key_keep_a_list() {
    let content = r#"<?php
/**
 * @param list<int> $list
 * @param list<int> $moved
 * @param array<string, list<int>> $grown
 */
function f(array $list, array $moved, array $grown): void {
    foreach ($list as $k => $v) {
        $list[$k] = $v + 1;
    }
    echo /*KEPT*/$list;

    foreach ($moved as $k => $v) {
        $k = $k + 10;
        $moved[$k] = $v;
    }
    echo /*MOVED*/$moved;

    foreach ($grown as $outer => $inner) {
        $inner[] = 1;
        foreach ($inner as $i => $_) {
            $grown[$outer][$i] = 2;
        }
    }
    echo /*GROWN*/$grown;
}
"#;
    assert_marked_types(
        content,
        &[
            ("KEPT", "list<int>"),
            // The join of the loop not running with it having added a key
            // in `int<10, max>`, which the list's own keys take in.
            ("MOVED", "array<int<0, max>, int>"),
            // The entry the write lands on may have gained a key, so it is
            // no longer known to be a list, though its keys are still
            // `int<0, max>`.
            ("GROWN", "array<string, array<int<0, max>, int>>"),
        ],
    );
}

/// Removing an entry from a list leaves a gap in its keys, while removing
/// something inside an entry leaves the list's own keys alone.
#[test]
fn unset_of_a_list_entry_drops_the_list_promise() {
    let content = r#"<?php
/**
 * @param list<array<string, string>> $inside
 * @param list<string> $entries
 */
function f(array $inside, array $entries, int $i): void {
    unset($inside[$i]['abc']);
    echo /*INSIDE*/$inside;
    unset($entries[$i]);
    echo /*ENTRIES*/$entries;
}
"#;
    assert_marked_types(
        content,
        &[
            ("INSIDE", "list<array<string, string>>"),
            ("ENTRIES", "array<int, string>"),
        ],
    );
}

/// `array<string, mixed>&array{at: Carbon}` is an open-ended array that has
/// at least `at`. Reading `at` yields the shape's answer, which every member
/// agrees with, rather than nothing. A shape is sealed, so a key read
/// dynamically can only address the entries it lists.
#[test]
fn an_offset_read_on_an_intersection_of_arrays_takes_the_shape_entry() {
    let content = r#"<?php
class Carbon {
    public function toIso8601String(): string { return ''; }
}

/**
 * @param array<string, mixed>&array{at: Carbon} $entry
 * @param array<string, int>&array{n: positive-int} $counts
 */
function f(array $entry, array $counts, string $k): string {
    $at = $entry['at'];
    $n = $counts['n'];
    $any = $counts[$k];
    echo /*AT*/$at, /*N*/$n, /*ANY*/$any;
    return $entry['at']->toIso8601String();
}
"#;
    assert_marked_types(
        content,
        &[
            ("AT", "Carbon"),
            ("N", "positive-int"),
            ("ANY", "positive-int"),
        ],
    );

    let backend = create_test_backend_with_full_stubs();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///intersection_offset.php";
    backend.update_ast(uri, content);
    let mut diagnostics = Vec::new();
    backend.collect_slow_diagnostics(uri, content, &mut diagnostics);
    let unresolved: Vec<String> = diagnostics
        .into_iter()
        .filter(|d| {
            d.code
                .as_ref()
                .is_some_and(|c| matches!(c, Code::String(s) if s == "unresolved_member_access"))
        })
        .map(|d| message_text(&d.message).to_string())
        .collect();
    assert!(
        unresolved.is_empty(),
        "the offset read resolves to Carbon: {unresolved:?}"
    );
}

/// A conditional append lands on every array the variable may hold by then,
/// so the path that skipped an earlier append and took a later one is kept.
/// An array that only adds an entry to another folds into it as an optional
/// trailing entry, and one holding another value at an index stays apart,
/// so each index keeps the values that can sit there on that path.
#[test]
fn conditional_appends_keep_every_path() {
    let content = r#"<?php
function f(bool $a, bool $b, bool $d): void {
    $c = [];
    if ($a) { $c[] = 1; }
    if ($b) { $c[] = 2; }
    echo /*TWO*/$c;
    if (count($c) === 1) {
        echo /*ONE*/$c;
    }
    if ($d) { $c[] = 3; }
    echo /*THREE*/$c;
}
"#;
    assert_marked_types(
        content,
        &[
            ("TWO", "array{}|array{2}|array{1, 1?: 2}"),
            ("ONE", "array{2}|array{1}"),
            (
                "THREE",
                "array{}|array{3}|array{1, 1?: 2|3, 2?: 3}|array{2, 1?: 3}",
            ),
        ],
    );
}

/// Casting an object of a final class, or one just built with `new`, gives
/// its instance properties keyed the way PHP stores them: public ones by
/// name, protected and private ones under PHP's mangled names, including a
/// parent's private properties. Any other object of a class that may be
/// extended could hold more.
#[test]
fn casting_a_final_object_gives_its_properties() {
    let content = r#"<?php
abstract class Base
{
    private int $secret = 1;
    protected string $shared = '';
}

final class Foo extends Base
{
    public static int $count = 0;
    public bool $abc = false;
    /** @var 'def'|'ghi' */
    public string $def = 'def';
    private ?int $own = null;
}

class Open
{
    public int $a = 0;
}

/** @template T */
final class Box
{
    /** @param T $value */
    public function __construct(public mixed $value) {}
}

final class Oops extends \RuntimeException
{
    public int $extra = 0;
}

/** @param Box<int> $box */
function f(Foo $foo, Open $open, Box $box, Oops $oops): void {
    $plain = (array) new Foo();
    echo /*FINAL*/$plain;
    $open = (array) $open;
    echo /*OPEN*/$open;
    $built = (array) new Open();
    echo /*BUILT*/$built;
    $boxed = (array) $box;
    echo /*BOXED*/$boxed;
    $thrown = (array) $oops;
    echo /*THROWN*/$thrown;
}
"#;
    assert_marked_types(
        content,
        &[
            (
                "FINAL",
                "array{abc: bool, def: 'def'|'ghi', '\0Foo\0own': ?int, '\0*\0shared': string, '\0Base\0secret': int}",
            ),
            ("OPEN", "array"),
            ("BUILT", "array{a: int}"),
            ("BOXED", "array{value: int}"),
            ("THROWN", "array"),
        ],
    );
}

/// The array functions that rewrite an array passed by reference rewrite a
/// property passed to them the same way they rewrite a variable.
#[test]
fn array_functions_rewrite_a_property_passed_by_reference() {
    let content = r#"<?php
final class Bag
{
    /** @var array<int, int> */
    public array $items = [];
    /** @var array<string, string> */
    public static array $names = [];

    public function splice(): void {
        array_splice($this->items, 0, 0, [1]);
        $read = $this->items;
        echo /*SPLICE*/$read;
    }

    public function push(): void {
        array_push($this->items, 'a');
        $read = $this->items;
        echo /*PUSH*/$read;
    }

    public function sorted(): void {
        sort(self::$names);
        $read = self::$names;
        echo /*SORT*/$read;
    }

    public function shift(): void {
        array_shift($this->items);
        $read = $this->items;
        echo /*SHIFT*/$read;
    }
}
"#;
    assert_marked_types(
        content,
        &[
            ("SPLICE", "non-empty-list<int>"),
            ("PUSH", "non-empty-array<int, int|'a'>"),
            ("SORT", "list<string>"),
            ("SHIFT", "array<int, int>"),
        ],
    );
}

/// A write below an entry recorded on its own (`$meta[$key] = []`) updates
/// that entry the way it updates the array, so a loop that appends to it
/// sees what the earlier passes appended, and so does the code after it.
#[test]
fn a_nested_write_in_a_loop_updates_the_entry_it_writes_through() {
    let content = r#"<?php
/** @param list<array{name: string}> $helpers */
function f(array $rows, array $helpers, string $key, string $ns): void {
    $meta = [];
    $meta[$key] = [];
    foreach ($rows as $value) {
        $seen = $meta[$key];
        echo /*INSIDE*/$seen;
        $meta[$key][] = (string) $value;
    }
    $after = $meta[$key];
    echo /*AFTER*/$after;

    $files = [];
    $files[$ns] = [];
    foreach ($helpers as $helper) {
        $files[$ns][$helper['name']] = $helper;
    }
    $written = $files[$ns];
    echo /*WRITTEN*/$written;
}
"#;
    assert_marked_types(
        content,
        &[
            ("INSIDE", "list<string>"),
            ("AFTER", "list<string>"),
            ("WRITTEN", "array<string, array{name: string}>"),
        ],
    );
}

/// A property the loop body assigns below a read of it still holds its
/// declared type on the first pass, so the read is not answered with the
/// value a later pass would see alone.
#[test]
fn a_property_written_later_in_a_loop_body_is_read_as_declared() {
    let content = r#"<?php
class Cursor { public ?int $position = null; }

/** @param list<int> $rows */
function f(Cursor $cursor, array $rows): void {
    foreach ($rows as $row) {
        $before = $cursor->position;
        echo /*BEFORE*/$before;
        $cursor->position = $row;
    }
}
"#;
    assert_marked_types(content, &[("BEFORE", "?int")]);
}

/// Generic arrays meeting at a join become one array of the keys and
/// values of both, non-empty and a list only when both are.
#[test]
fn generic_arrays_join_into_one_array() {
    let content = r#"<?php
/**
 * @param array<int, string> $a
 * @param non-empty-array<int, int> $b
 * @param list<string> $l
 * @param array<string, int> $s
 * @param non-empty-list<int> $n
 */
function f(array $a, array $b, array $l, array $s, array $n): void {
    $either = rand(0, 1) ? $a : $b;
    echo /*TERNARY*/$either;
    if (rand(0, 1)) {
        $joined = $l;
    } else {
        $joined = $s;
    }
    echo /*JOINED*/$joined;
    $lists = rand(0, 1) ? $l : $n;
    echo /*LISTS*/$lists;
}
"#;
    assert_marked_types(
        content,
        &[
            ("TERNARY", "array<int, string|int>"),
            ("JOINED", "array<int<0, max>|string, string|int>"),
            ("LISTS", "list<string|int>"),
        ],
    );
}

/// An append whose value has no type still records the keys it adds below
/// other keys, with `mixed` where nothing was held yet, and keeps the
/// element type of a list that already holds one.
#[test]
fn an_untyped_append_keeps_the_write() {
    let content = r#"<?php
class User {}
function untyped($row) {}
/**
 * @param list<array{id: int}> $rows
 * @param list<User> $users
 */
function f(array $rows, array $users): void {
    $changes = [];
    foreach ($rows as $row) {
        $changes[$row['id']]['add'][] = untyped($row);
    }
    echo /*NESTED*/$changes;
    $users[] = untyped(1);
    echo /*TYPED*/$users;
}
"#;
    assert_marked_types(
        content,
        &[
            ("NESTED", "array<int, array{add: non-empty-list<mixed>}>"),
            ("TYPED", "non-empty-list<User>"),
        ],
    );
}

/// `array_shift()` and `array_pop()` on a union of shapes remove an entry
/// from whichever shape the array is.
#[test]
fn removing_an_end_of_a_union_of_shapes_removes_it_from_each() {
    let content = r#"<?php
/** @param array{1, 2, 3}|array{2, 3} $a */
function f(array $a, array $b): void {
    array_shift($a);
    echo /*SHIFTED*/$a;
    /** @var array{'x', 'y'}|array{'z'} $b */
    array_pop($b);
    echo /*POPPED*/$b;
}
"#;
    assert_marked_types(
        content,
        &[
            ("SHIFTED", "array{2, 3}|array{3}"),
            ("POPPED", "array{'x'}|array{}"),
        ],
    );
}

/// A proven offset makes the array non-empty, and a write at the index
/// after it keeps a list a list.
#[test]
fn an_isset_offset_makes_the_list_non_empty_and_keeps_the_next_write_a_list() {
    let content = r#"<?php
/** @param list<int> $list */
function f(array $list, int $i): void {
    if (isset($list[$i])) {
        echo /*CHECKED*/$list;
        $list[$i + 1] = 21;
        echo /*WRITTEN*/$list;
    }
    echo /*AFTER*/$list;
    $list[count($list)] = 1;
    echo /*COUNTED*/$list;
}
"#;
    assert_marked_types(
        content,
        &[
            ("CHECKED", "non-empty-list<int>"),
            ("WRITTEN", "non-empty-list<int>"),
            ("AFTER", "list<int>"),
            ("COUNTED", "non-empty-list<int>"),
        ],
    );
}

/// A variable holding an array's `count()` or a string's `strlen()` stands
/// for whether it is empty until either is written again.
#[test]
fn a_length_held_in_a_variable_narrows_what_it_measured() {
    let content = r#"<?php
/** @return list<int> */
function other(): array { return []; }
/** @param list<int> $list */
function f(array $list, string $s): void {
    $count = count($list);
    if ($count > 0) {
        echo /*NON_EMPTY*/$list;
    } else {
        echo /*EMPTY*/$list;
    }
    $length = strlen($s);
    if ($length !== 0) {
        echo /*STRING*/$s;
    }
    $count = count($list);
    $list = other();
    if ($count > 0) {
        echo /*REASSIGNED*/$list;
    }
}
/** @param list<int> $list */
function g(array $list): void {
    $count = count($list);
    $count++;
    if ($count > 0) {
        echo /*INCREMENTED*/$list;
    }
    $size = count($list);
    [$size] = [0];
    if ($size === 0) {
        echo /*DESTRUCTURED*/$list;
    }
}
"#;
    assert_marked_types(
        content,
        &[
            ("NON_EMPTY", "non-empty-list<int>"),
            ("EMPTY", "array{}"),
            ("STRING", "non-empty-string"),
            ("REASSIGNED", "list<int>"),
            ("INCREMENTED", "list<int>"),
            ("DESTRUCTURED", "list<int>"),
        ],
    );
}

/// A write that breaks a list's key order leaves an array keyed by the
/// range covering the list's keys and the written one.
#[test]
fn a_write_that_breaks_a_list_keeps_the_range_of_its_keys() {
    let content = r#"<?php
/** @param list<int> $list */
function f(array $list, int $i): void {
    if (isset($list[$i])) {
        echo /*INDEX*/$i;
        $list[$i + 2] = 21;
        echo /*PAST*/$list;
    }
}
/** @param list<int> $list */
function g(array $list): void {
    $list[-1] = 5;
    echo /*NEGATIVE*/$list;
}
/** @param non-empty-list<int> $items */
function h(array $items): void {
    foreach ($items as $index => $item) {
        $index++;
        $items[$index] = 1;
    }
    echo /*LOOP*/$items;
}
"#;
    assert_marked_types(
        content,
        &[
            ("INDEX", "int<0, max>"),
            ("PAST", "non-empty-array<int<0, max>, int>"),
            ("NEGATIVE", "non-empty-array<int<-1, max>, int>"),
            ("LOOP", "non-empty-array<int<0, max>, int>"),
        ],
    );
}

/// An index a check proved the list holds is written in place, so the
/// list stays a list.
#[test]
fn a_write_through_a_proven_index_keeps_a_list_a_list() {
    let content = r#"<?php
/** @param list<string> $items */
function f(array $items, $needle): void {
    for ($i = 0; $i < count($items); $i++) {
        $items[$i] = 'x';
    }
    echo /*LOOP*/$items;
    if (array_key_exists($needle, $items)) {
        $items[$needle] = 'y';
    }
    echo /*KEY*/$items;
}
/** @param list<?string> $items */
function g(array $items, int $k): void {
    if (array_key_exists($k, $items)) {
        $items[$k] = null;
        echo /*NULLABLE*/$items;
    }
}
"#;
    assert_marked_types(
        content,
        &[
            ("LOOP", "list<string>"),
            ("KEY", "list<string>"),
            ("NULLABLE", "non-empty-list<string|null>"),
        ],
    );
}

/// `isset()` on a nested offset proves every level it goes through holds
/// an entry, and a write below the proven keys keeps each level a list.
#[test]
fn a_nested_isset_narrows_each_level() {
    let content = r#"<?php
/** @param list<list<int>> $nested */
function f(array $nested, int $i, int $j): void {
    if (isset($nested[$i][$j])) {
        $inner = $nested[$i];
        echo /*INNER*/$inner;
        $nested[$i][$j] = 21;
        echo /*WRITTEN*/$nested;
    }
    echo /*AFTER*/$nested;
}
"#;
    assert_marked_types(
        content,
        &[
            ("INNER", "non-empty-list<int>"),
            ("WRITTEN", "non-empty-list<list<int>>"),
            ("AFTER", "list<list<int>>"),
        ],
    );
}

/// Destructuring into a variable replaces its value, so what a check proved
/// about the old one, through it or held by it, goes with it.
#[test]
fn destructuring_into_a_variable_forgets_what_was_proved_about_it() {
    let content = r#"<?php
class Opened { public int $id = 1; }
class Closed { public bool $clean = true; }
/** @return array{int, list<Opened|Closed>} */
function receive(): array { return [0, []]; }
function f(): void {
    [, $events] = receive();
    assert($events[0] instanceof Opened);
    [, $events] = receive();
    assert($events[0] instanceof Closed);
    $event = $events[0];
    echo /*EVENT*/$event;
}
"#;
    assert_marked_types(content, &[("EVENT", "Closed")]);
}

/// A shape whose entries are all optional can still promise one of them is
/// there, from its declaration or from a check that rules out the empty
/// array, and the promise lets a `foreach` over it know its body runs.
#[test]
fn a_shape_of_optional_entries_can_promise_one_of_them() {
    let content = r#"<?php
/**
 * @param non-empty-array{a?: int, b?: string} $shape
 * @param array{a?: int, b?: string} $maybe
 */
function f(array $shape, array $maybe): void {
    echo /*DECLARED*/$shape;
    $last = null;
    foreach ($shape as $value) {
        $last = $value;
    }
    echo /*RAN*/$last;
    if ($maybe) {
        echo /*TRUTHY*/$maybe;
    }
    if (count($maybe) > 0) {
        echo /*COUNTED*/$maybe;
    }
    echo /*AFTER*/$maybe;
}
"#;
    assert_marked_types(
        content,
        &[
            ("DECLARED", "non-empty-array{a?: int, b?: string}"),
            ("RAN", "int|string"),
            ("TRUTHY", "non-empty-array{a?: int, b?: string}"),
            ("COUNTED", "non-empty-array{a?: int, b?: string}"),
            ("AFTER", "array{a?: int, b?: string}"),
        ],
    );
}

/// A write below a key that may add an entry leaves the entries it does not
/// name as they were, and the entry it creates holds only what it wrote.
/// The entry the write went through is the one a read of the same offset
/// gives back.
#[test]
fn a_write_below_a_new_key_leaves_the_other_entries_alone() {
    let content = r#"<?php
/** @param array<int, array{add: list<string>}> $changes */
function f(array $changes, int $id): void {
    $changes[$id]['del'][] = 'x';
    echo /*CHANGES*/$changes;
    $entry = $changes[$id];
    echo /*ENTRY*/$entry;
}
/**
 * @param list<int> $first
 * @param list<int> $second
 */
function g(array $first, array $second): void {
    $groups = [];
    foreach ($first as $id) {
        $groups[$id]['first'][] = $id;
    }
    foreach ($second as $id) {
        $groups[$id]['second'][] = $id;
    }
    echo /*GROUPS*/$groups;
}
"#;
    assert_marked_types(
        content,
        &[
            (
                "CHANGES",
                "non-empty-array<int, non-empty-array{add?: list<string>, del?: array{'x'}}>",
            ),
            ("ENTRY", "array{add?: list<string>, del: array{'x'}}"),
            (
                "GROUPS",
                "array<int, non-empty-array{first?: non-empty-list<int>, second?: non-empty-list<int>}>",
            ),
        ],
    );
}

/// A conditional write below a key leaves the path that made it with a
/// nested shape holding one key more than the path that skipped it, which is
/// one shape with that key optional, not two shapes of the array around it.
/// So an array filled below several keys by one `if` after another stays one
/// shape, however many there are.
#[test]
fn conditional_writes_below_several_keys_keep_one_shape() {
    let content = r#"<?php
function f(bool $c): void {
    $form = ['x' => ['k' => 0], 'y' => ['k' => 0]];
    if ($c) { $form['x']['a'] = 1; $form['y']['b'] = 's'; }
    echo /*ONE*/$form;
}
function g(bool $c1, bool $c2, bool $c3, bool $c4, bool $c5, bool $c6, bool $c7, bool $c8): void {
    $form = ['x' => ['k' => 0], 'y' => ['k' => 0]];
    if ($c1) { $form['x']['a1'] = 1; $form['y']['b1'] = 's'; }
    if ($c2) { $form['x']['a2'] = 1; $form['y']['b2'] = 's'; }
    if ($c3) { $form['x']['a3'] = 1; $form['y']['b3'] = 's'; }
    if ($c4) { $form['x']['a4'] = 1; $form['y']['b4'] = 's'; }
    if ($c5) { $form['x']['a5'] = 1; $form['y']['b5'] = 's'; }
    if ($c6) { $form['x']['a6'] = 1; $form['y']['b6'] = 's'; }
    if ($c7) { $form['x']['a7'] = 1; $form['y']['b7'] = 's'; }
    if ($c8) { $form['x']['a8'] = 1; $form['y']['b8'] = 's'; }
    echo /*EIGHT*/$form;
}
function h(bool $c): void {
    $form = ['x' => ['k' => 0, 'a' => 1], 'y' => ['k' => 0, 'b' => 's']];
    if ($c) { $form = ['x' => ['k' => 0], 'y' => ['k' => 0]]; }
    echo /*FEWER*/$form;
}
"#;
    assert_marked_types(
        content,
        &[
            (
                "ONE",
                "array{x: array{k: 0, a?: 1}, y: array{k: 0, b?: 's'}}",
            ),
            (
                "EIGHT",
                "array{x: array{k: 0, a1?: 1, a2?: 1, a3?: 1, a4?: 1, a5?: 1, a6?: 1, a7?: 1, a8?: 1}, y: array{k: 0, b1?: 's', b2?: 's', b3?: 's', b4?: 's', b5?: 's', b6?: 's', b7?: 's', b8?: 's'}}",
            ),
            (
                "FEWER",
                "array{x: array{k: 0, a?: 1}, y: array{k: 0, b?: 's'}}",
            ),
        ],
    );
}

/// A write through an entry an earlier write on the same path went through
/// completes that entry, at every level, so building one key by key leaves
/// it holding every key it was given.
#[test]
fn a_write_through_an_entry_built_on_the_same_path_completes_it() {
    let content = r#"<?php
/** @return list<array{a: string, b: int, x: int, y: string}> */
function rows(): array { return []; }
function f(int $i, int $j): void {
    $array = [];
    $array[$i][$j]['bar'] = 1;
    $array[$i][$j]['baz'] = 2;
    echo /*DIRECT*/$array;
    $result = [];
    foreach (rows() as $row) {
        $result[$row['a']][$row['b']]['x'] = $row['x'];
        $result[$row['a']][$row['b']]['y'] = $row['y'];
    }
    echo /*LOOP*/$result;
}
"#;
    assert_marked_types(
        content,
        &[
            (
                "DIRECT",
                "non-empty-array<int, non-empty-array<int, array{bar: 1, baz: 2}>>",
            ),
            (
                "LOOP",
                "array<string, non-empty-array<int, array{x: int, y: string}>>",
            ),
        ],
    );
}

/// PHP keeps an array's next free index when `unset()` removes an entry, so
/// an append afterwards lands past the removed entry rather than in its
/// place, whatever other writes come between.
#[test]
fn an_append_after_unset_lands_past_the_removed_entry() {
    let content = r#"<?php
function f(int $i): void {
    $last = [1, 2, 3];
    unset($last[2]);
    $last[] = 4;
    echo /*LAST*/$last;
    $keyed = [1, 2, 3];
    unset($keyed[2]);
    $keyed['x'] = 'y';
    $keyed[] = 4;
    echo /*KEYED*/$keyed;
    $any = [1, 2, 3];
    unset($any[$i]);
    $any[] = 4;
    echo /*ANY*/$any;
    $refilled = [1, 2, 3];
    unset($refilled[2]);
    $refilled[2] = 9;
    $refilled[] = 4;
    echo /*REFILLED*/$refilled;
    $values = [1, 2, 3];
    unset($values[2]);
    $values = array_values($values);
    $values[] = 4;
    echo /*VALUES*/$values;
}
"#;
    assert_marked_types(
        content,
        &[
            ("LAST", "array{1, 2, 3: 4}"),
            ("KEYED", "array{1, 2, x: 'y', 3: 4}"),
            ("ANY", "array{0?: 1, 1?: 2, 2?: 3, 3: 4}"),
            ("REFILLED", "array{1, 2, 9, 4}"),
            ("VALUES", "array{1, 2, 4}"),
        ],
    );
}

/// No element can follow a `PHP_INT_MAX` key, since PHP has no next
/// integer to give it.  Working out the next key must not overflow.
#[test]
fn an_element_after_the_largest_int_key_does_not_overflow() {
    let content = r#"<?php
/** @return array<int, int> */
function implicitAfterMax(): array
{
    return [9223372036854775807 => 1, 2];
}

function byReference(int $x): void
{
    $a = [9223372036854775807 => 1, &$x];
    echo count($a);
    $b = [9223372036854775806 => 1, &$x];
    echo /*BELOW*/$b;
}
"#;
    assert_marked_types(
        content,
        &[(
            "BELOW",
            "array{9223372036854775806: 1, 9223372036854775807: int}",
        )],
    );
    let backend = create_test_backend_with_full_stubs();
    let uri = "file:///array_key_types.php";
    backend.update_ast(uri, content);
    let mut diagnostics = Vec::new();
    backend.collect_slow_diagnostics(uri, content, &mut diagnostics);
}

/// A bool, a float or `null` names the key PHP casts it to, whether the
/// array is read, written, unset or destructured through it.
#[test]
fn keys_php_casts_name_the_entry_they_are_stored_under() {
    let content = r#"<?php
/** @param list<array{0: 'zero', 1: 'one', '': 'none'}> $rows */
function cast_keys(array $rows, bool $flag): void {
    $row = [0 => 'zero', 1 => 'one', '' => 'none'];
    $true = $row[true];
    $float = $row[1.9];
    $null = $row[null];
    $either = $row[$flag];
    echo /*TRUE*/$true, /*FLOAT*/$float, /*NULL*/$null, /*EITHER*/$either;

    $written = [];
    $written[null] = 'a';
    $written[false] = 'b';
    echo /*WRITTEN*/$written;

    $unset = $row;
    unset($unset[true], $unset[null]);
    echo /*UNSET*/$unset;

    foreach ($rows as [null => $none, true => $one]) {
        echo /*NONE*/$none, /*ONE*/$one;
    }
}
"#;
    assert_marked_types(
        content,
        &[
            ("TRUE", "'one'"),
            ("FLOAT", "'one'"),
            ("NULL", "'none'"),
            ("EITHER", "'zero'|'one'"),
            ("WRITTEN", "array{'': 'a', 'b'}"),
            ("UNSET", "array{0: 'zero'}"),
            ("NONE", "'none'"),
            ("ONE", "'one'"),
        ],
    );
}

/// A destructuring target that is an array element is written as `$a['k'] = …`
/// writes it, at any depth, by position or by key.
#[test]
fn destructuring_into_an_array_element_updates_the_array() {
    let content = r#"<?php
function elements(int $n): void
{
    $keyed = ['k' => 1];
    [$keyed['k']] = ['s'];
    echo /*KEYED*/$keyed;

    $added = ['k' => 1];
    ['x' => $added['n']['m'], 'y' => $rest] = ['x' => true, 'y' => 2];
    echo /*ADDED*/$added;

    $nested = [];
    [[$nested['a']], list($nested['b'])] = [[1], ['s']];
    echo /*NESTED*/$nested;

    $appended = [];
    [$appended[], $appended[]] = [1, 's'];
    echo /*APPENDED*/$appended;

    $deep = [];
    [$deep['l'][]] = ['s'];
    echo /*DEEP*/$deep;

    $i = 0;
    $stepped = [];
    [$stepped[$i++], $stepped[$i++]] = ['a', 'b'];
    echo /*STEPPED*/$stepped;

    $swap = [1, 's'];
    [$swap[0], $swap[1]] = [$swap[1], $swap[0]];
    echo /*SWAP*/$swap;
}
"#;
    assert_marked_types(
        content,
        &[
            ("KEYED", "array{k: 's'}"),
            ("ADDED", "array{k: 1, n: array{m: true}}"),
            ("NESTED", "array{a: 1, b: 's'}"),
            ("APPENDED", "array{1, 's'}"),
            ("DEEP", "array{l: array{'s'}}"),
            ("STEPPED", "array{'a', 'b'}"),
            ("SWAP", "array{'s', 1}"),
        ],
    );
}

/// The element is written whatever the value turns out to be, so one whose
/// type nothing settles no longer holds the old value.
#[test]
fn destructuring_an_unknown_value_into_an_array_element_forgets_the_old_one() {
    let content = r#"<?php
function unknown(): void
{
    $a = ['k' => 1];
    [$a['k']] = undefined_function();
    echo /*UNKNOWN*/$a;

    $b = ['k' => 1];
    [[$b['k']]] = undefined_function();
    echo /*INNER*/$b;
}
"#;
    assert_marked_types(
        content,
        &[("UNKNOWN", "array{k: mixed}"), ("INNER", "array{k: mixed}")],
    );
}

/// A loop writing an array it also reads through a destructuring settles on
/// every value the passes leave there, and a `foreach` pattern writes its
/// element targets on each pass.
#[test]
fn destructuring_into_an_array_element_in_a_loop() {
    let content = r#"<?php
/** @param list<array{int, string}> $rows */
function loops(array $rows): void
{
    $a = ['n' => 0];
    while (rand(0, 1)) {
        [$a['n']] = [$a['n'] + 1];
    }
    echo /*COUNTED*/$a;

    $p = ['n' => 0];
    while (rand(0, 1)) {
        $p['n'] = $p['n'] + 1;
    }
    echo /*PLAIN*/$p;

    $names = [];
    foreach ($rows as [, $names[]]) {
    }
    echo /*NAMES*/$names;

    $last = ['id' => null];
    foreach ($rows as [$last['id']]) {
    }
    echo /*LAST*/$last;

    $whole = [];
    foreach ($rows as $whole['row']) {
        echo /*WHOLE*/$whole['row'];
    }
}

/** @param list<array{array{int, string}, bool}> $rows */
function nested(array $rows): void
{
    foreach ($rows as [[$id, $name], $flag]) {
        echo /*ID*/$id, /*NAME*/$name, /*FLAG*/$flag;
    }
}
"#;
    let backend = create_test_backend_with_full_stubs();
    let uri = "file:///destructured_loops.php";
    backend.update_ast(uri, content);
    let at = |marker| type_at_marker(&backend, uri, content, marker);
    assert_eq!(at("COUNTED"), at("PLAIN"));
    assert_eq!(at("PLAIN"), "array{n: 0}|array{n: int<1, max>}");
    assert_eq!(at("NAMES"), "list<string>");
    assert_eq!(at("LAST"), "array{id: null}|array{id: int}");
    assert_eq!(at("WHOLE"), "array{row: array{int, string}}");
    assert_eq!(at("ID"), "int");
    assert_eq!(at("NAME"), "string");
    assert_eq!(at("FLAG"), "bool");
}
