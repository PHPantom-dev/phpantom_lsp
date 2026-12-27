//! A name `class_alias()` gives a class reads as that class in every
//! feature: completion, hover, go-to-definition, references and diagnostics.

use crate::common::{
    apply_edits, complete_at, complete_labels_at, create_initialized_psr4_workspace,
    create_test_backend, edits_for_uri, file_uri, find_references, goto_definition_at,
    hover_text_at, implementation_at, open_php, rename, rename_result, write_file_at,
};
use std::path::Path;
use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::*;

const URL_FILE: &str = concat!(
    "<?php\n",                                         // 0
    "namespace core;\n",                               // 1
    "\n",                                              // 2
    "class url\n",                                     // 3
    "{\n",                                             // 4
    "    public function out(): string\n",             // 5
    "    {\n",                                         // 6
    "        return '';\n",                            // 7
    "    }\n",                                         // 8
    "}\n",                                             // 9
    "\n",                                              // 10
    "class_alias(url::class, \\moodle_url::class);\n", // 11
    "class_alias(url::class, legacy_url::class);\n",   // 12
);

#[tokio::test]
async fn members_complete_through_an_alias_declared_in_another_file() {
    let backend = create_test_backend();
    let url_uri = Uri::parse("file:///url.php").unwrap();
    open_php(&backend, &url_uri, URL_FILE).await;

    let uri = Uri::parse("file:///index.php").unwrap();
    let text = concat!(
        "<?php\n",                    // 0
        "$url = new moodle_url();\n", // 1
        "$url->\n",                   // 2
    );
    let labels = complete_labels_at(&backend, &uri, text, 2, 6).await;
    assert!(labels.iter().any(|l| l.starts_with("out")), "{labels:?}");
}

#[tokio::test]
async fn class_name_completion_offers_an_alias() {
    let backend = create_test_backend();
    let url_uri = Uri::parse("file:///url.php").unwrap();
    open_php(&backend, &url_uri, URL_FILE).await;

    let uri = Uri::parse("file:///index.php").unwrap();
    let text = concat!(
        "<?php\n",              // 0
        "namespace App;\n",     // 1
        "$url = new moodle_\n", // 2
    );
    let items = complete_at(&backend, &uri, text, 2, 18).await;
    let item = items
        .iter()
        .find(|i| i.label == "moodle_url")
        .unwrap_or_else(|| panic!("{:?}", items.iter().map(|i| &i.label).collect::<Vec<_>>()));
    let edits = item.additional_text_edits.as_deref().unwrap_or_default();
    assert!(
        edits.iter().any(|e| e.new_text.contains("use moodle_url;")),
        "{edits:?}"
    );
}

#[tokio::test]
async fn class_name_completion_filters_an_alias_by_the_class_it_names() {
    let backend = create_test_backend();
    let lib_uri = Uri::parse("file:///lib.php").unwrap();
    let lib = concat!(
        "<?php\n",
        "namespace Lib;\n",
        "interface Renderer {}\n",
        "class Page {}\n",
        "class_alias(Renderer::class, 'Legacy\\\\OldRenderer');\n",
        "class_alias(Page::class, 'Legacy\\\\OldPage');\n",
    );
    open_php(&backend, &lib_uri, lib).await;

    let uri = Uri::parse("file:///index.php").unwrap();
    let text = concat!(
        "<?php\n",                  // 0
        "new Old\n",                // 1
        "class X implements Old\n", // 2
        "new Legacy\\Old\n",        // 3
    );
    let after_new = complete_labels_at(&backend, &uri, text, 1, 7).await;
    assert!(after_new.iter().any(|l| l == "OldPage"), "{after_new:?}");
    assert!(
        !after_new.iter().any(|l| l == "OldRenderer"),
        "{after_new:?}"
    );

    let qualified = complete_labels_at(&backend, &uri, text, 3, 14).await;
    assert!(
        qualified.iter().any(|l| l == "Legacy\\OldPage"),
        "{qualified:?}"
    );

    let items = complete_at(&backend, &uri, text, 2, 22).await;
    let labels: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
    assert!(!labels.contains(&"OldPage"), "{labels:?}");
    let renderer = items
        .iter()
        .find(|i| i.label == "OldRenderer")
        .unwrap_or_else(|| panic!("{labels:?}"));
    let edits = renderer
        .additional_text_edits
        .as_deref()
        .unwrap_or_default();
    assert!(
        edits
            .iter()
            .any(|e| e.new_text.contains("use Legacy\\OldRenderer;")),
        "{edits:?}"
    );
}

