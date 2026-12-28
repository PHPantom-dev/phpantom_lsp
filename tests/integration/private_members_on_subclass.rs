//! Code of a parent class uses its own private members on an instance of a
//! subclass.  Every feature has to agree on which member that is.

use crate::common::{
    block_on, collect_diagnostics_with, complete_at_opened, create_test_backend, definition_lines,
    find_references, hover_string, line_of, message_text, open_php, position_after, position_in,
    position_of, rename,
};
use phpantom_lsp::Backend;
use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::*;

/// What the file's member accesses report, leaving out the diagnostics about
/// members nothing uses or initializes and about classes without a stub.
fn access_messages(php: &str) -> Vec<String> {
    collect_diagnostics_with(
        &create_test_backend(),
        php,
        Backend::collect_slow_diagnostics,
    )
    .into_iter()
    .map(|d| message_text(&d.message).to_string())
    .filter(|m| m.starts_with("Cannot ") || m.ends_with("not found"))
    .filter(|m| !m.starts_with("Class "))
    .collect()
}

#[test]
fn a_private_method_called_on_a_subclass_keeps_its_return_type() {
    let php = r#"<?php
class Payload {}

/** @template T */
class Base {
    private function load(): Payload { return new Payload(); }
    /** @return T */
    private function value() { return null; }
    private static function make(): Payload { return new Payload(); }
    private function me(): static { return $this; }
    private function base(): self { return $this; }

    public function run(Child $child): void
    {
        $child->load()->onLoad();
        $child->value()->onValue();
        Child::make()->onMake();
        $child->me()->onMe();
        $child->base()->onBase();
        $loaded = $child->load();
        $loaded->onLoaded();
    }
}

/** @extends Base<Payload> */
class Child extends Base {}
"#;
    assert_eq!(
        access_messages(php),
        [
            "Method Payload::onLoad() not found",
            "Method Payload::onValue() not found",
            "Method Payload::onMake() not found",
            "Method Child::onMe() not found",
            "Method Base::onBase() not found",
            "Method Payload::onLoaded() not found",
        ]
    );
}

#[test]
fn a_private_static_property_read_on_a_subclass_keeps_its_type() {
    let php = r#"<?php
class Payload {}

class Base {
    private static Payload $shared;

    public function run(): void
    {
        Child::$shared->onShared();
    }
}

class Child extends Base {}
"#;
    assert_eq!(
        access_messages(php),
        ["Method Payload::onShared() not found"]
    );
}

/// PHP takes the calling class's private member even where the subclass
/// declares one of its own.
#[test]
fn a_parents_private_member_wins_over_the_subclass_redeclaring_it() {
    let php = r#"<?php
class Payload {}
class Other {}

class Base {
    private Payload $payload;
    private function load(): Payload { return new Payload(); }

    public function run(Child $child): void
    {
        $child->payload->onPayload();
        $child->load()->onLoad();
    }
}

class Child extends Base {
    private Other $payload;
    private function load(): Other { return new Other(); }
}
"#;
    assert_eq!(
        access_messages(php),
        [
            "Method Payload::onPayload() not found",
            "Method Payload::onLoad() not found",
        ]
    );
}

#[test]
fn a_parents_private_member_wins_over_magic_methods() {
    let php = r#"<?php
class Payload {}
class Other {}

class Base {
    private Payload $payload;
    private function load(): Payload { return new Payload(); }

    public function run(Child $child): void
    {
        $child->payload->onPayload();
        $child->load()->onLoad();
    }
}

class Child extends Base {
    public function __get(string $name): Other { return new Other(); }
    public function __call(string $name, array $arguments): Other { return new Other(); }
}
"#;
    assert_eq!(
        access_messages(php),
        [
            "Method Payload::onPayload() not found",
            "Method Payload::onLoad() not found",
        ]
    );
}

/// A static call reads the method table of the class it names, where the
/// subclass's own private method has replaced the parent's.
#[test]
fn a_static_call_does_not_reach_past_a_redeclared_private_method() {
    let php = r#"<?php
class Base {
    private static function make(): void {}

    public function run(): void
    {
        Bottom::make();
    }
}

class Middle extends Base {
    private static function make(): void {}
}

class Bottom extends Middle {}
"#;
    assert_eq!(
        access_messages(php),
        ["Cannot call private method Middle::make() from outside its declaring class"]
    );
}

