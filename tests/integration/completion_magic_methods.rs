use crate::common::{
    complete_at, completion_response, create_test_backend, open_php, position_after,
};
use phpantom_lsp::types::PhpVersion;
use tower_lsp_server::gen_lsp_types::*;

/// The class under test declares several magic methods plus an ordinary
/// dunder-prefixed method and a couple of regular methods.
const SOURCE: &str = concat!(
    "<?php\n",
    "class X {\n",
    "    public function __invoke(): void {}\n",
    "    public function __test(): void {}\n",
    "    public function __toString(): string { return 'a'; }\n",
    "    public function apply(): void {}\n",
    "    public function zip(): void {}\n",
    "}\n",
    "$x = new X();\n",
    "$x->\n",
);

/// Implemented magic methods are offered in member completion, but sorted
/// after the regular methods so they never appear at the top of the list.
#[tokio::test]
async fn test_magic_methods_offered_but_sorted_last() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///magic_sort.php").unwrap();

    open_php(&backend, &uri, SOURCE).await;

    // Cursor after `$x->` on line 9.
    let result = completion_response(&backend, &uri, 9, 4, None)
        .await
        .unwrap();

    let items = match result {
        CompletionResponse::CompletionItemList(items)
        | CompletionResponse::CompletionList(CompletionList { items, .. }) => items,
    };

    let method_names: Vec<&str> = items
        .iter()
        .filter(|i| i.kind == Some(CompletionItemKind::Method))
        .filter_map(|i| i.filter_text.as_deref())
        .collect();

    // The implemented magic methods are offered.
    for name in ["__invoke", "__toString"] {
        assert!(
            method_names.contains(&name),
            "Implemented magic method {name} should be offered, got: {method_names:?}"
        );
    }
    // Regular methods (including the ordinary dunder method) are offered too.
    for name in ["apply", "zip", "__test"] {
        assert!(
            method_names.contains(&name),
            "Method {name} should be offered, got: {method_names:?}"
        );
    }

    // Every regular method must sort before every magic method, so the magic
    // methods land at the bottom of the popup rather than the top.
    let sort_text = |name: &str| -> String {
        items
            .iter()
            .find(|i| i.filter_text.as_deref() == Some(name))
            .and_then(|i| i.sort_text.clone())
            .unwrap_or_default()
    };
    let last_regular = ["apply", "zip", "__test"]
        .iter()
        .map(|n| sort_text(n))
        .max()
        .unwrap();
    let first_magic = ["__invoke", "__toString"]
        .iter()
        .map(|n| sort_text(n))
        .min()
        .unwrap();
    assert!(
        last_regular < first_magic,
        "All regular methods should sort before the magic methods"
    );
}

async fn complete_after(content: &str, needle: &str) -> Vec<CompletionItem> {
    complete_after_on(PhpVersion::new(8, 5), content, needle).await
}

async fn complete_after_on(
    version: PhpVersion,
    content: &str,
    needle: &str,
) -> Vec<CompletionItem> {
    let backend = create_test_backend();
    backend.set_php_version(version);
    let uri = Uri::parse("file:///magic_decl.php").unwrap();
    let pos = position_after(content, needle);
    complete_at(&backend, &uri, content, pos.line, pos.character).await
}

fn find_item<'a>(items: &'a [CompletionItem], name: &str) -> &'a CompletionItem {
    items
        .iter()
        .find(|i| i.filter_text.as_deref() == Some(name))
        .unwrap_or_else(|| {
            panic!(
                "{name} should be offered, got: {:?}",
                items
                    .iter()
                    .map(|i| i.filter_text.as_deref().unwrap_or(&i.label))
                    .collect::<Vec<_>>()
            )
        })
}

#[tokio::test]
async fn test_magic_method_stubs_at_class_body_dunder_prefix() {
    let text = "<?php\nclass Foo {\n    __\n}\n";
    let items = complete_after(text, "    __").await;

    assert_eq!(
        items
            .iter()
            .filter(|i| i.kind == Some(CompletionItemKind::Method))
            .count(),
        17,
        "all 17 magic methods should be offered in an empty class body"
    );

    let to_string = find_item(&items, "__toString");
    assert_eq!(
        to_string.insert_text.as_deref(),
        Some("public function __toString(): string\n{\n    $0\n}")
    );
    assert!(
        to_string.additional_text_edits.is_none(),
        "magic method stubs must not insert #[\\Override]"
    );

    let call_static = find_item(&items, "__callStatic");
    assert!(
        call_static
            .insert_text
            .as_deref()
            .is_some_and(|s| s.starts_with(
                "public static function __callStatic(string \\$name, array \\$arguments): mixed"
            ))
    );

    let set = find_item(&items, "__set");
    assert_eq!(
        set.insert_text.as_deref(),
        Some("public function __set(string \\$name, mixed \\$value): void\n{\n    $0\n}")
    );
}

