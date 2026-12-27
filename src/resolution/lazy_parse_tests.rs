//! What an open file declares is what its buffer says, whichever lookup asks
//! and however the file was reached.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tower_lsp_server::gen_lsp_types::{
    DidChangeTextDocumentParams, DidCloseTextDocumentParams, DidOpenTextDocumentParams,
    FileChangeType, TextDocumentContentChangeEvent, TextDocumentContentChangeWholeDocument,
    TextDocumentIdentifier, TextDocumentItem, Uri, VersionedTextDocumentIdentifier,
};

use crate::Backend;
use crate::resolution::DefineSearch;
use crate::test_fixtures::write_file;

const ORDER: &str = "<?php\nnamespace App;\nclass Order {}\n";
const HELPERS: &str = "<?php\nfunction total() {}\nconst RATE = 1;\n";

/// A project whose `src/Order.php` declares `App\Order`, and whose
/// `src/helpers.php` declares a function and a constant.
fn project() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(dir.path()).unwrap();
    write_file(
        &root.join("composer.json"),
        r#"{ "autoload": { "psr-4": { "App\\": "src/" }, "files": ["src/helpers.php"] } }"#,
    );
    write_file(&root.join("src/Order.php"), ORDER);
    write_file(&root.join("src/helpers.php"), HELPERS);
    (dir, root)
}

/// A backend that discovered the project at `root` with the indexing
/// `strategy` given.
async fn discover(root: &Path, strategy: &str) -> Backend {
    let backend = Backend::new_test();
    *backend.workspace.workspace_root.write() = Some(root.to_path_buf());
    let config = format!("[indexing]\nstrategy = \"{strategy}\"\n");
    backend.set_config(toml::from_str(&config).unwrap());
    let package = crate::composer::read_composer_package(root);
    backend
        .discover_workspace_symbols(root, Default::default(), package, None)
        .await;
    backend
}

/// Open the file at `path` in the editor with `text` in its buffer.
async fn open(backend: &Backend, path: &Path, text: &str) -> Uri {
    let uri = Uri::from_file_path(path).unwrap();
    backend
        .on_did_open(DidOpenTextDocumentParams {
            text_document: TextDocumentItem {
                uri: uri.clone(),
                language_id: "php".to_string().into(),
                version: 1,
                text: text.to_string(),
            },
        })
        .await;
    uri
}

/// Replace the buffer of the open file `uri` with `text`.
async fn edit(backend: &Backend, uri: &Uri, text: &str) {
    backend
        .on_did_change(DidChangeTextDocumentParams {
            text_document: VersionedTextDocumentIdentifier {
                text_document_identifier: TextDocumentIdentifier { uri: uri.clone() },
                version: 2,
            },
            content_changes: vec![
                TextDocumentContentChangeEvent::TextDocumentContentChangeWholeDocument(
                    TextDocumentContentChangeWholeDocument {
                        text: text.to_string(),
                    },
                ),
            ],
        })
        .await;
}

async fn close(backend: &Backend, uri: &Uri) {
    backend
        .on_did_close(DidCloseTextDocumentParams {
            text_document: TextDocumentIdentifier { uri: uri.clone() },
        })
        .await;
}

/// `ORDER` with its class called `name`.
fn renamed(name: &str) -> String {
    ORDER.replace("Order", name)
}

/// Which of `names` are classes of `App`, asked in that order.
fn known<'a>(backend: &Backend, names: &[&'a str]) -> Vec<&'a str> {
    let class = |name: &&str| backend.find_or_load_class(&format!("App\\{name}"));
    names
        .iter()
        .copied()
        .filter(|name| class(name).is_some())
        .collect()
}