#[test]
fn callables_and_bound_closures_use_the_parents_private_method() {
    let php = r#"<?php
class Payload {}

class Base {
    /** @param-closure-this Payload $callback */
    private function bound(\Closure $callback): void {}
    private function load(): Payload { return new Payload(); }

    public function run(Child $child): void
    {
        $child->bound(function () { $this->onBound(); });
        $callable = [$child, 'load'];
        $callable()->onCallable();
        $child->load(...)()->onFirstClass();
    }
}

class Child extends Base {}
"#;
    assert_eq!(
        access_messages(php),
        [
            "Method Payload::onBound() not found",
            "Method Payload::onCallable() not found",
            "Method Payload::onFirstClass() not found",
        ]
    );
}

/// A trait's code runs in the class using it.
#[test]
fn trait_code_reaches_the_private_members_of_the_class_using_it() {
    let php = r#"<?php
class Payload {}

trait Loads {
    public function run(Child $child): void
    {
        $child->payload->onPayload();
    }
}

class Base {
    use Loads;
    private Payload $payload;
}

class Child extends Base {}
"#;
    assert_eq!(
        access_messages(php),
        ["Method Payload::onPayload() not found"]
    );
}

/// Neither a sibling nor a class in between reaches the member, and a class
/// is told apart from another with its short name.
#[test]
fn only_the_declaring_class_reaches_its_private_member() {
    let php = r#"<?php
namespace A {
    class Base {
        private int $count = 0;
    }
    class Middle extends Base {
        public function run(Child $child): void { echo $child->count; }
    }
    class Child extends Middle {}
}

namespace B {
    class Base {
        private int $count = 0;
        public function run(\A\Child $child): void { echo $child->count; }
    }
}
"#;
    let message = "Cannot access private property A\\Base::$count from outside its declaring class";
    assert_eq!(access_messages(php), [message, message]);
}

const REDECLARED: &str = r#"<?php
class Payload {}
class Other {}
class Base {
    /** The payload of the base. */
    private Payload $payload;
    /** Loads it for the base. */
    private function load(int $times): Payload { return new Payload(); }
    public function run(Child $child): void {
        $child->payload;
        $child->load(3);
    }
}
class Child extends Base {
    /** The payload of the child. */
    public Other $payload;
    /** Loads it for the child. */
    public function load(string $name, int $times = 1): Other { return new Other(); }
}
"#;

#[test]
fn editor_features_answer_with_the_parents_private_member() {
    block_on(async {
        let backend = create_test_backend();
        let uri: Uri = "file:///test.php".parse().unwrap();
        open_php(&backend, &uri, REDECLARED).await;

        let property = position_in(REDECLARED, "$child->payload", 9);
        let method = position_in(REDECLARED, "$child->load", 9);

        let hover = hover_string(&backend, &uri, property).await;
        assert!(hover.contains("The payload of the base."), "{hover}");
        let hover = hover_string(&backend, &uri, method).await;
        assert!(hover.contains("Loads it for the base."), "{hover}");

        let declared = line_of(REDECLARED, "private Payload $payload");
        assert_eq!(
            definition_lines(&backend, &uri, property).await,
            [(uri.clone(), declared)]
        );
        let declared = line_of(REDECLARED, "private function load");
        assert_eq!(
            definition_lines(&backend, &uri, method).await,
            [(uri.clone(), declared)]
        );

        let signature = backend
            .signature_help(SignatureHelpParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri: uri.clone() },
                    position: position_after(REDECLARED, "$child->load("),
                },
                work_done_progress_params: WorkDoneProgressParams::default(),
                context: None,
            })
            .await
            .unwrap()
            .expect("expected signature help");
        assert!(
            signature.signatures[0].label.contains("int $times"),
            "{:?}",
            signature.signatures[0].label
        );
        assert!(!signature.signatures[0].label.contains("$name"));
    });
}