#[tokio::test]
async fn test_magic_method_stubs_after_function_keyword() {
    let text = "<?php\nclass Foo {\n    function __\n}\n";
    let items = complete_after(text, "function __").await;
    assert_eq!(
        find_item(&items, "__toString").insert_text.as_deref(),
        Some("__toString(): string\n{\n    $0\n}"),
        "after `function` only the signature follows the method name"
    );
    assert_eq!(
        find_item(&items, "__construct").insert_text.as_deref(),
        Some("__construct()\n{\n    $0\n}")
    );
    let names: Vec<&str> = items
        .iter()
        .filter_map(|i| i.filter_text.as_deref())
        .collect();
    assert!(!names.contains(&"__callStatic"));
    assert!(!names.contains(&"__set_state"));
    assert_eq!(names.len(), 15);

    let narrowed = complete_after(
        "<?php\nclass Foo {\n    public function __con\n}\n",
        "function __con",
    )
    .await;
    let names: Vec<&str> = narrowed
        .iter()
        .filter_map(|i| i.filter_text.as_deref())
        .collect();
    assert_eq!(names, vec!["__construct"], "narrowed names: {names:?}");
}

#[tokio::test]
async fn test_already_declared_magic_methods_not_offered() {
    let text = "<?php\nclass Foo {\n    public function __GET(string $name): mixed { return $name; }\n    __\n}\n";
    let items = complete_after(text, "    __").await;
    let names: Vec<&str> = items
        .iter()
        .filter_map(|i| i.filter_text.as_deref())
        .collect();
    assert!(!names.contains(&"__get"));
    assert!(names.contains(&"__set"), "bare `__` names were: {names:?}");

    let after_fn = complete_after(
        "<?php\nclass Foo {\n    public function __get(string $name): mixed { return $name; }\n    function __\n}\n",
        "function __",
    )
    .await;
    let names_after_fn: Vec<&str> = after_fn
        .iter()
        .filter_map(|i| i.filter_text.as_deref())
        .collect();
    assert!(!names_after_fn.contains(&"__get"));
    assert!(names_after_fn.contains(&"__set"));
}

#[tokio::test]
async fn test_magic_method_stubs_coexist_with_overrides_and_skip_invalid_contexts() {
    let text = "<?php\nclass Base { public function boot(): void {} }\nclass Child extends Base {\n    function __\n    public function __toString(): string { return ''; }\n}\n";
    // `function __` offers magic methods even when parent overrides match nothing.
    let items = complete_after(text, "    function __").await;
    find_item(&items, "__call");

    // Non-dunder prefixes do not pull in magic stubs.
    let keywords = complete_after("<?php\nclass Foo {\n    pub\n}\n", "    pub").await;
    assert!(keywords.iter().all(|i| !i.label.starts_with("__")));

    // Interfaces and property positions do not offer method stubs.
    let iface = complete_after("<?php\ninterface Foo {\n    __\n}\n", "    __").await;
    assert!(iface.iter().all(|i| i.label != "__toString()"));
    let dollar = complete_after("<?php\nclass Foo {\n    $__\n}\n", "$__").await;
    assert!(dollar.iter().all(|i| !i.label.starts_with("__toString(")));
}

fn offered_names(items: &[CompletionItem]) -> Vec<&str> {
    items
        .iter()
        .filter_map(|i| i.filter_text.as_deref())
        .filter(|name| name.starts_with("__"))
        .collect()
}

#[tokio::test]
async fn test_magic_method_stubs_offered_from_the_first_underscore() {
    let items = complete_after("<?php\nclass Foo {\n    _\n}\n", "    _").await;
    assert_eq!(offered_names(&items).len(), 17);

    let items = complete_after("<?php\nclass Foo {\n    function _\n}\n", "function _").await;
    assert_eq!(offered_names(&items).len(), 15);
}

#[tokio::test]
async fn test_magic_method_stubs_fit_the_modifiers_before_function() {
    for modifiers in ["public static", "static public", "final STATIC"] {
        let line = format!("{modifiers} function __");
        let text = format!("<?php\nclass Foo {{\n    {line}\n}}\n");
        let items = complete_after(&text, &line).await;
        assert_eq!(
            offered_names(&items),
            ["__callStatic", "__set_state"],
            "after `{line}`"
        );
    }

    // PHP warns about any other magic method that is not public.
    let items = complete_after(
        "<?php\nclass Foo {\n    private function __\n}\n",
        "private function __",
    )
    .await;
    assert_eq!(
        offered_names(&items),
        ["__clone", "__construct", "__destruct"]
    );

    // The modifiers of the member above do not count.
    let items = complete_after(
        "<?php\nclass Foo {\n    private static int $a;\n    function __\n}\n",
        "function __",
    )
    .await;
    assert_eq!(offered_names(&items).len(), 15);
}

