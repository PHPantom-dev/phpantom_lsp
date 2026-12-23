//! Code of a parent class uses its own private members on an instance of a
//! subclass.  Every feature has to agree on which member that is.

use crate::common::{
    block_on, collect_diagnostics_with, complete_at_opened, create_test_backend, definition_lines,
    find_references, hover_string, line_of, message_text, open_php, position_after, position_in,
    position_of,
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
