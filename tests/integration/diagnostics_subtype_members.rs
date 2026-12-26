use crate::common::{create_psr4_workspace, create_test_backend, message_text};
use phpantom_lsp::Backend;
use tower_lsp_server::gen_lsp_types::*;

fn enable(backend: &Backend) {
    let mut cfg = backend.config();
    cfg.diagnostics.subtype_members = Some(true);
    backend.set_config(cfg);
}

fn collect(backend: &Backend, uri: &str, text: &str) -> Vec<Diagnostic> {
    backend.update_ast(uri, text);
    let mut out = Vec::new();
    backend.collect_unknown_member_diagnostics(uri, text, &mut out);
    out
}

fn diagnostics(text: &str, enabled: bool) -> Vec<Diagnostic> {
    let backend = create_test_backend();
    if enabled {
        enable(&backend);
    }
    collect(&backend, "file:///test.php", text)
}

/// The `(code, message)` of every diagnostic, in order.
fn reported(diags: &[Diagnostic]) -> Vec<(String, String)> {
    diags
        .iter()
        .map(|d| {
            let code = match &d.code {
                Some(Code::String(c)) => c.clone(),
                _ => String::new(),
            };
            (code, message_text(&d.message).to_string())
        })
        .collect()
}

fn subtype(message: &str) -> (String, String) {
    ("subtype_member".to_string(), message.to_string())
}

fn unknown(message: &str) -> (String, String) {
    ("unknown_member".to_string(), message.to_string())
}

const CART: &str = r#"<?php
interface Cart { public function getId(): int; }
class Base { public function getData(): array { return []; } }
/** @method string getCurrency() */
class Quote extends Base implements Cart {
    public function getId(): int { return 1; }
    public function getCustomerId(): int { return 2; }
    public string $note = '';
}
class Proxy implements Cart {
    public function getId(): int { return 3; }
    public function __call(string $name, array $args): mixed { return null; }
}

function f(Cart $cart): void {
    $cart->getCustomerId();
    $cart->getData();
    $cart->getCurrency();
    echo $cart->note;
    $cart->nowhere();
}
"#;

#[test]
fn a_member_only_a_subtype_declares_is_silent_by_default() {
    assert_eq!(
        reported(&diagnostics(CART, false)),
        vec![unknown("Method Cart::nowhere() not found")]
    );
}

#[test]
fn reports_the_subtype_that_declares_the_member_as_a_hint() {
    let diags = diagnostics(CART, true);
    assert_eq!(
        reported(&diags),
        vec![
            subtype("Method Cart::getCustomerId() not found, but subtype Quote declares it"),
            subtype("Method Cart::getData() not found, but subtype Quote declares it"),
            subtype("Method Cart::getCurrency() not found, but subtype Quote declares it"),
            subtype("Property Cart::$note not found, but subtype Quote declares it"),
            unknown("Method Cart::nowhere() not found"),
        ]
    );
    assert!(
        diags[..4]
            .iter()
            .all(|d| d.severity == Some(DiagnosticSeverity::Hint)),
        "got: {diags:?}"
    );
}

#[test]
fn names_the_nearest_subtype() {
    let text = r#"<?php
interface Shape {}
class Polygon implements Shape {}
class Square extends Polygon { public function side(): int { return 1; } }
class Aardvark extends Square {}
function f(Shape $s): void { $s->side(); }
"#;
    assert_eq!(
        reported(&diagnostics(text, true)),
        vec![subtype(
            "Method Shape::side() not found, but subtype Square declares it"
        )]
    );
}

