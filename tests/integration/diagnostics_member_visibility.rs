use crate::common::message_text;
use crate::common::{collect_diagnostics_with, create_psr4_workspace, create_test_backend};
use phpantom_lsp::Backend;
use tower_lsp_server::gen_lsp_types::*;

// ─── Helpers ────────────────────────────────────────────────────────────────

fn collect(php: &str) -> Vec<Diagnostic> {
    retain_visibility(collect_diagnostics_with(
        &create_test_backend(),
        php,
        Backend::collect_slow_diagnostics,
    ))
}

fn retain_visibility(mut diagnostics: Vec<Diagnostic>) -> Vec<Diagnostic> {
    diagnostics.retain(|d| {
        d.code
            .as_ref()
            .is_some_and(|c| matches!(c, Code::String(s) if s == "inaccessible_member"))
    });
    diagnostics
}

fn messages(php: &str) -> Vec<String> {
    collect(php)
        .into_iter()
        .map(|d| message_text(&d.message).to_string())
        .collect()
}

/// Every diagnostic the file produces, whatever its code — used to prove
/// that a rejected access is reported *as* an access violation and does
/// not also surface as an unknown member.
fn all_codes(php: &str) -> Vec<String> {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    backend.update_ast(uri, php);
    let mut out = Vec::new();
    backend.collect_slow_diagnostics(uri, php, &mut out);
    out.into_iter()
        .filter_map(|d| match d.code {
            Some(Code::String(s)) => Some(s),
            _ => None,
        })
        .collect()
}

// ─── Private members from outside ───────────────────────────────────────────

#[test]
fn a_private_property_read_from_top_level_code_is_flagged() {
    let php = r#"<?php
class Account {
    private string $pin = '0000';
}

$account = new Account();
echo $account->pin;
"#;
    let msgs = messages(php);
    assert_eq!(msgs.len(), 1, "expected one diagnostic, got {msgs:?}");
    assert!(
        msgs[0].contains("private property") && msgs[0].contains("Account::$pin"),
        "unexpected message: {}",
        msgs[0]
    );
}

#[test]
fn a_private_method_called_from_another_class_is_flagged() {
    let php = r#"<?php
class Account {
    private function rotate(): void {}
}

class Teller {
    public function run(Account $account): void
    {
        $account->rotate();
    }
}
"#;
    let msgs = messages(php);
    assert_eq!(msgs.len(), 1, "expected one diagnostic, got {msgs:?}");
    assert!(
        msgs[0].contains("Cannot call private method") && msgs[0].contains("Account::rotate()"),
        "unexpected message: {}",
        msgs[0]
    );
}

#[test]
fn a_private_class_constant_read_from_outside_is_flagged() {
    let php = r#"<?php
class Account {
    private const SECRET = 'x';
}

echo Account::SECRET;
"#;
    let msgs = messages(php);
    assert_eq!(msgs.len(), 1, "expected one diagnostic, got {msgs:?}");
    assert!(
        msgs[0].contains("private constant") && msgs[0].contains("Account::SECRET"),
        "unexpected message: {}",
        msgs[0]
    );
}

#[test]
fn a_private_static_property_read_from_outside_is_flagged() {
    let php = r#"<?php
class Account {
    private static int $count = 0;
}

echo Account::$count;
"#;
    let msgs = messages(php);
    assert_eq!(msgs.len(), 1, "expected one diagnostic, got {msgs:?}");
    assert!(
        msgs[0].contains("private static property"),
        "unexpected message: {}",
        msgs[0]
    );
}

// ─── Private members from inside ────────────────────────────────────────────

#[test]
fn a_private_member_reached_through_this_is_fine() {
    let php = r#"<?php
class Account {
    private string $pin = '0000';

    private function rotate(): void {}

    public function run(): void
    {
        echo $this->pin;
        $this->rotate();
    }
}
"#;
    assert!(
        messages(php).is_empty(),
        "the declaring class may reach its own members: {:?}",
        messages(php)
    );
}

#[test]
fn a_private_member_of_another_instance_of_the_same_class_is_fine() {
    let php = r#"<?php
class Account {
    private string $pin = '0000';

    public function sameAs(Account $other): bool
    {
        return $this->pin === $other->pin;
    }
}
"#;
    assert!(
        messages(php).is_empty(),
        "privacy in PHP is per class, not per object: {:?}",
        messages(php)
    );
}

#[test]
fn a_private_member_of_a_parent_is_flagged_in_the_child() {
    let php = r#"<?php
class Base {
    private string $secret = 'x';
}

class Child extends Base {
    public function run(): void
    {
        echo $this->secret;
    }
}
"#;
    let msgs = messages(php);
    assert_eq!(msgs.len(), 1, "expected one diagnostic, got {msgs:?}");
    assert!(
        msgs[0].contains("private property") && msgs[0].contains("Base::$secret"),
        "the message should name the declaring class: {}",
        msgs[0]
    );
}

#[test]
fn a_private_parent_member_is_not_also_reported_as_an_unknown_member() {
    let php = r#"<?php
class Base {
    private string $secret = 'x';
}

class Child extends Base {
    public function run(): void
    {
        echo $this->secret;
    }
}
"#;
    let codes = all_codes(php);
    assert!(
        codes.contains(&"inaccessible_member".to_string()),
        "expected an access violation, got {codes:?}"
    );
    assert!(
        !codes.contains(&"unknown_member".to_string()),
        "a private parent member exists; it must not be reported as missing: {codes:?}"
    );
}