#[tokio::test]
async fn a_class_renamed_in_the_editor_goes_by_its_new_name_until_it_is_closed() {
    for strategy in ["full", "composer", "self", "none"] {
        let (_dir, root) = project();
        let backend = discover(&root, strategy).await;
        let order = open(&backend, &root.join("src/Order.php"), ORDER).await;
        edit(&backend, &order, &renamed("Invoice")).await;
        assert_eq!(
            known(&backend, &["Order", "Invoice"]),
            ["Invoice"],
            "{strategy}"
        );

        edit(&backend, &order, &renamed("Receipt")).await;
        assert_eq!(
            known(&backend, &["Order", "Invoice", "Receipt"]),
            ["Receipt"],
            "{strategy}"
        );

        close(&backend, &order).await;
        assert_eq!(
            known(&backend, &["Receipt", "Order"]),
            ["Order"],
            "{strategy}"
        );
    }
}

/// The buffer counts from the moment the file is open, also when it opens
/// with changes nobody saved.
#[tokio::test]
async fn a_file_just_opened_is_read_from_its_buffer() {
    let (_dir, root) = project();
    let backend = discover(&root, "full").await;
    let order = crate::util::path_to_uri(&root.join("src/Order.php"));
    let buffer = Arc::new(renamed("Invoice"));
    backend.open_files.write().insert(order.clone(), buffer);

    assert_eq!(known(&backend, &["Order", "Invoice"]), ["Invoice"]);

    // A parse of the disk that started before the file was opened.
    backend.parse_and_cache_content(ORDER, &order);
    assert_eq!(known(&backend, &["Order", "Invoice"]), ["Invoice"]);
}

/// The index has the file by the path the autoloader gives it, and the
/// editor by the one the user opened.
#[cfg(unix)]
#[tokio::test]
async fn a_file_opened_through_a_link_is_the_file_the_autoloader_names() {
    let (_dir, root) = project();
    let backend = discover(&root, "full").await;
    std::os::unix::fs::symlink(root.join("src"), root.join("linked")).unwrap();
    let order = open(&backend, &root.join("linked/Order.php"), ORDER).await;
    let moved = ORDER.replace("class", "\n\nclass");
    edit(&backend, &order, &moved).await;
    let at = backend.class_declaration_location("App\\Order").unwrap();
    assert_eq!((at.uri, at.range.start.line), (order.clone(), 4));

    edit(&backend, &order, &renamed("Invoice")).await;
    assert_eq!(known(&backend, &["Order", "Invoice"]), ["Invoice"]);
    edit(&backend, &order, &renamed("Receipt")).await;
    assert_eq!(
        known(&backend, &["Order", "Invoice", "Receipt"]),
        ["Receipt"]
    );
}

/// A class already loaded from disk keeps the path the autoloader gives it.
#[cfg(unix)]
#[tokio::test]
async fn a_class_loaded_before_its_file_is_opened_through_a_link_is_found_in_the_buffer() {
    let (_dir, root) = project();
    let backend = discover(&root, "full").await;
    let loaded = backend.class_declaration_location("App\\Order").unwrap();
    assert_eq!(loaded.range.start.line, 2);

    std::os::unix::fs::symlink(root.join("src"), root.join("the-link")).unwrap();
    let moved = ORDER.replace("class", "\n\nclass");
    let order = open(&backend, &root.join("the-link/Order.php"), &moved).await;
    let found = backend.class_declaration_location("App\\Order").unwrap();
    assert_eq!((found.uri, found.range.start.line), (order, 4));
}

/// What a global is assigned is read from the buffer too, by the path
/// discovery found the assignment under.
#[cfg(unix)]
#[tokio::test]
async fn a_global_assigned_in_a_file_opened_through_a_link_has_the_type_of_the_buffer() {
    let (_dir, root) = project();
    let boot = root.join("src/boot.php");
    let run = root.join("src/run.php");
    let text = "<?php\nnamespace App;\n$order = new Order();\n";
    write_file(&boot, text);
    write_file(&run, "<?php\nfunction run() { global $order; }\n");
    let backend = discover(&root, "full").await;
    backend.symbols.rescan_global_tags(&[boot, run]);
    std::os::unix::fs::symlink(root.join("src"), root.join("linked")).unwrap();

    let buffer = text.replace("Order()", "Invoice()");
    open(&backend, &root.join("linked/boot.php"), &buffer).await;

    let assigned = backend.load_assigned_global("$order").everywhere;
    assert_eq!(assigned.unwrap().to_string(), "App\\Invoice");
}