#[tokio::test]
async fn hover_and_definition_on_an_alias_show_the_class_it_names() {
    let backend = create_test_backend();
    let url_uri = Uri::parse("file:///url.php").unwrap();
    open_php(&backend, &url_uri, URL_FILE).await;

    let uri = Uri::parse("file:///index.php").unwrap();
    let text = concat!(
        "<?php\n",                                   // 0
        "function show(moodle_url $url): void {}\n", // 1
    );
    open_php(&backend, &uri, text).await;

    let hover = hover_text_at(&backend, &uri, 1, 16)
        .await
        .unwrap_or_default();
    assert!(hover.contains("class url"), "{hover}");

    let location = match goto_definition_at(&backend, &uri, 1, 16).await {
        Some(DefinitionResponse::Definition(Definition::Location(location))) => location,
        Some(DefinitionResponse::Definition(Definition::LocationList(mut locations)))
            if !locations.is_empty() =>
        {
            locations.remove(0)
        }
        other => panic!("expected a location, got {other:?}"),
    };
    assert_eq!(location.uri, url_uri);
    assert_eq!(location.range.start.line, 3, "{location:?}");
}

/// A rename changes the class the alias names, and the alias keeps its own
/// name, which the string that declares it still gives.
#[tokio::test]
async fn an_alias_with_the_short_name_of_its_class_is_a_reference_and_is_not_renamed() {
    let backend = create_test_backend();
    let class = Uri::parse("file:///src/Order.php").unwrap();
    let declaration =
        "<?php\nnamespace App;\nclass Order {}\nclass_alias(Order::class, 'Order');\n";
    let shop = Uri::parse("file:///shop.php").unwrap();
    let usage = "<?php\n$old = new Order();\n$new = new \\App\\Order();\n";
    open_php(&backend, &class, declaration).await;
    open_php(&backend, &shop, usage).await;

    let lines: Vec<(String, u32)> = find_references(&backend, &class, Position::new(2, 6), false)
        .await
        .iter()
        .map(|found| (found.uri.to_string(), found.range.start.line))
        .collect();
    assert_eq!(
        lines,
        [(&shop, 1), (&shop, 2), (&class, 3)].map(|(uri, line)| (uri.to_string(), line))
    );

    let edit = rename(&backend, &class, 2, 6, "Sale").await.unwrap();
    assert_eq!(
        apply_edits(usage, &edits_for_uri(&edit, &shop)),
        usage.replace("App\\Order", "App\\Sale")
    );
    assert_eq!(
        apply_edits(declaration, &edits_for_uri(&edit, &class)),
        "<?php\nnamespace App;\nclass Sale {}\nclass_alias(Sale::class, 'Order');\n"
    );
}

/// An alias may be in a namespace, name another alias, or be declared in
/// another file than the class. One that a class of the same name takes over
/// is not a name of the aliased class.
#[tokio::test]
async fn every_alias_of_a_class_is_a_reference_to_it_and_its_constructor() {
    let backend = create_test_backend();
    let class = Uri::parse("file:///src/Order.php").unwrap();
    let declaration = concat!(
        "<?php\n",                                // 0
        "namespace App;\n",                       // 1
        "class Order {\n",                        // 2
        "    public function __construct() {}\n", // 3
        "}\n",                                    // 4
        "class_alias(Order::class, 'Order');\n",  // 5
        "class Rush extends Order {}\n",          // 6
    );
    let compat = Uri::parse("file:///compat.php").unwrap();
    let aliases = concat!(
        "<?php\n",
        "class_alias('App\\Order', 'Sale');\n",
        "class_alias('Sale', 'Legacy\\Purchase');\n",
        "class_alias('App\\Order', 'Taken');\n",
        "class_alias('App\\Rush', 'Hurry');\n",
        "class Taken {}\n",
    );
    let shop = Uri::parse("file:///shop.php").unwrap();
    let usage = concat!(
        "<?php\n",                        // 0
        "namespace Shop;\n",              // 1
        "use Legacy\\Purchase as Buy;\n", // 2
        "new \\Sale();\n",                // 3
        "new \\SALE();\n",                // 4
        "new Buy();\n",                   // 5
        "new \\Order();\n",               // 6
        "new \\Taken();\n",               // 7
        "new Sale();\n",                  // 8
        "new \\Hurry();\n",               // 9
    );
    open_php(&backend, &class, declaration).await;
    open_php(&backend, &compat, aliases).await;
    open_php(&backend, &shop, usage).await;

    let in_shop = async |position| -> Vec<u32> {
        find_references(&backend, &class, position, false)
            .await
            .iter()
            .filter(|found| found.uri == shop)
            .map(|found| found.range.start.line)
            .collect()
    };
    assert_eq!(in_shop(Position::new(2, 6)).await, [2, 3, 4, 5, 6]);
    assert_eq!(in_shop(Position::new(3, 21)).await, [3, 4, 5, 6, 9]);

    let edit = rename(&backend, &class, 2, 6, "Ticket").await.unwrap();
    assert!(edits_for_uri(&edit, &shop).is_empty());
}