/// Every message the file produces, whatever its code.
fn all_messages(php: &str) -> Vec<String> {
    collect_diagnostics_with(
        &create_test_backend(),
        php,
        Backend::collect_slow_diagnostics,
    )
    .into_iter()
    .map(|d| message_text(&d.message).to_string())
    .collect()
}

#[test]
fn a_private_property_is_found_after_narrowing_this_to_a_subclass() {
    let php = r#"<?php
abstract class Response {
    public function __construct(private readonly string $redirectUrl) {}

    public function redirectUrl(): string
    {
        if (!$this instanceof RedirectResponse) {
            return '';
        }

        return $this->redirectUrl;
    }
}

final class RedirectResponse extends Response {}
"#;
    let msgs = all_messages(php);
    assert!(msgs.is_empty(), "expected no diagnostics, got {msgs:?}");
}

#[test]
fn a_parent_reaches_its_private_members_on_a_subclass() {
    let php = r#"<?php
class Base {
    private int $count = 0;
    private static int $total = 0;

    private function load(): void {}
    private static function make(): void {}

    public function run(Child $child): void
    {
        echo $child->count;
        echo Child::$total;
        $child->load();
        Child::make();
        echo $child->missing;
    }
}

class Middle extends Base {}
class Child extends Middle {}
"#;
    assert_eq!(all_messages(php), ["Property Child::$missing not found"]);
}

#[test]
fn a_private_property_read_on_a_subclass_keeps_its_type() {
    let php = r#"<?php
class Payload {}

/** @template T */
abstract class Base {
    private Payload $payload;
    /** @var T */
    private $value;

    /** @param T $value */
    public function __construct($value)
    {
        $this->payload = new Payload();
        $this->value = $value;
    }

    public function run(): void
    {
        if ($this instanceof Child) {
            $this->payload->missingOnPayload();
            $this->value->missingOnValue();
        }
    }
}

/** @extends Base<Payload> */
class Child extends Base {}
"#;
    assert_eq!(
        all_messages(php),
        [
            "Method Payload::missingOnPayload() not found",
            "Method Payload::missingOnValue() not found",
        ]
    );
}

/// PHP looks a constant up on the class the access names, and a private
/// one is not inherited.
#[test]
fn a_private_constant_is_not_found_on_a_subclass() {
    let php = r#"<?php
class Base {
    private const SECRET = 1;

    public function run(): void
    {
        echo Child::SECRET;
    }
}

class Child extends Base {}
"#;
    assert_eq!(all_messages(php), ["Constant Child::SECRET not found"]);
}

// ─── Protected members ──────────────────────────────────────────────────────

#[test]
fn a_protected_property_read_from_top_level_code_is_flagged() {
    let php = r#"<?php
class Account {
    protected string $pin = '0000';
}

$account = new Account();
echo $account->pin;
"#;
    let msgs = messages(php);
    assert_eq!(msgs.len(), 1, "expected one diagnostic, got {msgs:?}");
    assert!(
        msgs[0].contains("protected property") && msgs[0].contains("or its subclasses"),
        "unexpected message: {}",
        msgs[0]
    );
}

#[test]
fn a_protected_member_reached_from_a_subclass_is_fine() {
    let php = r#"<?php
class Base {
    protected string $shared = 'x';

    protected function helper(): void {}
}

class Child extends Base {
    public function run(): void
    {
        echo $this->shared;
        $this->helper();
        parent::helper();
    }
}
"#;
    assert!(
        messages(php).is_empty(),
        "a subclass may reach protected members: {:?}",
        messages(php)
    );
}

#[test]
fn a_protected_member_of_a_sibling_class_is_fine() {
    let php = r#"<?php
class Base {
    protected string $shared = 'x';
}

class Left extends Base {
    public function read(Right $right): string
    {
        return $right->shared;
    }
}

class Right extends Base {}
"#;
    assert!(
        messages(php).is_empty(),
        "the member is declared on the shared parent, so both branches see it: {:?}",
        messages(php)
    );
}

#[test]
fn a_protected_member_a_subclass_adds_is_reachable_from_its_parent() {
    let php = r#"<?php
class Base {
    public function read(Child $child): string
    {
        $child->helper();
        return $child->own . Child::$count;
    }
}

class Child extends Base {
    protected string $own = 'x';

    protected static int $count = 0;

    protected function helper(): void {}
}
"#;
    assert!(
        messages(php).is_empty(),
        "a class may reach the protected members its subclasses add: {:?}",
        messages(php)
    );
}

#[test]
fn a_protected_member_declared_on_a_sibling_itself_is_flagged() {
    let php = r#"<?php
class Base {}

class Left extends Base {
    public function read(Right $right): string
    {
        return $right->own;
    }
}

class Right extends Base {
    protected string $own = 'x';
}
"#;
    let msgs = messages(php);
    assert_eq!(msgs.len(), 1, "expected one diagnostic, got {msgs:?}");
    assert!(
        msgs[0].contains("Right::$own"),
        "unexpected message: {}",
        msgs[0]
    );
}

// ─── Static and self-referencing access ─────────────────────────────────────