/// A name one of its two files gives up in the editor is the other's.
#[tokio::test]
async fn a_class_declared_twice_follows_the_buffer_of_the_open_file() {
    let (_dir, root) = project();
    let copy = root.join("src/copies/Order.php");
    write_file(&copy, &ORDER.replace("{}", "{ public int $copied; }"));
    let backend = discover(&root, "full").await;
    let is_copy = || {
        let class = backend.find_or_load_class("App\\Order").unwrap();
        !class.properties.is_empty()
    };
    assert!(!is_copy());

    let order = open(&backend, &root.join("src/Order.php"), ORDER).await;
    edit(&backend, &order, &renamed("Invoice")).await;
    assert_eq!(known(&backend, &["Order", "Invoice"]), ["Order", "Invoice"]);
    assert!(is_copy());

    edit(&backend, &order, ORDER).await;
    assert_eq!(known(&backend, &["Invoice", "Order"]), ["Order"]);
    close(&backend, &order).await;
    assert_eq!(known(&backend, &["Invoice", "Order"]), ["Order"]);
}

/// A function or constant is looked up by parsing its whole file, classes
/// included.
#[tokio::test]
async fn a_function_and_a_constant_renamed_in_the_editor_go_by_their_new_names() {
    let (_dir, root) = project();
    let backend = discover(&root, "full").await;
    let text = HELPERS.replace("total", "sum").replace("RATE", "TAX");
    open(&backend, &root.join("src/helpers.php"), &text).await;

    let function = |name: &str| backend.find_or_load_function(&[name]).is_some();
    let constant = |name: &str| {
        backend
            .find_or_load_define(&[name], DefineSearch::Exhaustive, |_| ())
            .is_some()
    };
    assert_eq!(
        [function("total"), constant("RATE")],
        [false, false],
        "what only the disk declares"
    );
    assert_eq!([function("sum"), constant("TAX")], [true, true]);
}

/// A lookup that read a file before the editor opened it can publish what it
/// read after the parse of the buffer.
#[tokio::test]
async fn a_function_lookup_overtaken_by_an_edit_ends_with_the_buffer() {
    let (_dir, root) = project();
    let backend = discover(&root, "full").await;
    let text = HELPERS.replace("total", "sum");
    let helpers = open(&backend, &root.join("src/helpers.php"), &text).await;

    backend.update_ast_to_buffer(helpers.as_str(), Arc::new(HELPERS.to_string()));

    let functions = backend.symbols.global_functions.read();
    assert!(functions.get("sum").is_some());
    assert!(functions.get("total").is_none());
}

/// The workspace index does not cover a package's file, so closing one
/// forgets most of its parse, but not the classes it declares.
#[tokio::test]
async fn a_package_class_renamed_in_the_editor_is_back_once_the_file_is_closed() {
    let (_dir, root) = project();
    let path = root.join("vendor/acme/pkg/src/Thing.php");
    write_file(&path, "<?php\nnamespace App;\nclass Thing {}\n");
    write_file(
        &root.join("vendor/composer/autoload_classmap.php"),
        "<?php\n$vendorDir = dirname(__DIR__);\nreturn array(\n    \
         'App\\\\Thing' => $vendorDir . '/acme/pkg/src/Thing.php',\n);\n",
    );
    let backend = discover(&root, "composer").await;
    assert_eq!(known(&backend, &["Thing"]), ["Thing"]);

    let thing = open(&backend, &path, &renamed("Thing")).await;
    edit(&backend, &thing, &renamed("Other")).await;
    assert_eq!(known(&backend, &["Thing", "Other"]), ["Other"]);

    close(&backend, &thing).await;
    assert_eq!(known(&backend, &["Thing", "Other"]), ["Thing"]);
}

/// Write `text` to `path` behind the editor's back and have the change
/// handled as the editor's report of it is.
fn change_on_disk(backend: &Backend, path: &Path, text: &str) {
    write_file(path, text);
    let uri = crate::util::path_to_uri(path);
    backend.reindex_files_batch(&[(uri, path.to_path_buf(), FileChangeType::Changed)]);
    backend.clear_not_found_caches();
}