#[test]
fn completion_offers_the_parents_private_members_on_a_subclass() {
    block_on(async {
        let backend = create_test_backend();
        let uri: Uri = "file:///test.php".parse().unwrap();
        open_php(&backend, &uri, REDECLARED).await;

        let position = position_after(REDECLARED, "$child->");
        let mut items = complete_at_opened(&backend, &uri, position.line, position.character).await;
        items.sort_by(|a, b| a.sort_text.cmp(&b.sort_text));
        let labels: Vec<&str> = items.iter().map(|item| item.label.as_str()).collect();
        assert_eq!(labels, ["payload", "load($times)", "run($child)"]);
        assert_eq!(items[0].detail.as_deref(), Some("Payload"));
    });
}

#[test]
fn references_to_a_private_member_include_its_uses_on_a_subclass() {
    let php = r#"<?php
class Base {
    private int $count = 0;
    public function run(Child $child): void {
        echo $child->count;
        echo $this->count;
    }
}
class Child extends Base {}
"#;
    block_on(async {
        let backend = create_test_backend();
        let uri: Uri = "file:///test.php".parse().unwrap();
        open_php(&backend, &uri, php).await;

        let mut declaration = position_of(php, "$count = 0");
        declaration.character += 2;
        for position in [declaration, position_in(php, "$child->count", 9)] {
            let mut lines: Vec<u32> = find_references(&backend, &uri, position, true)
                .await
                .iter()
                .map(|location| location.range.start.line)
                .collect();
            lines.sort_unstable();
            assert_eq!(lines, [2, 4, 5]);
        }
    });
}

/// `static` in the parent's private method is the class the call is made on.
#[test]
fn static_in_a_parents_private_method_names_the_subclass() {
    let php = r#"<?php
class Base {
    /** @return list<static> */
    private function all() { return [$this]; }
    /** @return list<self> */
    private function bases() { return [$this]; }
    public function run(Child $child): void {
        $child->all()[0]->onAll();
        $child->bases()[0]->onBases();
    }
}
class Child extends Base {}
"#;
    assert_eq!(
        access_messages(php),
        [
            "Method Child::onAll() not found",
            "Method Base::onBases() not found",
        ]
    );
    block_on(async {
        let backend = create_test_backend();
        let uri: Uri = "file:///test.php".parse().unwrap();
        open_php(&backend, &uri, php).await;

        let hover = hover_string(&backend, &uri, position_in(php, "$child->all", 9)).await;
        assert!(hover.contains("list<Child>"), "{hover}");
    });
}

/// The lines Find References lists for the member at `position`, its
/// declaration included.
async fn reference_lines(backend: &Backend, uri: &Uri, position: Position) -> Vec<u32> {
    let mut lines: Vec<u32> = find_references(backend, uri, position, true)
        .await
        .iter()
        .map(|location| location.range.start.line)
        .collect();
    lines.sort_unstable();
    lines
}

/// Asserts that each group of `(needle, offset into it)` positions, one line
/// each, is a member of its own: started on any of them, Find References
/// lists exactly the group's lines.
fn assert_separate_members(php: &str, groups: &[&[(&str, usize)]]) {
    block_on(async {
        let backend = create_test_backend();
        let uri: Uri = "file:///test.php".parse().unwrap();
        open_php(&backend, &uri, php).await;
        for group in groups {
            let mut expected: Vec<u32> = group.iter().map(|(n, _)| line_of(php, n)).collect();
            expected.sort_unstable();
            for (needle, inside) in *group {
                let position = position_in(php, needle, *inside);
                assert_eq!(
                    reference_lines(&backend, &uri, position).await,
                    expected,
                    "from `{needle}`"
                );
            }
        }
    });
}