#[test]
fn self_and_static_access_to_own_private_members_is_fine() {
    let php = r#"<?php
class Account {
    private const SECRET = 'x';

    private static int $count = 0;

    private static function bump(): void {}

    public static function run(): void
    {
        echo self::SECRET;
        echo static::$count;
        self::bump();
    }
}
"#;
    assert!(
        messages(php).is_empty(),
        "a class may reach its own members through self and static: {:?}",
        messages(php)
    );
}

#[test]
fn a_protected_static_method_called_through_parent_is_fine() {
    let php = r#"<?php
class Base {
    protected static function make(): void {}
}

class Child extends Base {
    public static function run(): void
    {
        parent::make();
    }
}
"#;
    assert!(
        messages(php).is_empty(),
        "parent:: is the canonical way to reach a protected parent member: {:?}",
        messages(php)
    );
}

// ─── Suppression ────────────────────────────────────────────────────────────

#[test]
fn a_class_with_get_is_left_alone() {
    let php = r#"<?php
class Bag {
    private string $hidden = 'x';

    public function __get(string $name): mixed
    {
        return $this->$name;
    }
}

$bag = new Bag();
echo $bag->hidden;
"#;
    assert!(
        messages(php).is_empty(),
        "__get answers for an unreadable property instead of erroring: {:?}",
        messages(php)
    );
}

#[test]
fn a_class_with_call_is_left_alone() {
    let php = r#"<?php
class Proxy {
    private function hidden(): void {}

    public function __call(string $name, array $args): mixed
    {
        return null;
    }
}

$proxy = new Proxy();
$proxy->hidden();
"#;
    assert!(
        messages(php).is_empty(),
        "__call answers for an unreachable method instead of erroring: {:?}",
        messages(php)
    );
}

#[test]
fn a_public_member_is_never_flagged() {
    let php = r#"<?php
class Account {
    public string $name = 'x';

    public function rename(): void {}
}

$account = new Account();
echo $account->name;
$account->rename();
"#;
    assert!(
        messages(php).is_empty(),
        "public members are always reachable: {:?}",
        messages(php)
    );
}

#[test]
fn a_docblock_reference_to_a_private_member_is_left_alone() {
    let php = r#"<?php
class Account {
    private string $pin = '0000';

    /**
     * @see Account::$pin
     */
    public function run(): void {}
}
"#;
    assert!(
        messages(php).is_empty(),
        "a @see tag documents a member, it does not read one: {:?}",
        messages(php)
    );
}

// ─── Traits ─────────────────────────────────────────────────────────────────

#[test]
fn a_private_trait_member_is_reachable_from_the_using_class() {
    let php = r#"<?php
trait Signs {
    private function sign(): string
    {
        return 'x';
    }
}

class Letter {
    use Signs;

    public function run(): string
    {
        return $this->sign();
    }
}
"#;
    assert!(
        messages(php).is_empty(),
        "PHP flattens trait members into the using class: {:?}",
        messages(php)
    );
}

#[test]
fn a_private_trait_member_is_flagged_from_outside_the_using_class() {
    let php = r#"<?php
trait Signs {
    private function sign(): string
    {
        return 'x';
    }
}

class Letter {
    use Signs;
}

$letter = new Letter();
$letter->sign();
"#;
    let msgs = messages(php);
    assert_eq!(msgs.len(), 1, "expected one diagnostic, got {msgs:?}");
    assert!(
        msgs[0].contains("Letter::sign()"),
        "the host class owns a flattened trait member: {}",
        msgs[0]
    );
}

#[test]
fn a_trait_body_is_never_judged() {
    let php = r#"<?php
class Account {
    private string $pin = '0000';
}

trait Reads {
    public function read(Account $account): string
    {
        return $account->pin;
    }
}
"#;
    assert!(
        messages(php).is_empty(),
        "a trait's host class is unknown, so no visibility answer is trustworthy: {:?}",
        messages(php)
    );
}

// ─── Trait adaptations ──────────────────────────────────────────────────────
// The `use` clause can rewrite what a trait declares, so the visibility that
// counts is the one the assembled class ends up with, not the one written in
// the trait.

#[test]
fn a_trait_method_made_private_by_the_use_clause_is_flagged_from_outside() {
    let php = r#"<?php
trait Signs {
    public function run(): string
    {
        return 'x';
    }
}

class Letter {
    use Signs { run as private; }
}

$letter = new Letter();
$letter->run();
"#;
    let msgs = messages(php);
    assert_eq!(msgs.len(), 1, "expected one diagnostic, got {msgs:?}");
    assert!(
        msgs[0].contains("private method") && msgs[0].contains("Letter::run()"),
        "the use clause, not the trait, decides the visibility: {}",
        msgs[0]
    );
}

#[test]
fn a_trait_method_aliased_to_private_keeps_the_public_original_reachable() {
    let php = r#"<?php
trait Signs {
    public function run(): string
    {
        return 'x';
    }
}

class Letter {
    use Signs { run as private hidden; }
}

$letter = new Letter();
$letter->run();
"#;
    assert!(
        messages(php).is_empty(),
        "aliasing adds a name, it does not remove the original: {:?}",
        messages(php)
    );
}