/// The same for a class, whose lookup does not parse the whole file.
#[tokio::test]
async fn a_class_lookup_overtaken_by_an_edit_ends_with_the_buffer() {
    let (_dir, root) = project();
    let backend = discover(&root, "full").await;
    let path = root.join("src/Order.php");
    let uri = crate::util::path_to_uri(&path);
    // The parse of the disk went out just before the buffer's, whose record
    // of the file's classes replaced its own.
    let outdated = backend.parse_and_cache_content(ORDER, &uri).unwrap();
    backend.symbols.uri_classes_index.write().remove(&uri);
    let buffer = Arc::new(renamed("Invoice"));
    backend
        .open_files
        .write()
        .insert(uri.clone(), Arc::clone(&buffer));
    backend.update_ast(&uri, &buffer);
    assert!(
        backend
            .symbols
            .fqn_class_index
            .read()
            .contains_key("App\\Order")
    );

    backend.parse_and_cache_content_replacing(&buffer, &uri, None, &outdated);

    assert_eq!(known(&backend, &["Order", "Invoice"]), ["Invoice"]);
}

/// A class lookup that read the disk before an edit parses the buffer.
#[tokio::test]
async fn a_class_lookup_with_the_text_of_the_disk_gives_the_classes_of_the_buffer() {
    let (_dir, root) = project();
    let backend = discover(&root, "full").await;
    let order = open(&backend, &root.join("src/Order.php"), &renamed("Invoice")).await;

    let classes = backend
        .parse_and_cache_to_buffer(order.as_str(), Arc::new(ORDER.to_string()), None)
        .unwrap();

    assert_eq!(classes[0].name.as_str(), "Invoice");
    assert_eq!(known(&backend, &["Order", "Invoice"]), ["Invoice"]);
}

/// A lookup that read a closed file just before it changed on disk does not
/// publish what it read after the change was handled.
#[tokio::test]
async fn a_function_lookup_overtaken_by_a_change_on_disk_reads_the_file_again() {
    let (_dir, root) = project();
    let backend = discover(&root, "full").await;
    let path = root.join("src/helpers.php");
    let uri = crate::util::path_to_uri(&path);
    let _batch = backend.batch_reads.begin();
    let read_at = backend.batch_reads.now();
    change_on_disk(&backend, &path, &HELPERS.replace("total", "sum"));

    let outdated = Arc::new(HELPERS.to_string());
    assert!(!backend.update_ast_if_current(&uri, outdated, read_at));
    backend.update_ast_from_path(&path);

    let functions = backend.symbols.global_functions.read();
    assert!(functions.get("sum").is_some());
    assert!(functions.get("total").is_none());
}

/// A search that misses a class can finish after a parse has declared it.
#[tokio::test]
async fn a_miss_of_a_class_declared_meanwhile_is_not_recorded() {
    let (_dir, root) = project();
    let backend = discover(&root, "full").await;
    assert_eq!(known(&backend, &["Order"]), ["Order"]);

    let generation = backend.symbols.class_miss_generation();
    backend.symbols.note_class_miss("App\\Order", generation);

    assert_eq!(known(&backend, &["Order"]), ["Order"]);
}

/// The stub splits the method into a variant per return type, none of which
/// PHP 7.4 has. It resolves to the first of them, so a call can report the
/// version it needs.
#[test]
fn method_newer_than_the_target_keeps_the_signature_it_was_introduced_with() {
    let backend = Backend::new_test_with_full_stubs();
    backend.set_php_version(crate::types::PhpVersion::new(7, 4));
    let class = backend
        .load_stub_class("DateTime")
        .expect("DateTime must resolve from the embedded stubs");
    let variants: Vec<_> = class
        .methods
        .iter()
        .filter(|m| m.name == "createFromInterface")
        .collect();
    assert_eq!(variants.len(), 1);
    assert_eq!(variants[0].since, Some(crate::types::PhpVersion::new(8, 0)));
    assert_eq!(
        variants[0]
            .native_return_type
            .as_ref()
            .map(ToString::to_string),
        Some("DateTime".to_string())
    );
}