#[test]
fn private_properties_of_a_parent_and_a_child_are_separate() {
    let php = r#"<?php
class Base {
    private int $count = 0;
    public function a(): int { return $this->count; }
    public function c(Child $child): int { return $child->count; }
}
class Child extends Base {
    private int $count = 1;
    public function b(): int { return $this->count + 1; }
}
"#;
    assert_separate_members(
        php,
        &[
            &[
                ("$count = 0", 2),
                ("$this->count;", 8),
                ("$child->count", 9),
            ],
            &[("$count = 1", 2), ("$this->count + 1", 8)],
        ],
    );

    block_on(async {
        let backend = create_test_backend();
        let uri: Uri = "file:///test.php".parse().unwrap();
        open_php(&backend, &uri, php).await;
        let start = position_in(php, "$count = 1", 2);
        let edit = rename(&backend, &uri, start.line, start.character, "total")
            .await
            .unwrap();
        let mut lines: Vec<u32> = edit.changes.unwrap()[&uri]
            .iter()
            .map(|edit| edit.range.start.line)
            .collect();
        lines.sort_unstable();
        assert_eq!(lines, [7, 8]);
    });
}

/// A public or protected member of a subclass does not override the parent's
/// private one, and what inherits from the subclass has the subclass's.
#[test]
fn a_parents_private_member_is_separate_from_a_visible_one_below_it() {
    assert_separate_members(
        r#"<?php
class Base {
    private function load(): int { return 0; }
    private static function make(): int { return 0; }
    private const LIMIT = 0;
    public function a(): void {
        $this->load();
        self::make();
        echo self::LIMIT;
    }
}
class Child extends Base {
    public function load(): int { return 1; }
    public static function make(): int { return 1; }
    public const LIMIT = 1;
}
class GrandChild extends Child {
    public function b(): void {
        echo $this->load();
        echo static::make();
        echo static::LIMIT;
    }
}
"#,
        &[
            &[
                ("load(): int { return 0", 1),
                ("$this->load();\n        self", 8),
            ],
            &[("load(): int { return 1", 1), ("echo $this->load()", 13)],
            &[("make(): int { return 0", 1), ("self::make()", 7)],
            &[("make(): int { return 1", 1), ("static::make()", 9)],
            &[("LIMIT = 0", 1), ("self::LIMIT", 7)],
            &[("LIMIT = 1", 1), ("static::LIMIT", 9)],
        ],
    );
}

/// `parent::` and `self::` calls of an instance method name the same member
/// an instance call does.
#[test]
fn a_private_method_called_through_self_is_the_classs_own() {
    assert_separate_members(
        r#"<?php
class Base {
    private function load(): int { return 0; }
    public function a(): int { return self::load(); }
}
class Child extends Base {
    private function load(): int { return 1; }
    public function b(): int { return self::load() + 1; }
}
"#,
        &[
            &[("load(): int { return 0", 1), ("self::load();", 7)],
            &[("load(): int { return 1", 1), ("self::load() + 1", 7)],
        ],
    );
}

/// The class using a trait has the trait's private member as its own.
#[test]
fn a_traits_private_member_belongs_to_the_class_using_it() {
    assert_separate_members(
        r#"<?php
trait Counts {
    private int $count = 0;
    public function a(): int { return $this->count; }
}
class Base {
    use Counts;
    public function b(): int { return $this->count + 1; }
}
class Child extends Base {
    private int $count = 1;
    public function c(): int { return $this->count + 2; }
}
"#,
        &[
            &[
                ("$count = 0", 2),
                ("$this->count;", 8),
                ("$this->count + 1", 8),
            ],
            &[("$count = 1", 2), ("$this->count + 2", 8)],
        ],
    );
}

/// A private property a `@property` tag documents is read from outside the
/// class through `__get()`.
#[test]
fn a_documented_private_property_keeps_its_outside_references() {
    assert_separate_members(
        r#"<?php
/** @property int $size */
class Box {
    private int $count = 0;
    /** @var int */
    private $size = 0;
    public function __get(string $name): int { return $this->size; }
}
class Crate extends Box {}
function f(Box $box, Crate $crate): void {
    echo $box->size;
    echo $crate->size;
}
"#,
        &[&[
            ("@property int $size", 15),
            ("$size = 0", 2),
            ("$this->size", 8),
            ("$box->size", 7),
            ("$crate->size", 9),
        ]],
    );
}