#[test]
fn a_private_trait_alias_is_flagged_from_outside() {
    let php = r#"<?php
trait Signs {
    public function run(): string
    {
        return 'x';
    }
}

class Letter {
    use Signs { run as private hidden; }
}

$letter = new Letter();
$letter->hidden();
"#;
    let msgs = messages(php);
    assert_eq!(msgs.len(), 1, "expected one diagnostic, got {msgs:?}");
    assert!(
        msgs[0].contains("Letter::hidden()"),
        "unexpected message: {}",
        msgs[0]
    );
}

#[test]
fn insteadof_decides_which_declaration_the_visibility_comes_from() {
    let php = r#"<?php
trait Loud {
    public function speak(): string
    {
        return 'loud';
    }
}

trait Quiet {
    private function speak(): string
    {
        return 'quiet';
    }
}

class Speaker {
    use Loud, Quiet {
        Loud::speak insteadof Quiet;
    }
}

$speaker = new Speaker();
$speaker->speak();
"#;
    assert!(
        messages(php).is_empty(),
        "the public declaration won the conflict, so the call is legal: {:?}",
        messages(php)
    );
}

// A `use` adaptation names a declaration in order to re-scope or select
// it.  Symbol extraction records those identifiers as `Trait::method()`
// so go-to-definition and rename land on them, which makes the clause
// look like a static call on the trait — it is not one, and no
// visibility rule applies to it.

#[test]
fn a_use_clause_widening_a_protected_trait_method_is_not_an_access() {
    let php = r#"<?php
trait Mocks {
    protected function mockThing(): void {}
    protected function other(): void {}
}

class Host {
    use Mocks {
        mockThing as public;
        other as public renamed;
    }
}
"#;
    assert!(
        messages(php).is_empty(),
        "the clause makes the members reachable, it does not reach them: {:?}",
        messages(php)
    );
}

#[test]
fn an_insteadof_clause_naming_a_protected_trait_method_is_not_an_access() {
    let php = r#"<?php
trait Left {
    protected function pick(): void {}
}

trait Right {
    protected function pick(): void {}
}

class Host {
    use Left, Right {
        Left::pick insteadof Right;
    }
}
"#;
    assert!(
        messages(php).is_empty(),
        "the clause picks a declaration, it does not call one: {:?}",
        messages(php)
    );
}

#[test]
fn a_protected_member_a_use_clause_widened_is_reachable_from_outside() {
    let php = r#"<?php
trait Mocks {
    protected function mockThing(): void {}
}

class Host {
    use Mocks { mockThing as public; }
}

$host = new Host();
$host->mockThing();
"#;
    assert!(
        messages(php).is_empty(),
        "the use clause, not the trait, decides the visibility: {:?}",
        messages(php)
    );
}

#[test]
fn a_protected_member_introduced_through_a_nested_trait_is_reachable_from_a_sibling() {
    let php = r#"<?php
trait Inner { protected function ping(): void {} }
trait Outer { use Inner; }

class Base { use Outer; }
class Mid extends Base {
    protected function ping(): void {}
}

class Other extends Base {
    public function go(Mid $m): void
    {
        $m->ping();
    }
}
"#;
    assert!(
        messages(php).is_empty(),
        "Base introduced the member through the trait it composes, so every \
         branch below Base reaches it however near the redeclaration sits: {:?}",
        messages(php)
    );
}

// ─── Deeper hierarchies ─────────────────────────────────────────────────────

#[test]
fn a_protected_member_introduced_two_levels_up_is_reachable_from_a_cousin() {
    let php = r#"<?php
class Root {
    protected string $shared = 'x';
}

class Middle extends Root {}

class Leaf extends Middle {}

class Cousin extends Root {
    public function read(Leaf $leaf): string
    {
        return $leaf->shared;
    }
}
"#;
    assert!(
        messages(php).is_empty(),
        "the member was introduced on Root, which Cousin also descends from: {:?}",
        messages(php)
    );
}

// ─── More magic handlers ────────────────────────────────────────────────────

/// The statements of `body`, each on a line of its own, that are reported
/// in a function taking a `$o` of the class `Bag` that `members` fill.
fn rejected_lines<'b>(members: &str, body: &'b str) -> Vec<&'b str> {
    let php =
        format!("<?php\nclass Bag {{\n{members}\n}}\nfunction f(Bag $o): void {{\n{body}\n}}\n");
    let first = members.lines().count() + 4;
    let lines: Vec<&str> = body.lines().collect();
    collect(&php)
        .into_iter()
        .map(|d| lines[d.range.start.line as usize - first].trim())
        .collect()
}

/// Every way of using a property, spelled on `$o->p` (an array) unless the
/// use needs something else.
const USES: &str = "echo $o->p;
    $o->p = [];
    $o->p .= 'x';
    $o->p++;
    --$o->p;
    unset($o->p);
    $o->p[] = 1;
    unset($o->p[0]);
    $r = &$o->p;
    foreach ($o->p as &$v) {}
    foreach ([1] as $o->p) {}
    foreach ([1] as $o->p => $v) {}
    [$o->p] = [1];
    $copy = clone($o, ['p' => []]);
    $ok = isset($o->p);
    $ok = empty($o->p['x']);
    $ok = $o->p ?? 1;";