#[tokio::test]
async fn test_inherited_magic_method_keeps_the_parent_signature() {
    let text = concat!(
        "<?php\n",
        "class Model {\n",
        "    public function __construct(protected array $attributes = []) {}\n",
        "    /** @param string $key */\n",
        "    public function __get($key) { return $key; }\n",
        "    public function __isset(string $key): bool { return true; }\n",
        "    final public function __call($method, $args) { return null; }\n",
        "    private function __clone() {}\n",
        "}\n",
        "class User extends Model {\n",
        "    __\n",
        "}\n",
    );
    let items = complete_after(text, "User extends Model {\n    __").await;
    let get = find_item(&items, "__get");
    assert_eq!(
        get.insert_text.as_deref(),
        Some("public function __get(\\$key): mixed\n{\n    $0\n}"),
        "narrowing the untyped parameter would be a fatal error"
    );
    assert_eq!(get.detail.as_deref(), Some("override · Model"));
    assert_eq!(
        get.additional_text_edits.as_ref().unwrap()[0].new_text,
        "    #[\\Override]\n"
    );

    let isset = find_item(&items, "__isset");
    assert_eq!(isset.label, "__isset(string $key): bool");

    let construct = find_item(&items, "__construct");
    assert_eq!(construct.label, "__construct(array $attributes = [])");
    assert!(
        construct.additional_text_edits.is_none(),
        "PHP rejects #[\\Override] on a constructor"
    );

    let names = offered_names(&items);
    assert!(!names.contains(&"__call"), "a final method, got: {names:?}");
    assert_eq!(names.iter().filter(|n| **n == "__get").count(), 1);

    let clone = find_item(&items, "__clone");
    assert_eq!(clone.label, "__clone(): void");
    assert!(clone.additional_text_edits.is_none());
}

#[tokio::test]
async fn test_magic_method_stubs_before_php_8() {
    let text = "<?php\nclass Foo {\n    __\n}\n";
    let items = complete_after_on(PhpVersion::new(7, 4), text, "    __").await;
    assert_eq!(find_item(&items, "__get").label, "__get(string $name)");
    assert_eq!(
        find_item(&items, "__set").label,
        "__set(string $name, $value): void"
    );
    assert_eq!(find_item(&items, "__clone").label, "__clone()");
    assert_eq!(
        find_item(&items, "__toString").label,
        "__toString(): string"
    );
}

#[tokio::test]
async fn test_abstract_function_completes_without_a_body() {
    let text = concat!(
        "<?php\n",
        "interface Handler { public function handle(string $job): void; }\n",
        "trait Hashes { public function hash(): string { return ''; } }\n",
        "abstract class Base implements Handler {\n",
        "    abstract protected function hasWork(): bool;\n",
        "    public function halt(): void {}\n",
        "    public function __get(string $name): mixed { return null; }\n",
        "}\n",
        "abstract class Child extends Base {\n",
        "    use Hashes;\n",
        "    abstract public function ha\n",
        "}\n",
    );
    let items = complete_after(text, "abstract public function ha").await;
    let inserted = |name| find_item(&items, name).insert_text.as_deref();
    assert_eq!(inserted("handle"), Some("handle(string \\$job): void;"));
    assert_eq!(inserted("hasWork"), Some("hasWork(): bool;"));
    assert_eq!(inserted("hash"), Some("hash(): string;"));
    assert!(
        !items
            .iter()
            .any(|i| i.filter_text.as_deref() == Some("halt")),
        "PHP rejects making a concrete parent method abstract"
    );

    let magic = text.replace("public function ha\n", "public function __\n");
    let items = complete_after(&magic, "abstract public function __").await;
    assert_eq!(
        find_item(&items, "__toString").insert_text.as_deref(),
        Some("__toString(): string;")
    );
    assert!(!offered_names(&items).contains(&"__get"));

    // Without `abstract`, the body and the concrete method are back.
    let concrete = text.replace(
        "abstract public function ha\n",
        "final public function ha\n",
    );
    let items = complete_after(&concrete, "final public function ha").await;
    assert_eq!(
        find_item(&items, "halt").insert_text.as_deref(),
        Some("halt(): void\n{\n    $0\n}")
    );
}