/// Discovery only finds the names an unopened file declares, so the search
/// reads which class each one names.
#[tokio::test]
async fn an_alias_an_installed_package_declares_is_a_reference() {
    let (backend, dir, class) = create_initialized_psr4_workspace(
        r#"{"require": {"acme/compat": "*"}, "autoload": {"psr-4": {"App\\": "src/"}}}"#,
        &[
            ("src/Order.php", "<?php\nnamespace App;\nclass Order {}\n"),
            ("src/Shop.php", "<?php\nnamespace App;\nnew \\Sale();\n"),
            (
                "vendor/composer/installed.json",
                r#"{"packages": [{
                    "name": "acme/compat",
                    "install-path": "../acme/compat",
                    "autoload": {"files": ["aliases.php"]}
                }]}"#,
            ),
            (
                "vendor/acme/compat/aliases.php",
                "<?php\nclass_alias('App\\Order', 'Sale');\n",
            ),
        ],
        "src/Order.php",
    )
    .await;
    let shop = Uri::parse(&file_uri(&dir.path().join("src/Shop.php"))).unwrap();
    let found = find_references(&backend, &class, Position::new(2, 6), false).await;
    assert!(
        found
            .iter()
            .any(|l| l.uri == shop && l.range.start.line == 2),
        "{found:?}"
    );
}

/// Rewriting the uses of an alias would leave the string that declares it
/// behind, so neither the prompt nor the rename is offered there.
#[tokio::test]
async fn a_class_is_not_renamed_from_its_alias() {
    for alias in ["Order", "Purchase"] {
        let backend = create_test_backend();
        let class = Uri::parse("file:///src/Order.php").unwrap();
        let declaration = format!(
            "<?php\nnamespace App;\nclass Order {{}}\nclass_alias(Order::class, '{alias}');\n"
        );
        let shop = Uri::parse("file:///shop.php").unwrap();
        let usage = format!("<?php\n$old = new {alias}();\n$new = new \\App\\Order();\n");
        open_php(&backend, &class, &declaration).await;
        open_php(&backend, &shop, &usage).await;

        let refusal = format!(
            "`{alias}` is an alias of `App\\Order`, so it cannot be renamed here. \
             Rename `App\\Order` instead."
        );
        let prompt = TextDocumentPositionParams {
            text_document: TextDocumentIdentifier { uri: shop.clone() },
            position: Position::new(1, 12),
        };
        let prompted = backend.prepare_rename(prompt).await.unwrap_err();
        assert_eq!(prompted.message, refusal);
        assert_eq!(
            rename_result(&backend, &shop, 1, 12, "Sale").await,
            Err(refusal)
        );
        // The class itself is still renamed from a use of its own name.
        assert!(rename(&backend, &shop, 2, 18, "Sale").await.is_some());
    }
}

#[tokio::test]
async fn a_class_resolved_before_its_parent_alias_was_declared_picks_the_parent_up() {
    let backend = create_test_backend();
    let child_uri = Uri::parse("file:///child.php").unwrap();
    let child = concat!(
        "<?php\n",                                          // 0
        "class Base { public function base(): void {} }\n", // 1
        "class Child extends LegacyBase {}\n",              // 2
        "(new Child())->\n",                                // 3
    );
    let before = complete_labels_at(&backend, &child_uri, child, 3, 15).await;
    assert!(!before.iter().any(|l| l.starts_with("base")), "{before:?}");

    let compat_uri = Uri::parse("file:///compat.php").unwrap();
    open_php(
        &backend,
        &compat_uri,
        "<?php\nclass_alias('Base', 'LegacyBase');\n",
    )
    .await;

    let after = complete_labels_at(&backend, &child_uri, child, 3, 15).await;
    assert!(after.iter().any(|l| l.starts_with("base")), "{after:?}");
}