#[test]
fn only_get_answers_for_reads_and_for_writes_through_the_value() {
    assert_eq!(
        rejected_lines(
            "private array $p = []; public function __get(string $n): mixed { return 1; }",
            USES
        ),
        [
            "$o->p = [];",
            "$o->p .= 'x';",
            "$o->p++;",
            "--$o->p;",
            "unset($o->p);",
            "foreach ([1] as $o->p) {}",
            "foreach ([1] as $o->p => $v) {}",
            "[$o->p] = [1];",
            "$copy = clone($o, ['p' => []]);",
        ]
    );
}

#[test]
fn only_set_answers_for_plain_writes() {
    assert_eq!(
        rejected_lines(
            "private array $p = []; public function __set(string $n, mixed $v): void {}",
            USES
        ),
        [
            "echo $o->p;",
            "$o->p .= 'x';",
            "$o->p++;",
            "--$o->p;",
            "unset($o->p);",
            "$o->p[] = 1;",
            "unset($o->p[0]);",
            "$r = &$o->p;",
            "foreach ($o->p as &$v) {}",
        ]
    );
}

#[test]
fn only_unset_answers_for_unset() {
    assert_eq!(
        rejected_lines(
            "private array $p = []; public function __unset(string $n): void {}",
            "echo $o->p;\n$o->p = [];\nunset($o->p);\n$ok = isset($o->p);"
        ),
        ["echo $o->p;", "$o->p = [];"]
    );
}

#[test]
fn isset_answers_for_nothing_but_needs_no_handler() {
    let body = "echo $o->p;\n$ok = isset($o->p);\n$ok = $o->p ?? 1;\n$ok = $o->p->q ?? 1;";
    for members in [
        "private ?Bag $p = null; private int $q = 1;",
        "private ?Bag $p = null; private int $q = 1; public function __isset(string $n): bool { return true; }",
    ] {
        assert_eq!(rejected_lines(members, body), ["echo $o->p;"]);
    }
}

#[test]
fn a_class_with_get_and_set_takes_every_read_and_write() {
    assert_eq!(
        rejected_lines(
            "private array $p = []; public function __get(string $n): mixed { return 1; } public function __set(string $n, mixed $v): void {}",
            USES
        ),
        ["unset($o->p);"]
    );
}

// ─── Asymmetric visibility ──────────────────────────────────────────────────

#[test]
fn a_private_set_property_is_readable_but_not_writable_from_outside() {
    assert_eq!(
        rejected_lines("public private(set) array $p = [];", USES),
        [
            "$o->p = [];",
            "$o->p .= 'x';",
            "$o->p++;",
            "--$o->p;",
            "unset($o->p);",
            "$o->p[] = 1;",
            "unset($o->p[0]);",
            "$r = &$o->p;",
            "foreach ($o->p as &$v) {}",
            "foreach ([1] as $o->p) {}",
            "foreach ([1] as $o->p => $v) {}",
            "[$o->p] = [1];",
            "$copy = clone($o, ['p' => []]);",
        ]
    );
}

#[test]
fn a_magic_method_does_not_answer_for_a_write_the_set_visibility_rejects() {
    assert_eq!(
        rejected_lines(
            "private(set) int $p = 1; public function __get(string $n): mixed { return 1; } public function __set(string $n, mixed $v): void {} public function __unset(string $n): void {}",
            "echo $o->p;\n$o->p = 2;\nunset($o->p);"
        ),
        ["$o->p = 2;", "unset($o->p);"]
    );
}

#[test]
fn an_object_in_a_private_set_property_can_be_changed() {
    assert_eq!(
        rejected_lines(
            "public private(set) ArrayObject $p; public int $n = 0; public private(set) Bag $o; /** @var array<int, Bag> */ public private(set) array $all = [];",
            "$o->p[] = 1;\n$r = &$o->p;\n$o->o->n = 1;\n$o->all[0]->n = 1;\necho $o->all[0]->n;"
        ),
        ["$o->all[0]->n = 1;"]
    );
}

#[test]
fn set_visibility_messages_name_the_write() {
    let php = r#"<?php
class Post {
    public private(set) array $tags = [];
    public protected(set) int $views = 0;
    public private(set) static int $count = 0;
    public function __construct(public private(set) string $title = '') {}
}
$post = new Post();
$post->title = 'x';
unset($post->title);
$post->tags[] = 'x';
$post->views++;
Post::$count = 1;
"#;
    assert_eq!(
        messages(php),
        [
            "Cannot modify private(set) property Post::$title from outside its declaring class",
            "Cannot unset private(set) property Post::$title from outside its declaring class",
            "Cannot indirectly modify private(set) property Post::$tags from outside its declaring class",
            "Cannot modify protected(set) property Post::$views from outside Post or its subclasses",
            "Cannot modify private(set) static property Post::$count from outside its declaring class",
        ]
    );
}

#[test]
fn set_visibility_is_judged_against_the_scope_of_the_write() {
    let php = r#"<?php
trait Counts {
    public private(set) int $hits = 0;
    public function hit(): void { $this->hits++; }
}
class Post {
    use Counts;
    public private(set) string $title = '';
    public protected(set) int $views = 0;
    public private(set) static int $count = 0;
    public static function make(): self {
        $post = new self();
        $post->title = 'x';
        $post->hits = 1;
        self::$count++;
        return $post;
    }
}
class Draft extends Post {
    public function edit(Post $other): void {
        $other->views = 1;
        $this->views = 1;
        $this->title = 'x';
        $this->hits = 2;
        static::$count = 2;
    }
}
"#;
    let lines: Vec<u32> = collect(php).iter().map(|d| d.range.start.line).collect();
    assert_eq!(lines, [22, 23, 24]);
}

