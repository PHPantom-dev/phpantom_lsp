use super::*;
use crate::classmap_scanner::{WorkspaceScanResult, find_symbols};

fn aliases_in(content: &str) -> Vec<(String, String)> {
    crate::parser::with_parsed_program(content, "test", |program, _| {
        extract_class_aliases(program.statements.iter())
    })
    .into_iter()
    .map(|ClassAlias { alias, class }| (alias, class))
    .collect()
}

fn pair(alias: &str, class: &str) -> (String, String) {
    (alias.to_string(), class.to_string())
}

#[test]
fn reads_every_static_form() {
    let aliases = aliases_in(
        r#"<?php
namespace core;

use Other\Thing as Imported;

class_alias(url::class, \moodle_url::class);
class_alias(url::class, Relative::class);
class_alias(Imported::class, 'from_import');
class_alias('core\url', 'string_alias');
class_alias("core\\url", "Double\\Quoted");
class_alias(url::class, __NAMESPACE__ . '\Joined');
class_alias(alias: Named::class, class: url::class);
\CLASS_ALIAS(url::class, Shouted::class, false);
if (!class_exists('guarded')) {
    class_alias(url::class, 'guarded');
}
"#,
    );
    assert_eq!(
        aliases,
        vec![
            pair("moodle_url", "core\\url"),
            pair("core\\Relative", "core\\url"),
            pair("from_import", "Other\\Thing"),
            pair("string_alias", "core\\url"),
            pair("Double\\Quoted", "core\\url"),
            pair("core\\Joined", "core\\url"),
            pair("core\\Named", "core\\url"),
            pair("core\\Shouted", "core\\url"),
            pair("guarded", "core\\url"),
        ]
    );
}

#[test]
fn each_namespace_block_reads_its_own_imports() {
    let aliases = aliases_in(
        r#"<?php
namespace A {
    use Lib\Thing;
    class_alias(Thing::class, 'first');
}
namespace B {
    class_alias(Thing::class, 'second');
}
namespace {
    class_alias(B\Thing::class, 'third');
}
"#,
    );
    assert_eq!(
        aliases,
        vec![
            pair("first", "Lib\\Thing"),
            pair("second", "B\\Thing"),
            pair("third", "B\\Thing"),
        ]
    );
}

#[test]
fn skips_calls_that_only_run_when_called_or_name_nothing_static() {
    let aliases = aliases_in(
        r#"<?php
class Holder {
    public function register(): void {
        class_alias(self::class, 'in_method');
    }
}
function register_alias(): void {
    class_alias(Holder::class, 'in_function');
}
class_alias(Holder::class, $name);
class_alias(Holder::class, 'prefix_' . $name);
class_alias(Holder::class, static::class);
class_alias(Holder::class, 'Holder');
class_alias(Holder::class, '');
"#,
    );
    assert!(aliases.is_empty(), "{aliases:?}");
}

fn alias(alias: &str, class: &str) -> ClassAlias {
    ClassAlias {
        alias: alias.to_string(),
        class: class.to_string(),
    }
}

#[test]
fn a_parse_replaces_what_the_scan_and_the_last_parse_found() {
    let mut index = ClassAliasIndex::default();
    index.note_discovered("scanned".into(), "file:///a.php".into());
    index.note_discovered("kept".into(), "file:///a.php".into());
    assert!(index.get("SCANNED").unwrap().class.is_none());

    let changed = index.publish("file:///a.php", vec![alias("kept", "Real")]);
    let changed: Vec<_> = changed.iter().map(|c| c.alias.as_str()).collect();
    assert_eq!(changed, vec!["scanned", "kept"]);
    assert!(index.get("scanned").is_none());
    assert_eq!(index.get("kept").unwrap().class.as_deref(), Some("Real"));

    let changed = index.publish("file:///a.php", vec![alias("kept", "Other")]);
    assert!(changed[0].was_resolved);
    assert_eq!(index.get("kept").unwrap().class.as_deref(), Some("Other"));

    assert!(index.publish("file:///a.php", Vec::new())[0].was_resolved);
    assert!(index.get("kept").is_none());
    assert!(!index.declares_any("file:///a.php"));
}