/// A `@property` tag on a subclass documents a member of its own, apart from
/// the parent's private property.
#[test]
fn a_subclass_tag_is_separate_from_the_parents_private_property() {
    assert_separate_members(
        r#"<?php
class Base {
    private int $size = 0;
    public function __get(string $name): int { return $this->size; }
}
/** @property int $size */
class Crate extends Base {}
function f(Crate $crate): void {
    echo $crate->size;
}
"#,
        &[
            &[("$size = 0", 2), ("$this->size", 8)],
            &[("@property int $size", 15), ("$crate->size", 9)],
        ],
    );
}

/// PHP runs `__call()` or `__callStatic()` for a method the calling scope
/// cannot see, so the call has the handler's type, however it is written.
#[test]
fn an_unreachable_method_answers_with_the_magic_call_handler() {
    let php = r#"<?php
class Payload {}
class Other {}
class Another {}

class Dynamic {
    public function __call(string $name, array $arguments): Other { return new Other(); }
    public static function __callStatic(string $name, array $arguments): Another { return new Another(); }
    private function hidden(): Payload { return new Payload(); }
    protected function guarded(): Payload { return new Payload(); }
    private static function make(): Payload { return new Payload(); }

    public function inside(Dynamic $other): void
    {
        $this->hidden()->onInside();
        $other->hidden()->onInside();
        self::make()->onInside();
        $called = [$this, 'hidden']();
        $called->onInside();
    }
}

class Child extends Dynamic {
    public function run(): void { $this->guarded()->onInside(); }
}

function outside(Dynamic $d): void {
    $d->hidden()->onOther();
    $d->guarded()->onOther();
    $d->hidden(...)()->onOther();
    $called = [$d, 'hidden']();
    $called->onOther();
    $assigned = $d->hidden();
    $assigned->onOther();
    Dynamic::make()->onAnother();
    Dynamic::make(...)()->onAnother();
    $callable = 'Dynamic::make';
    $named = $callable();
    $named->onAnother();
}
"#;
    let expected: Vec<String> = [
        ("Payload", "onInside", 5),
        ("Other", "onOther", 5),
        ("Another", "onAnother", 3),
    ]
    .iter()
    .flat_map(|(class, method, count)| {
        std::iter::repeat_n(format!("Method {class}::{method}() not found"), *count)
    })
    .collect();
    assert_eq!(access_messages(php), expected);
}

/// A `@method` tag beside a method the call cannot see describes what the
/// handler returns for that name, wherever the tag is inherited from.
#[test]
fn an_unreachable_method_answers_with_the_method_tag_beside_it() {
    let php = r#"<?php
class Payload {}
class Other {}

/**
 * @method Other hidden(int $id)
 * @method static Other make()
 * @method T pick<T>(T $value)
 */
class Dynamic {
    public function __call(string $name, array $arguments): mixed { return null; }
    public static function __callStatic(string $name, array $arguments): mixed { return null; }
    private function hidden(): Payload { return new Payload(); }
    private static function make(): Payload { return new Payload(); }
    private function pick(): Payload { return new Payload(); }

    public function inside(Dynamic $other): void
    {
        $this->hidden()->onInside();
        $other->hidden()->onInside();
        self::make()->onInside();
        $called = [$this, 'hidden']();
        $called->onInside();
    }
}

class Child extends Dynamic {
    protected function hidden(): Payload { return new Payload(); }
}

function outside(Dynamic $d, Child $c): void {
    $d->hidden(1)->onOther();
    $assigned = $d->hidden(1);
    $assigned->onOther();
    $d->hidden(...)(1)->onOther();
    $called = [$d, 'hidden'](1);
    $called->onOther();
    $c->hidden(1)->onOther();
    Dynamic::make()->onOther();
    $made = Dynamic::make();
    $made->onOther();
    $d->pick(new Other())->onOther();
    $picked = $d->pick(new Other());
    $picked->onOther();
}
"#;
    let expected: Vec<String> = [("Payload", "onInside", 4), ("Other", "onOther", 9)]
        .iter()
        .flat_map(|(class, method, count)| {
            std::iter::repeat_n(format!("Method {class}::{method}() not found"), *count)
        })
        .collect();
    assert_eq!(access_messages(php), expected);
}