#[test]
fn a_magic_handler_inherited_from_a_parent_still_counts() {
    let php = r#"<?php
class Base {
    public function __get(string $name): mixed
    {
        return null;
    }
}

class Bag extends Base {
    private string $hidden = 'x';
}

$bag = new Bag();
echo $bag->hidden;
"#;
    assert!(
        messages(php).is_empty(),
        "__get is inherited, so it answers here too: {:?}",
        messages(php)
    );
}

// ─── Anonymous classes ──────────────────────────────────────────────────────

#[test]
fn an_anonymous_class_may_reach_its_own_private_members() {
    let php = r#"<?php
$worker = new class {
    private string $token = 'x';

    public function run(): string
    {
        return $this->token;
    }
};
"#;
    assert!(
        messages(php).is_empty(),
        "an anonymous class is still a class: {:?}",
        messages(php)
    );
}

#[test]
fn a_top_level_message_names_the_class_that_introduced_the_member() {
    let php = r#"<?php
class Base {
    protected string $token = 'x';
}

class Child extends Base {}

echo (new Child())->token;
"#;
    let msgs = messages(php);
    assert_eq!(msgs.len(), 1, "expected one diagnostic, got {msgs:?}");
    assert!(
        msgs[0].contains("Base::$token") && msgs[0].contains("outside Base"),
        "protected is spelled in terms of the class that introduced it, so \
         naming the receiver would state a rule PHP does not follow: {}",
        msgs[0]
    );
}

// ─── Provenance ─────────────────────────────────────────────────────────────
// The assembled class says what a class has, never who declared it, so
// every case below turns on finding the real declaring class.

#[test]
fn a_private_trait_member_used_by_a_parent_is_flagged_in_the_child() {
    let php = r#"<?php
trait Hidden {
    private function hidden(): void {}
}

class HiddenParent {
    use Hidden;
}

class HiddenChild extends HiddenParent {
    public function run(): void
    {
        $this->hidden();
    }
}
"#;
    let msgs = messages(php);
    assert_eq!(msgs.len(), 1, "expected one diagnostic, got {msgs:?}");
    assert!(
        msgs[0].contains("HiddenParent::hidden()"),
        "a parent's trait member belongs to the parent's scope, not the child's: {}",
        msgs[0]
    );
}

#[test]
fn a_private_trait_member_used_by_a_parent_is_reachable_in_that_parent() {
    let php = r#"<?php
trait Hidden {
    private function hidden(): void {}
}

class HiddenParent {
    use Hidden;

    public function run(): void
    {
        $this->hidden();
    }
}

class HiddenChild extends HiddenParent {}
"#;
    assert!(
        messages(php).is_empty(),
        "the class that uses the trait may reach what it imported: {:?}",
        messages(php)
    );
}

#[test]
fn a_nearer_protected_declaration_shadows_a_private_namesake_further_up() {
    let php = r#"<?php
class Root {
    private function probe(): void {}
}

class Owner extends Root {
    protected function probe(): void {}
}

class Receiver extends Owner {}

class Cousin extends Root {
    public function run(Receiver $receiver): void
    {
        $receiver->probe();
    }
}
"#;
    let msgs = messages(php);
    assert_eq!(msgs.len(), 1, "expected one diagnostic, got {msgs:?}");
    assert!(
        msgs[0].contains("Owner::probe()"),
        "the introducer is Owner; Root's private namesake is a different member: {}",
        msgs[0]
    );
}

#[test]
fn a_class_inheriting_a_magic_handler_and_declaring_a_private_member_is_left_alone() {
    let php = r#"<?php
class Base {
    public function __call(string $name, array $args): mixed
    {
        return null;
    }
}

class Bag extends Base {
    private function hidden(): void {}
}

$bag = new Bag();
$bag->hidden();
"#;
    assert!(
        messages(php).is_empty(),
        "__call is inherited and answers for the unreachable method: {:?}",
        messages(php)
    );
}

#[test]
fn a_private_static_property_message_keeps_its_dollar() {
    let php = r#"<?php
class Counter {
    private static int $count = 0;
}

echo Counter::$count;
"#;
    let msgs = messages(php);
    assert_eq!(msgs.len(), 1, "expected one diagnostic, got {msgs:?}");
    assert!(
        msgs[0].contains("Counter::$count"),
        "extraction strips the $, so the message has to put it back: {}",
        msgs[0]
    );
}

#[test]
fn a_closure_bound_to_another_class_is_judged_against_that_class() {
    let php = r#"<?php
class DateBase {
    protected static function build(): static
    {
        return new static();
    }

    /**
     * @param-closure-this static $macro
     */
    public static function macro(string $name, callable $macro): void {}
}

class Provider {
    public function boot(): void
    {
        DateBase::macro('made', function (): DateBase {
            return self::build();
        });
    }
}
"#;
    assert!(
        messages(php).is_empty(),
        "the closure is bound to DateBase, so self:: is inside DateBase however \
         the surrounding class is spelled: {:?}",
        messages(php)
    );
}

