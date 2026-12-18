use super::overlay_class;
use crate::Backend;
use crate::types::ClassInfo;

fn parse(source: &str) -> ClassInfo {
    let backend = Backend::new_test();
    backend
        .parse_php_resolved(source)
        .into_iter()
        .next()
        .expect("one class")
}

fn return_type(class: &ClassInfo, method: &str) -> Option<String> {
    class
        .get_method(method)
        .and_then(|m| m.return_type.as_ref())
        .map(ToString::to_string)
}

const REAL: &str = r#"<?php
namespace Vendor;
class Repo {
    /** @return mixed */
    public function find(int $id, bool $lock = false) {}
    public function count(): int { return 0; }
}
"#;

#[test]
fn an_override_corrects_the_types_and_keeps_the_real_signature() {
    let real = parse(REAL);
    let over = parse(
        r#"<?php
namespace Vendor;
class Repo {
    /** @return \stdClass|null */
    public function find(int|string $id) {}
}
"#,
    );

    let merged = overlay_class(&real, &over, false);

    assert_eq!(
        return_type(&merged, "find").as_deref(),
        Some("stdClass|null")
    );
    let find = merged.get_method("find").unwrap();
    let real_find = real.get_method("find").unwrap();
    // The parameter list is the real one, typed where the override says.
    let params: Vec<String> = find.parameters.iter().map(|p| p.name.to_string()).collect();
    assert_eq!(params, ["$id", "$lock"]);
    assert_eq!(
        find.parameters[0]
            .type_hint
            .as_ref()
            .map(ToString::to_string)
            .as_deref(),
        Some("int|string")
    );
    assert_eq!(find.name_offset, real_find.name_offset);
    // What the override does not mention is the real class's.
    assert_eq!(return_type(&merged, "count").as_deref(), Some("int"));
}

#[test]
fn a_bundled_override_adds_nothing_the_real_class_lacks() {
    let real = parse(REAL);
    let over = parse(
        r#"<?php
namespace Vendor;
/**
 * @method static int extra()
 */
class Repo {
    public function missing(): void {}
}
"#,
    );

    let merged = overlay_class(&real, &over, false);

    assert!(merged.get_method("missing").is_none());
    assert!(merged.doc_methods().is_empty());
}

#[test]
fn a_stub_path_adds_what_the_real_class_lacks() {
    let real = parse(REAL);
    let over = parse(
        r#"<?php
namespace Vendor;
class Repo {
    public function missing(): void {}
}
"#,
    );

    let merged = overlay_class(&real, &over, true);

    let missing = merged.get_method("missing").expect("added");
    // It has no position in the real class's file.
    assert_eq!(missing.name_offset, 0);
    assert!(merged.get_method("find").is_some());
}

#[test]
fn an_override_corrects_a_method_tag() {
    let real = parse(
        r#"<?php
namespace Facades;
/**
 * @method static mixed remember(string $key, int $ttl, \Closure $callback)
 */
class Cache {}
"#,
    );
    let over = parse(
        r#"<?php
namespace Facades;
/**
 * @method static T remember<T>(string $key, \Closure(): T $callback)
 */
class Cache {}
"#,
    );

    let merged = overlay_class(&real, &over, false);

    let remember = &merged.doc_methods()[0];
    assert_eq!(
        remember
            .return_type
            .as_ref()
            .map(ToString::to_string)
            .as_deref(),
        Some("T")
    );
    let params: Vec<String> = remember
        .parameters
        .iter()
        .map(|p| p.name.to_string())
        .collect();
    assert_eq!(params, ["$key", "$ttl", "$callback"]);
    assert_eq!(
        remember.template_bindings(),
        [(crate::atom::atom("T"), crate::atom::atom("$callback"))]
    );
}

#[test]
fn an_override_method_corrects_a_method_tag() {
    let real = parse(
        r#"<?php
namespace Facades;
/**
 * @method static \Vendor\Command command(string $signature, \Closure $callback)
 */
class Artisan {}
"#,
    );
    let over = parse(
        r#"<?php
namespace Facades;
class Artisan {
    /** @param-closure-this \Vendor\ClosureCommand $callback */
    public static function command($signature, $callback) {}
}
"#,
    );

    let merged = overlay_class(&real, &over, false);

    // It stays a tag, not a method the real class declares.
    assert!(merged.methods.is_empty());
    let command = &merged.doc_methods()[0];
    let callback = &command.parameters[1];
    assert_eq!(
        callback
            .closure_this_type
            .as_ref()
            .map(ToString::to_string)
            .as_deref(),
        Some("Vendor\\ClosureCommand")
    );
    // The tag's own types stay where the override says nothing.
    assert_eq!(
        callback
            .type_hint
            .as_ref()
            .map(ToString::to_string)
            .as_deref(),
        Some("Closure")
    );
    assert_eq!(
        command
            .return_type
            .as_ref()
            .map(ToString::to_string)
            .as_deref(),
        Some("Vendor\\Command")
    );
}

#[test]
fn bundled_overrides_parse() {
    let backend = Backend::new_test();
    let overrides = backend.bundled_overrides();
    assert!(overrides.contains_key(&crate::atom::atom(
        "Illuminate\\Database\\Eloquent\\Builder"
    )));
    // A template the override declares is a template, not a class of its
    // namespace.
    let builder = &overrides[&crate::atom::atom("Illuminate\\Database\\Eloquent\\Builder")];
    assert_eq!(
        return_type(builder, "paginate").as_deref(),
        Some("Illuminate\\Pagination\\LengthAwarePaginator<int, TModel>")
    );
}