/// The call is checked against the tag's parameters, and has its scalar type.
#[test]
fn a_method_tag_beside_a_private_method_types_the_call_outside_the_class() {
    let php = r#"<?php
/** @method float total(int $scale) */
class Order {
    public function __call(string $name, array $args): mixed { return 1.5; }
    private function total(): string { return ''; }
    public function inside(): void { takesArray($this->total()); }
}
function takesArray(array $value): void {}
function outside(Order $order): void {
    takesArray($order->total(1));
    $total = $order->total(2);
    takesArray($total);
    $order->total('x');
}
"#;
    let messages: Vec<String> = collect_diagnostics_with(
        &create_test_backend(),
        php,
        Backend::collect_slow_diagnostics,
    )
    .into_iter()
    .map(|d| message_text(&d.message).to_string())
    .filter(|m| m.contains("expects"))
    .collect();
    let got: Vec<&str> = messages
        .iter()
        .filter_map(|m| m.rsplit("got ").next())
        .collect();
    assert_eq!(got, ["string", "float", "float", "'x'"], "{messages:?}");
}

/// Completion offers the member the code can reach, once.
#[test]
fn completion_offers_a_method_beside_its_tag_once() {
    let php = r#"<?php
/** @method float total() */
class Order {
    public function __call(string $name, array $args): mixed { return 1.5; }
    private function total(): string { return ''; }
    public function inside(): void { $this->total(); }
}
function outside(Order $order): void { $order->total(); }
"#;
    let backend = create_test_backend();
    let uri: Uri = "file:///test.php".parse().unwrap();
    block_on(open_php(&backend, &uri, php));
    for (access, expected) in [("$this->", "string"), ("$order->", "float")] {
        let at = position_after(php, access);
        let items = block_on(complete_at_opened(&backend, &uri, at.line, at.character));
        let details: Vec<_> = items
            .iter()
            .filter(|i| i.filter_text.as_deref() == Some("total"))
            .map(|i| i.detail.as_deref())
            .collect();
        assert_eq!(details, [Some(expected)], "{access}");
    }
}

/// A handler that declares nothing or `mixed` says nothing about the call,
/// and often passes it on to the method it hides.
#[test]
fn an_unreachable_method_keeps_its_own_type_when_the_handler_declares_none() {
    let php = r#"<?php
class Payload {}
class Vague {
    public function __call(string $name, array $arguments): mixed { return $this->$name(...$arguments); }
    public static function __callStatic(string $name, array $arguments) { return static::$name(...$arguments); }
    protected function hidden(): Payload { return new Payload(); }
    protected static function make(): Payload { return new Payload(); }
}
function outside(Vague $v): void {
    $v->hidden()->onHidden();
    Vague::make()->onMake();
}
"#;
    assert_eq!(
        access_messages(php),
        [
            "Method Payload::onHidden() not found",
            "Method Payload::onMake() not found",
        ]
    );
}

/// Without a handler the call is an error PHP reports, and the type stays
/// the method's own.
#[test]
fn an_unreachable_method_without_a_handler_keeps_its_own_type() {
    let php = r#"<?php
class Payload {}
class Plain { private function hidden(): Payload { return new Payload(); } }
function outside(Plain $p): void {
    $p->hidden()->onPayload();
}
"#;
    assert_eq!(
        access_messages(php),
        [
            "Cannot call private method Plain::hidden() from outside its declaring class",
            "Method Payload::onPayload() not found",
        ]
    );
}

/// A closure bound to another class sees that class's own methods.
#[test]
fn a_bound_closure_reaches_the_private_methods_of_its_class() {
    let php = r#"<?php
class Payload {}
class Other {}
class Bound {
    public function __call(string $name, array $arguments): Other { return new Other(); }
    public static function __callStatic(string $name, array $arguments): Other { return new Other(); }
    private function hidden(): Payload { return new Payload(); }
    private static function make(): Payload { return new Payload(); }
}
class Host {
    /** @param-closure-this Bound $callback */
    public static function bind(callable $callback): void {}
}
class Provider {
    public function boot(): void
    {
        Host::bind(function () {
            $this->hidden()->onHidden();
            self::make()->onMake();
        });
    }
}
"#;
    assert_eq!(
        access_messages(php),
        [
            "Method Payload::onHidden() not found",
            "Method Payload::onMake() not found",
        ]
    );
}