#[test]
fn a_rebound_closure_reaches_the_bound_class_and_not_the_one_it_is_written_in() {
    let php = r#"<?php
class Bound {
    private int $count = 1;
    private function hidden(): void {}
}

class Host {
    /** @param-closure-this Bound $callback */
    public static function bind(callable $callback): void {}
}

class Provider {
    private int $own = 1;
    protected function guarded(): void {}

    public function boot(Provider $provider): void {
        Host::bind(function (Bound $other) use ($provider) {
            $other->hidden();
            echo $other->count;
            echo $provider->own;
            $provider->guarded();
        });
        echo $provider->own;
    }
}
"#;
    assert_eq!(
        messages(php),
        [
            "Cannot access private property Provider::$own from outside its declaring class",
            "Cannot call protected method Provider::guarded() from outside Provider or its subclasses",
        ],
        "the closure runs in the scope of Bound, and only there"
    );
}

#[test]
fn a_closure_called_on_an_object_runs_in_that_objects_class() {
    let php = r#"<?php
class Vault {
    private string $pin = '0000';
}

class Thief {
    private string $loot = '';

    public function crack(Vault $vault, Thief $other): void {
        (function () use ($other) {
            echo $this->pin;
            echo $other->loot;
        })->call($vault);
    }
}
"#;
    assert_eq!(
        messages(php),
        ["Cannot access private property Thief::$loot from outside its declaring class"],
    );
}

#[test]
fn a_closure_bound_with_a_scope_runs_in_that_class() {
    let php = r#"<?php
class Vault {
    private string $pin = '0000';
}

class Thief {
    private string $loot = '';

    public function crack(Vault $vault, Thief $other): void {
        \Closure::bind(function (Vault $v) use ($other) {
            echo $v->pin;
            echo $other->loot;
        }, null, Vault::class);
        \Closure::bind(function (Vault $v) use ($other) {
            echo $v->pin;
            echo $other->loot;
        }, $vault);
    }
}
"#;
    assert_eq!(
        messages(php),
        [
            "Cannot access private property Thief::$loot from outside its declaring class",
            "Cannot access private property Vault::$pin from outside its declaring class",
        ],
        "only the closure given a scope leaves the one it is written in"
    );
}

#[test]
fn a_rebound_closure_calls_the_bound_classs_private_method_on_a_subclass() {
    let php = r#"<?php
class Base {
    private function secret(): int { return 1; }
}

class Child extends Base {}

class Host {
    /** @param-closure-this Base $callback */
    public static function bind(callable $callback): void {}
}

class Provider extends Base {
    private function secret(): string { return ''; }

    public function boot(Child $child, SubProvider $sub): void {
        Host::bind(function () use ($child, $sub) {
            $child->secret()->missing();
            $sub->secret()->missing();
        });
        $sub->secret()->missing();
    }
}

class SubProvider extends Provider {}
"#;
    let msgs: Vec<String> = all_messages(php)
        .into_iter()
        .filter(|msg| !msg.starts_with("Unused"))
        .collect();
    assert_eq!(
        msgs,
        [
            "Cannot call method missing() on int",
            "Cannot call method missing() on int",
            "Cannot call method missing() on string",
        ],
        "in the scope of Base both calls reach Base::secret(), and outside the closure \
         Provider::secret()"
    );
}

/// The classes the closure tests below bind to, and a host that binds.
const BOUND_CLASSES: &str = r#"<?php
class Base {
    private int $count = 1;
    private static int $total = 1;
    private function hidden(): int { return 1; }
    public function __get(string $name): string { return ''; }
    public function __set(string $name, mixed $value): void {}
}
class Child extends Base {}

class Host {
    /** @param-closure-this Base $callback */
    public static function bind(callable $callback): void {}
}
"#;

fn missing_calls(body: &str) -> Vec<String> {
    all_messages(&format!("{BOUND_CLASSES}{body}"))
        .into_iter()
        .filter(|msg| msg.contains("missing()"))
        .collect()
}

#[test]
fn a_property_read_in_a_bound_closure_reaches_the_bound_class() {
    let msgs = missing_calls(
        r#"
class Provider {
    public function boot(Child $child): void {
        Host::bind(function (Base $other) use ($child) {
            $other->count->missing();
            $child->count->missing();
            $count = $other->count;
            $count->missing();
            Base::$total->missing();
        });
        Host::bind(static function (Base $other) {
            $other->count->missing();
        });
        (function (Base $other) {
            $other->count->missing();
        })->call(new Base(), new Base());
        \Closure::bind(function (Base $other) {
            $other->count->missing();
        }, null, Base::class);
        $child->count->missing();
    }
}
"#,
    );
    assert_eq!(
        msgs,
        [
            "Cannot call method missing() on int",
            "Cannot call method missing() on int",
            "Cannot call method missing() on int",
            "Cannot call method missing() on int",
            "Cannot call method missing() on int",
            "Cannot call method missing() on int",
            "Cannot call method missing() on int",
            "Cannot call method missing() on string",
        ]
    );
}

#[test]
fn a_closure_bound_elsewhere_reads_its_own_class_through_get() {
    let msgs = missing_calls(
        r#"
class Provider {
    private int $own = 1;
    public function __get(string $name): string { return ''; }
    public function boot(): void {
        Host::bind(function (Provider $other) {
            $other->own->missing();
        });
        $this->own->missing();
    }
}
"#,
    );
    assert_eq!(
        msgs,
        [
            "Cannot call method missing() on string",
            "Cannot call method missing() on int",
        ]
    );
}