#[test]
fn the_first_file_to_declare_an_alias_keeps_it() {
    let mut index = ClassAliasIndex::default();
    index.publish("file:///a.php", vec![alias("shared", "A")]);
    index.publish("file:///b.php", vec![alias("shared", "B")]);
    assert_eq!(index.get("shared").unwrap().class.as_deref(), Some("A"));

    // Dropping the losing file leaves the winner's alias alone.
    assert!(index.withdraw(|uri| uri == "file:///b.php").is_empty());
    assert_eq!(index.get("shared").unwrap().uri, "file:///a.php");
    assert_eq!(index.withdraw(|uri| uri == "file:///a.php").len(), 1);
    assert!(index.get("shared").is_none());
}

const URL_FILE: &str = r#"<?php
namespace core;

class url
{
    public function out(): string { return ''; }
}

class_alias(url::class, \moodle_url::class);
"#;

#[test]
fn an_alias_resolves_to_the_class_it_names() {
    let backend = Backend::new_test();
    backend.update_ast("file:///url.php", URL_FILE);

    let class = backend
        .find_or_load_class("Moodle_URL")
        .expect("alias resolves");
    assert_eq!(class.fqn().as_str(), "core\\url");
}

#[test]
fn an_alias_found_by_the_scan_parses_its_file_on_lookup() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("url.php");
    std::fs::write(&path, URL_FILE).unwrap();
    let backend = Backend::new_test();
    backend.symbols.merge_scan(WorkspaceScanResult::from_file(
        find_symbols(URL_FILE.as_bytes()),
        &path,
    ));

    let class = backend
        .find_or_load_class("moodle_url")
        .expect("alias resolves");
    assert_eq!(class.fqn().as_str(), "core\\url");
    let site = backend
        .symbols
        .class_aliases
        .read()
        .get("moodle_url")
        .cloned();
    assert_eq!(site.unwrap().class.as_deref(), Some("core\\url"));
}

#[test]
fn an_alias_written_with_an_imported_name_parses_its_file_on_lookup() {
    const FILE: &str = "<?php\nnamespace App;\nuse Vendor\\Legacy\\OldName;\nclass NewName {}\nclass_alias(NewName::class, OldName::class);\n";
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("new_name.php");
    std::fs::write(&path, FILE).unwrap();
    let backend = Backend::new_test();
    backend.symbols.merge_scan(WorkspaceScanResult::from_file(
        find_symbols(FILE.as_bytes()),
        &path,
    ));

    let class = backend
        .find_or_load_class("Vendor\\Legacy\\OldName")
        .expect("alias resolves");
    assert_eq!(class.fqn().as_str(), "App\\NewName");
}

#[test]
fn an_alias_of_an_alias_resolves_and_a_cycle_resolves_to_nothing() {
    let backend = Backend::new_test();
    backend.update_ast(
        "file:///chain.php",
        r#"<?php
class Real {}
class_alias('Real', 'First');
class_alias('First', 'Second');
class_alias('Loop', 'Back');
class_alias('Back', 'Loop');
"#,
    );
    assert_eq!(
        backend.find_or_load_class("Second").unwrap().fqn().as_str(),
        "Real"
    );
    assert!(backend.find_or_load_class("Loop").is_none());
    assert!(backend.find_or_load_class("Back").is_none());
}

#[test]
fn a_declared_class_wins_over_an_alias_of_its_name() {
    let backend = Backend::new_test();
    backend.update_ast(
        "file:///both.php",
        "<?php class Real {} class Taken {} class_alias('Real', 'Taken');",
    );
    assert_eq!(
        backend.find_or_load_class("Taken").unwrap().fqn().as_str(),
        "Taken"
    );
}

#[test]
fn editing_an_alias_away_or_in_changes_what_the_name_resolves_to() {
    let backend = Backend::new_test();
    backend.update_ast("file:///real.php", "<?php class Real {} class Other {}");
    assert!(backend.find_or_load_class("Legacy").is_none());

    backend.update_ast("file:///compat.php", "<?php class_alias('Real', 'Legacy');");
    assert_eq!(
        backend.find_or_load_class("Legacy").unwrap().fqn().as_str(),
        "Real"
    );

    backend.update_ast(
        "file:///compat.php",
        "<?php class_alias('Other', 'Legacy');",
    );
    assert_eq!(
        backend.find_or_load_class("Legacy").unwrap().fqn().as_str(),
        "Other"
    );

    backend.update_ast("file:///compat.php", "<?php");
    assert!(backend.find_or_load_class("Legacy").is_none());
}