/// A plain PHP project (no `composer.json`) whose `index.php` uses the
/// aliases two library files declare, followed by `tail`.
fn legacy_project(tail: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write_file_at(root, "lib/classes/url.php", URL_FILE);
    write_file_at(
        root,
        "lib/accesslib.php",
        concat!(
            "<?php\n",
            "namespace core\\context {\n",
            "    class course { public int $id = 0; }\n",
            "}\n",
            "namespace {\n",
            "    if (!class_exists('context_course')) {\n",
            "        class_alias(core\\context\\course::class, 'context_course', true);\n",
            "    }\n",
            "}\n",
        ),
    );
    write_file_at(
        root,
        "lib/classes/output/renderer_base.php",
        concat!(
            "<?php\n",
            "namespace core\\output;\n",
            "interface renderable {}\n",
            "class_alias(renderable::class, \\renderable::class);\n",
            "class renderer_base { public function render(renderable $widget): string { return ''; } }\n",
        ),
    );
    write_file_at(
        root,
        "index.php",
        &format!(
            concat!(
                "<?php\n",
                "function show(moodle_url $url): string {{ return $url->out(); }}\n",
                "$url = new moodle_url();\n",
                "echo show(new \\core\\url());\n",
                "echo show($url);\n",
                "function keep(core\\legacy_url $url): void {{}}\n",
                "keep(new \\core\\url());\n",
                "$context = new context_course();\n",
                "echo $context->id;\n",
                "class widget implements renderable {{}}\n",
                "class page_url extends moodle_url {{}}\n",
                "echo (new core\\output\\renderer_base())->render(new widget());\n",
                "echo show(new page_url());\n",
                "keep(new page_url());\n",
                "{}\n",
            ),
            tail
        ),
    );
    dir
}

async fn analyze(root: &Path) -> i32 {
    phpantom_lsp::analyse::run(phpantom_lsp::analyse::AnalyseOptions {
        workspace_root: root.to_path_buf(),
        path_filters: Vec::new(),
        severity_filter: phpantom_lsp::analyse::SeverityFilter::All,
        code_filter: phpantom_lsp::analyse::CodeFilter::default(),
        use_colour: false,
        output_format: phpantom_lsp::analyse::OutputFormat::Json,
        // Suppresses the progress bar, which has no terminal to draw on here.
        debug: true,
        verbosity: 0,
        // Never the machine's own; the test asserts on the project alone.
        global_config: None,
    })
    .await
}

#[tokio::test]
async fn aliases_from_other_files_raise_no_diagnostics() {
    let dir = legacy_project("");
    assert_eq!(analyze(dir.path()).await, 0);
}

#[tokio::test]
async fn a_missing_member_on_an_alias_is_still_reported() {
    let dir = legacy_project("echo $context->missing;");
    assert_eq!(analyze(dir.path()).await, 1);
}

/// A Composer project indexed with the `composer` strategy, which takes the
/// classes in Composer's classmap from the map and reads the project's own
/// PSR-4 sources for their class declarations, followed by `tail`.  The
/// vendor class and a project class each declare an alias in their file.
fn composer_project(tail: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write_file_at(
        root,
        ".phpantom.toml",
        "[indexing]\nstrategy = \"composer\"\n",
    );
    write_file_at(
        root,
        "composer.json",
        r#"{ "require": { "google/apiclient-services": "*" }, "autoload": { "psr-4": { "App\\": "src/" } } }"#,
    );
    write_file_at(
        root,
        "vendor/composer/installed.json",
        r#"{ "packages": [ {
            "name": "google/apiclient-services",
            "install-path": "../google/apiclient-services",
            "autoload": { "psr-4": { "Google\\Service\\": "src/" } }
        } ] }"#,
    );
    write_file_at(
        root,
        "vendor/composer/autoload_classmap.php",
        concat!(
            "<?php\n",
            "$vendorDir = dirname(__DIR__);\n",
            "$baseDir = dirname($vendorDir);\n",
            "return array(\n",
            "    'Google\\\\Service\\\\Drive' => $vendorDir . '/google/apiclient-services/src/Drive.php',\n",
            ");\n",
        ),
    );
    write_file_at(
        root,
        "vendor/google/apiclient-services/src/Drive.php",
        concat!(
            "<?php\n",
            "namespace Google\\Service;\n",
            "class Drive { public function files(): int { return 1; } }\n",
            "class_alias(Drive::class, 'Google_Service_Drive');\n",
        ),
    );
    write_file_at(
        root,
        "src/Mailer.php",
        concat!(
            "<?php\n",
            "namespace App;\n",
            "class Mailer { public function send(): int { return 1; } }\n",
            "class_alias(Mailer::class, 'Legacy_Mailer');\n",
        ),
    );
    write_file_at(
        root,
        "src/Report.php",
        &format!(
            concat!(
                "<?php\n",
                "namespace App;\n",
                "class Report {{\n",
                "    public function drive(\\Google_Service_Drive $drive): int {{ return $drive->files(); }}\n",
                "    public function mail(\\Legacy_Mailer $mailer): int {{ return $mailer->send(); }}\n",
                "    public function tail(\\Google_Service_Drive $drive): void {{ {} }}\n",
                "}}\n",
            ),
            tail
        ),
    );
    dir
}