#[test]
fn a_property_write_in_a_bound_closure_goes_past_set() {
    let msgs = missing_calls(
        r#"
class Provider {
    private ?int $own = 1;
    public function __get(string $name): string { return ''; }
    public function __set(string $name, mixed $value): void {}
    public function boot(): void {
        Host::bind(function (Base $other, Provider $provider) {
            $other->count = 5;
            $other->count->missing();
            $provider->own = 5;
            $provider->own->missing();
        });
    }
}
"#,
    );
    assert_eq!(
        msgs,
        [
            "Cannot call method missing() on 5",
            "Cannot call method missing() on string",
        ]
    );
}

#[test]
fn a_closure_given_a_scope_narrows_and_writes_in_it() {
    for (open, close) in [
        ("\\Closure::bind(function", ", null, Base::class);"),
        ("\\Closure::bind(static function", ", null, Base::class);"),
        ("(function", ")->bindTo(null, Base::class);"),
    ] {
        let msgs = missing_calls(&format!(
            r#"
class Provider {{
    private ?int $own = 1;
    public function __get(string $name): string {{ return ''; }}
    public function __set(string $name, mixed $value): void {{}}
    public function boot(): void {{
        {open} (Base $other, Provider $provider) {{
            if ($other->count) {{
                $other->count->missing();
            }}
            $other->count = 5;
            $other->count->missing();
            $provider->own = 5;
            $provider->own->missing();
        }}{close}
    }}
}}
"#
        ));
        assert_eq!(msgs.len(), 3, "{open}: {msgs:?}");
        assert!(
            msgs[0].contains("on int") || msgs[0].contains("on non-zero-int"),
            "{open}: {msgs:?}"
        );
        assert_eq!(
            msgs[1..],
            [
                "Cannot call method missing() on 5",
                "Cannot call method missing() on string",
            ],
            "{open}"
        );
    }
}

#[test]
fn an_array_callable_in_a_bound_closure_names_the_bound_classes_method() {
    let msgs = missing_calls(
        r#"
class Middle extends Base {
    private function hidden(): string { return ''; }
    public function boot(Leaf $leaf): void {
        Host::bind(function () use ($leaf) {
            [$leaf, 'hidden']()->missing();
        });
        [$leaf, 'hidden']()->missing();
    }
}
class Leaf extends Middle {}
"#,
    );
    assert_eq!(
        msgs,
        [
            "Cannot call method missing() on int",
            "Cannot call method missing() on string",
        ]
    );
}

// ─── Cross-file ─────────────────────────────────────────────────────────────

#[test]
fn a_private_member_is_flagged_across_files() {
    let composer_json = r#"{
    "autoload": {
        "psr-4": {
            "App\\": "src/"
        }
    }
}"#;
    let (backend, _tmp) = create_psr4_workspace(
        composer_json,
        &[(
            "src/Account.php",
            r#"<?php
namespace App;

class Account {
    private string $pin = '0000';
}
"#,
        )],
    );

    let uri = "file:///teller.php";
    let php = r#"<?php
namespace App;

class Teller {
    public function run(Account $account): string
    {
        return $account->pin;
    }
}
"#;
    backend.update_ast(uri, php);
    let mut out = Vec::new();
    backend.collect_slow_diagnostics(uri, php, &mut out);
    let msgs: Vec<String> = retain_visibility(out)
        .into_iter()
        .map(|d| message_text(&d.message).to_string())
        .collect();

    assert_eq!(msgs.len(), 1, "expected one diagnostic, got {msgs:?}");
    assert!(
        msgs[0].contains("App\\Account::$pin"),
        "the message should carry the FQN: {}",
        msgs[0]
    );
}

// ─── Diagnostic shape ───────────────────────────────────────────────────────

#[test]
fn the_diagnostic_has_the_expected_code_severity_and_source() {
    let php = r#"<?php
class Account {
    private string $pin = '0000';
}

$account = new Account();
echo $account->pin;
"#;
    let diags = collect(php);
    assert_eq!(diags.len(), 1, "expected one diagnostic");
    assert_eq!(
        diags[0].severity,
        Some(DiagnosticSeverity::Error),
        "an inaccessible member is a fatal error at runtime"
    );
    assert_eq!(diags[0].source.as_deref(), Some("phpantom"));
    assert!(matches!(
        diags[0].code,
        Some(Code::String(ref s)) if s == "inaccessible_member"
    ));
}

#[test]
fn a_nested_trait_method_made_protected_by_the_use_clause_is_flagged_from_outside() {
    let php = r#"<?php
trait Signs {
    public function run(): string
    {
        return 'x';
    }
}

trait SignsTwice {
    use Signs;
}

class Letter {
    use SignsTwice { run as protected; }
}

$letter = new Letter();
$letter->run();
"#;
    let msgs = messages(php);
    assert_eq!(msgs.len(), 1, "expected one diagnostic, got {msgs:?}");
    assert!(
        msgs[0].contains("protected method") && msgs[0].contains("Letter::run()"),
        "{}",
        msgs[0]
    );
}