#[test]
fn a_member_on_the_class_written_is_not_looked_up_on_its_subtypes() {
    let text = r#"<?php
class Base {
    public function run(): void {
        static::hook();
        self::hook();
        $this->hook();
    }
}
class Child extends Base {
    public static function hook(): void {}
    public function extra(): void {}
}
function f(): void {
    Base::hook();
    (new Base())->extra();
    (new Base(1))->extra();
}
"#;
    assert_eq!(
        reported(&diagnostics(text, true)),
        vec![
            subtype("Method Base::hook() not found, but subtype Child declares it"),
            unknown("Method Base::hook() not found"),
            subtype("Method Base::hook() not found, but subtype Child declares it"),
            unknown("Method Base::hook() not found"),
            unknown("Method Base::extra() not found"),
            unknown("Method Base::extra() not found"),
        ]
    );
}

#[test]
fn a_final_class_has_no_subtypes_to_ask() {
    let text = r#"<?php
final class Leaf {}
function f(Leaf $leaf): void { $leaf->grow(); }
"#;
    assert_eq!(
        reported(&diagnostics(text, true)),
        vec![unknown("Method Leaf::grow() not found")]
    );
}

const CONTRACT: &str = "<?php
namespace App\\Contracts;
interface Cart {}
";

const CALLER: &str = "<?php
namespace App;
use App\\Contracts\\Cart;
function f(Cart $cart): void { $cart->getCustomerId(); }
";

/// A workspace with `App\Contracts\Cart` and its subtypes on disk, all in
/// the class index and none parsed.
fn on_disk(files: &[(&str, &str)]) -> (Backend, tempfile::TempDir) {
    let mut all = vec![("src/Contracts/Cart.php", CONTRACT)];
    all.extend_from_slice(files);
    let (backend, dir) = create_psr4_workspace(r#"{"autoload":{"psr-4":{"App\\":"src/"}}}"#, &all);
    {
        let mut index = backend.fqn_uri_index().write();
        for (path, _) in &all {
            let fqn = format!(
                "App\\{}",
                path.trim_start_matches("src/")
                    .trim_end_matches(".php")
                    .replace('/', "\\")
            );
            index.insert(fqn, crate::common::file_uri(&dir.path().join(path)));
        }
    }
    enable(&backend);
    (backend, dir)
}

#[test]
fn finds_a_subtype_nothing_has_parsed() {
    let (backend, dir) = on_disk(&[
        (
            "src/Model/Quote.php",
            "<?php
namespace App\\Model;
use App\\Contracts\\Cart as CartContract;
class Quote implements CartContract {}
",
        ),
        (
            "src/Model/Special.php",
            "<?php
namespace App\\Model;
class Special extends Quote { public function getCustomerId(): int { return 1; } }
",
        ),
    ]);
    let uri = crate::common::file_uri(&dir.path().join("src/caller.php"));
    assert_eq!(
        reported(&collect(&backend, &uri, CALLER)),
        vec![subtype(
            "Method App\\Contracts\\Cart::getCustomerId() not found, but subtype App\\Model\\Special declares it"
        )]
    );
}

#[test]
fn an_edited_subtype_is_judged_by_its_edit() {
    let (backend, dir) = on_disk(&[(
        "src/Model/Quote.php",
        "<?php
namespace App\\Model;
use App\\Contracts\\Cart;
class Quote implements Cart { public function getCustomerId(): int { return 1; } }
",
    )]);
    let uri = crate::common::file_uri(&dir.path().join("src/caller.php"));
    assert_eq!(
        reported(&collect(&backend, &uri, CALLER)),
        vec![subtype(
            "Method App\\Contracts\\Cart::getCustomerId() not found, but subtype App\\Model\\Quote declares it"
        )]
    );

    // The editor's copy no longer implements the interface.
    let quote_uri = crate::common::file_uri(&dir.path().join("src/Model/Quote.php"));
    backend.update_ast(
        &quote_uri,
        "<?php
namespace App\\Model;
class Quote { public function getCustomerId(): int { return 1; } }
",
    );
    assert_eq!(
        reported(&collect(&backend, &uri, CALLER)),
        vec![unknown(
            "Method App\\Contracts\\Cart::getCustomerId() not found"
        )]
    );
}