#[tokio::test]
async fn aliases_in_files_composer_lists_resolve_under_the_composer_strategy() {
    let dir = composer_project("");
    assert_eq!(analyze(dir.path()).await, 0);
}

#[tokio::test]
async fn a_missing_member_on_a_composer_listed_alias_is_still_reported() {
    let dir = composer_project("$drive->missing();");
    assert_eq!(analyze(dir.path()).await, 1);
}

/// The line each location in `uri` starts on, sorted.
fn lines_in(locations: &[Location], uri: &Uri) -> Vec<u32> {
    let mut lines: Vec<u32> = locations
        .iter()
        .filter(|l| l.uri == *uri)
        .map(|l| l.range.start.line)
        .collect();
    lines.sort_unstable();
    lines
}

const ORDER: &str = concat!(
    "<?php\n",                                // 0
    "namespace App;\n",                       // 1
    "class Order {\n",                        // 2
    "    public function __construct() {}\n", // 3
    "    public function go(): void {}\n",    // 4
    "}\n",                                    // 5
);

const RUSH: &str = concat!(
    "<?php\n",                                    // 0
    "namespace App;\n",                           // 1
    "class Rush extends \\Sale {}\n",             // 2
    "class Rusher extends Rush {}\n",             // 3
    "class Late extends \\Legacy\\Purchase {}\n", // 4
    "class Other extends \\Taken {}\n",           // 5
    "function run(): void {\n",                   // 6
    "    (new Rush())->go();\n",                  // 7
    "    (new Rusher())->go();\n",                // 8
    "    (new Late())->go();\n",                  // 9
    "    (new Other())->go();\n",                 // 10
    "}\n",                                        // 11
);

const ORDER_ALIASES: &str = concat!(
    "<?php\n",
    "class_alias('App\\Order', 'Sale');\n",
    "class_alias('Sale', 'Legacy\\Purchase');\n",
    "class_alias('App\\Order', 'Taken');\n",
    "class Taken { public function go(): void {} }\n",
);

/// The subclasses are found whichever of the three files is read last, and
/// a class that extends a declared class of an alias's name is not one.
#[tokio::test]
async fn a_class_extending_an_alias_is_a_subclass_of_the_class_it_names() {
    let order = Uri::parse("file:///src/Order.php").unwrap();
    let rush = Uri::parse("file:///src/Rush.php").unwrap();
    let compat = Uri::parse("file:///compat.php").unwrap();
    let files = [(&order, ORDER), (&rush, RUSH), (&compat, ORDER_ALIASES)];
    for open_order in [[0, 1, 2], [2, 1, 0], [1, 2, 0]] {
        let backend = create_test_backend();
        for i in open_order {
            open_php(&backend, files[i].0, files[i].1).await;
        }

        let found = implementation_at(&backend, &order, 2, 7).await;
        assert_eq!(lines_in(&found, &rush), [2, 3, 4], "{open_order:?}");

        let calls = find_references(&backend, &order, Position::new(4, 21), false).await;
        assert_eq!(lines_in(&calls, &rush), [7, 8, 9], "{open_order:?}");

        let made = find_references(&backend, &order, Position::new(3, 21), false).await;
        assert_eq!(lines_in(&made, &rush), [7, 8, 9], "{open_order:?}");

        // The same search from a call on the subclass.
        let from_call = find_references(&backend, &rush, Position::new(7, 19), true).await;
        assert_eq!(lines_in(&from_call, &rush), [7, 8, 9], "{open_order:?}");
        assert_eq!(lines_in(&from_call, &order), [4], "{open_order:?}");
    }
}