/// A closure a call binds runs in the scope of the class it is bound to,
/// which decides what every call in it sees, however the call is written.
#[test]
fn a_call_in_a_bound_closure_is_judged_from_the_class_it_is_bound_to() {
    let php = r#"<?php
class Payload {}
class Other {}
class Bound {
    public function __call(string $name, array $arguments): Other { return new Other(); }
    public static function __callStatic(string $name, array $arguments): Other { return new Other(); }
    private function hidden(): Payload { return new Payload(); }
    private static function make(): Payload { return new Payload(); }
}
class Provider {
    /** @param-closure-this Bound $callback */
    private function bind(callable $callback): void {}
    public function __call(string $name, array $arguments): Other { return new Other(); }
    private function own(): Payload { return new Payload(); }

    public function boot(Provider $provider): void
    {
        $this->bind(function () use ($provider) {
            [$this, 'hidden']()->onPayload();
            $called = [$this, 'hidden']();
            $called->onPayload();
            $callable = [$this, 'hidden'];
            $callable()->onPayload();
            $other = new Bound();
            $other->hidden()->onPayload();
            [$other, 'hidden']()->onPayload();
            Bound::make()->onPayload();
            $name = 'Bound::make';
            $name()->onPayload();
            $assigned = $other->hidden();
            $assigned->onPayload();
            $made = self::make();
            $made->onPayload();
            $provider->own()->onOther();
            [$provider, 'own']()->onOther();
        });
        (function () { [$this, 'hidden']()->onPayload(); })->call(new Bound());
        [$provider, 'own']()->onPayload();
        [new Bound(), 'hidden']()->onOther();
    }
}
"#;
    let messages = access_messages(php);
    let count = |message: &str| messages.iter().filter(|m| *m == message).count();
    assert_eq!(
        (
            count("Method Payload::onPayload() not found"),
            count("Method Other::onOther() not found"),
            messages.len(),
        ),
        (11, 3, 14),
        "{messages:#?}"
    );
}

/// The methods of a class declared inside a bound closure keep their own
/// `$this` and scope, and a closure bound inside one of them is still bound.
#[test]
fn a_class_declared_in_a_bound_closure_keeps_its_own_scope() {
    let php = r#"<?php
class Bound {}
class Inner {}
class Host {
    /** @param-closure-this Bound $callback */
    public static function bind(callable $callback): void {}
    /** @param-closure-this Inner $callback */
    public static function inner(callable $callback): void {}
}
Host::bind(function () {
    $this->onBound();
    return new class {
        private function mine(): int { return 1; }
        public function run(): void {
            $this->mine();
            self::mine();
            Host::inner(function () { $this->onInner(); });
        }
    };
});
"#;
    assert_eq!(
        access_messages(php),
        [
            "Method Bound::onBound() not found",
            "Method Inner::onInner() not found",
        ]
    );
}

const TAGGED: &str = r#"<?php
class Payload {}
class Other {}
/**
 * @method Other hidden()
 * @method static Other make()
 * @property Other $secret
 */
class Tagged {
    private Payload $secret;
    private Payload $plain;
    public function __call(string $name, array $args): mixed { return null; }
    public static function __callStatic(string $name, array $args): mixed { return null; }
    public function __get(string $name): mixed { return null; }
    private function hidden(): Payload { return new Payload(); }
    private static function make(): Payload { return new Payload(); }
    public function inside(Tagged $other): void {
        $this->hidden();
        $other->hidden();
        self::make();
        $this->secret;
        $other->secret;
    }
}
class Heir extends Tagged {
    protected function hidden(): Payload { return new Payload(); }
}
/** @param-closure-this Tagged $callback */
function bound(\Closure $callback): void {}
function outside(Tagged $outer, Heir $heir): void {
    $outer->hidden();
    Tagged::make();
    $outer->secret;
    $heir->hidden();
    $outer->plain;
    bound(function () use ($outer) { $outer->hidden( ); });
}
"#;