#[tokio::test]
async fn the_subclasses_follow_an_alias_pointed_at_another_class() {
    let backend = create_test_backend();
    let classes = Uri::parse("file:///classes.php").unwrap();
    let compat = Uri::parse("file:///compat.php").unwrap();
    open_php(
        &backend,
        &classes,
        "<?php\nclass First {}\nclass Second {}\nclass Child extends Old {}\n",
    )
    .await;
    let subclasses = async || {
        let first = implementation_at(&backend, &classes, 1, 7).await;
        let second = implementation_at(&backend, &classes, 2, 7).await;
        // A class nothing implements answers with itself or nothing.
        [&first, &second].map(|found| lines_in(found, &classes).contains(&3))
    };
    for (alias, expected) in [
        ("class_alias('First', 'Old');", [true, false]),
        ("class_alias('Second', 'Old');", [false, true]),
        ("", [false, false]),
    ] {
        open_php(&backend, &compat, &format!("<?php\n{alias}\n")).await;
        assert_eq!(subclasses().await, expected, "{alias}");
    }
}

/// Discovery only finds the names an unopened file declares, so the search
/// reads which class each one names, through another alias if need be.
#[tokio::test]
async fn a_class_extending_an_alias_an_installed_package_declares_is_a_subclass() {
    for strategy in ["full", "composer", "self"] {
        let config = format!("[indexing]\nstrategy = \"{strategy}\"\n");
        let (backend, dir, order) = create_initialized_psr4_workspace(
            r#"{"require": {"acme/compat": "*"}, "autoload": {"psr-4": {"App\\": "src/"}}}"#,
            &[
                (".phpantom.toml", config.as_str()),
                ("src/Order.php", ORDER),
                (
                    "src/Rush.php",
                    "<?php\nnamespace App;\nclass Rush extends \\Purchase {}\n",
                ),
                (
                    "vendor/composer/installed.json",
                    r#"{"packages": [{
                        "name": "acme/compat",
                        "install-path": "../acme/compat",
                        "autoload": {"files": ["aliases.php", "more.php"]}
                    }]}"#,
                ),
                (
                    "vendor/acme/compat/aliases.php",
                    "<?php\nclass_alias('App\\Order', 'Sale');\n",
                ),
                (
                    "vendor/acme/compat/more.php",
                    "<?php\nclass_alias('Sale', 'Purchase');\n",
                ),
            ],
            "src/Order.php",
        )
        .await;
        let rush = Uri::parse(&file_uri(&dir.path().join("src/Rush.php"))).unwrap();
        let found = implementation_at(&backend, &order, 2, 7).await;
        assert_eq!(lines_in(&found, &rush), [2], "{strategy}: {found:?}");
    }
}

/// A package's class, whose subclasses are read from the class headers.
#[tokio::test]
async fn a_class_extending_an_alias_of_a_package_class_is_a_subclass() {
    let (backend, dir, shop) = create_initialized_psr4_workspace(
        r#"{"require": {"acme/lib": "*"}, "autoload": {"psr-4": {"App\\": "src/"}}}"#,
        &[
            (
                "src/Shop.php",
                "<?php\nnamespace App;\nfunction f(\\Acme\\Base $b): void {}\n",
            ),
            (
                "src/Child.php",
                "<?php\nnamespace App;\nclass Child extends \\Acme_Base {}\n",
            ),
            (
                "vendor/composer/installed.json",
                r#"{"packages": [{
                    "name": "acme/lib",
                    "install-path": "../acme/lib",
                    "autoload": {"psr-4": {"Acme\\": "src/"}}
                }]}"#,
            ),
            (
                "vendor/acme/lib/src/Base.php",
                "<?php\nnamespace Acme;\nclass Base {}\nclass_alias(Base::class, 'Acme_Base');\n",
            ),
            (
                "vendor/acme/lib/src/Inner.php",
                "<?php\nnamespace Acme;\nclass Inner extends \\Acme_Base {}\n",
            ),
        ],
        "src/Shop.php",
    )
    .await;
    let found = implementation_at(&backend, &shop, 2, 18).await;
    // Files under a package root are stored canonicalized.
    let inner = dunce::canonicalize(dir.path().join("vendor/acme/lib/src/Inner.php")).unwrap();
    for file in [dir.path().join("src/Child.php"), inner] {
        let uri = Uri::parse(&file_uri(&file)).unwrap();
        assert_eq!(lines_in(&found, &uri), [2], "{file:?}: {found:?}");
    }
}