/// Hover, go-to-definition and go-to-type-definition show the tag where the
/// code cannot see the declaration beside it, and the declaration where it
/// can.
#[test]
fn navigation_goes_to_the_tag_beside_a_member_the_code_cannot_see() {
    let hidden = ("@method Other hidden", "private function hidden");
    let make = ("@method static Other make", "private static function make");
    let secret = ("@property Other $secret", "private Payload $secret");
    let cases = [
        ("$outer->hidden();", 9, hidden.0, true),
        ("Tagged::make();", 9, make.0, true),
        ("$outer->secret;", 9, secret.0, true),
        ("$heir->hidden();", 8, hidden.0, true),
        ("$this->hidden();", 8, hidden.1, false),
        ("$other->hidden();", 9, hidden.1, false),
        ("self::make();", 7, make.1, false),
        ("$this->secret;", 8, secret.1, false),
        ("$other->secret;", 9, secret.1, false),
        // No tag describes it, so the declaration is the best answer.
        ("$outer->plain;", 9, "private Payload $plain", false),
        // The closure is bound to the class, so it sees the method.
        ("$outer->hidden( );", 9, hidden.1, false),
    ];
    block_on(async {
        let backend = create_test_backend();
        let uri: Uri = "file:///test.php".parse().unwrap();
        open_php(&backend, &uri, TAGGED).await;

        for (access, offset, declaration, is_tag) in cases {
            let at = position_in(TAGGED, access, offset);
            assert_eq!(
                definition_lines(&backend, &uri, at).await,
                [(uri.clone(), line_of(TAGGED, declaration))],
                "{access}"
            );
            let hover = hover_string(&backend, &uri, at).await;
            assert_eq!(hover.contains("virtual"), is_tag, "{access}: {hover}");
            assert_eq!(hover.contains("private "), !is_tag, "{access}: {hover}");
            assert_eq!(hover.contains("Other"), is_tag, "{access}: {hover}");
            assert!(hover.contains("class Tagged"), "{access}: {hover}");

            if access.contains("plain") {
                continue;
            }
            let types = backend
                .goto_type_definition(TypeDefinitionParams {
                    text_document_position_params: TextDocumentPositionParams {
                        text_document: TextDocumentIdentifier { uri: uri.clone() },
                        position: at,
                    },
                    work_done_progress_params: WorkDoneProgressParams::default(),
                    partial_result_params: PartialResultParams::default(),
                })
                .await
                .unwrap();
            let lines: Vec<u32> = match types {
                Some(TypeDefinitionResponse::Definition(Definition::Location(l))) => {
                    vec![l.range.start.line]
                }
                Some(TypeDefinitionResponse::Definition(Definition::LocationList(l))) => {
                    l.iter().map(|l| l.range.start.line).collect()
                }
                other => panic!("{access}: {other:?}"),
            };
            let class = if is_tag {
                "class Other"
            } else {
                "class Payload"
            };
            assert_eq!(lines, [line_of(TAGGED, class)], "{access}");
        }
    });
}

/// A `@mixin` member answers the access too, and is where it goes.
#[test]
fn navigation_goes_to_the_mixin_member_a_private_one_hides() {
    let php = r#"<?php
class Source {
    public string $name = '';
    public function load(): string { return ''; }
}
/** @mixin Source */
class Proxy {
    private int $name = 0;
    private function load(): int { return 0; }
    public function __call(string $method, array $args): mixed { return null; }
    public function __get(string $property): mixed { return null; }
}
function outside(Proxy $proxy): void {
    $proxy->load();
    $proxy->name;
}
"#;
    block_on(async {
        let backend = create_test_backend();
        let uri: Uri = "file:///test.php".parse().unwrap();
        open_php(&backend, &uri, php).await;
        for (access, declaration) in [
            ("$proxy->load", "public function load"),
            ("$proxy->name", "public string $name"),
        ] {
            let at = position_in(php, access, 9);
            assert_eq!(
                definition_lines(&backend, &uri, at).await,
                [(uri.clone(), line_of(php, declaration))],
                "{access}"
            );
            let hover = hover_string(&backend, &uri, at).await;
            assert!(hover.contains("class Source"), "{access}: {hover}");
        }
    });
}
