use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use tower_lsp_server::gen_lsp_types::{
    DidChangeWatchedFilesParams, DidCloseTextDocumentParams, FileChangeType, FileEvent,
    TextDocumentIdentifier, Uri,
};

use crate::Backend;

const BEFORE: &str = "<?php namespace App; class Order { function before() {} }";
const AFTER: &str = "<?php namespace App; class Order { function after() {} }";

/// A workspace holding one file, `Order.php`, which nothing has parsed.
fn workspace() -> (tempfile::TempDir, PathBuf, Backend, (String, PathBuf)) {
    let dir = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(dir.path()).unwrap();
    let path = root.join("Order.php");
    std::fs::write(&path, BEFORE).unwrap();
    let backend = Backend::new_test();
    *backend.workspace.workspace_root.write() = Some(root.clone());
    backend
        .workspace_index
        .indexed
        .store(true, Ordering::Release);
    let item = (crate::util::path_to_uri(&path), path);
    (dir, root, backend, item)
}

/// Parse `item` as a batch, running `meanwhile` once it has been read.
fn parse_batch_while(backend: &Backend, item: &(String, PathBuf), meanwhile: impl Fn() + Sync) {
    backend.parse_batch_parallel(
        std::slice::from_ref(item),
        |(uri, _)| uri.as_str(),
        |_| 1,
        |(_, path)| {
            let content = crate::util::read_php_source(path);
            meanwhile();
            content
        },
        None,
        false,
    );
}

fn report(backend: &Backend, root: &Path, path: &Path, kind: FileChangeType) {
    let params = DidChangeWatchedFilesParams {
        changes: vec![FileEvent {
            uri: Uri::from_file_path(path).unwrap(),
            kind,
        }],
    };
    backend.apply_watched_file_changes(&params, root);
}

fn assert_indexed_as_after(backend: &Backend, uri: &str) {
    let class = backend.find_or_load_class("App\\Order").unwrap();
    assert!(class.has_method("after"), "the old parse was published");
    assert!(
        backend.symbol_map_source(uri, AFTER).is_some(),
        "the symbol map must be that of the new text"
    );
}

#[test]
fn a_file_changed_on_disk_after_the_batch_read_it_keeps_its_new_contents() {
    let (_dir, root, backend, item) = workspace();
    parse_batch_while(&backend, &item, || {
        std::fs::write(&item.1, AFTER).unwrap();
        report(&backend, &root, &item.1, FileChangeType::Changed);
    });
    assert_indexed_as_after(&backend, &item.0);
}

#[test]
fn a_file_deleted_after_the_batch_read_it_stays_gone() {
    let (_dir, root, backend, item) = workspace();
    parse_batch_while(&backend, &item, || {
        std::fs::remove_file(&item.1).unwrap();
        report(&backend, &root, &item.1, FileChangeType::Deleted);
    });
    assert!(backend.find_or_load_class("App\\Order").is_none());
    assert!(backend.published_symbol_map(&item.0).is_none());
}

/// The editor reports no change on disk for a file it has open, so closing
/// it is what tells that the batch's text is old.
#[test]
fn a_file_saved_and_closed_after_the_batch_read_it_keeps_its_new_contents() {
    let (_dir, _root, backend, item) = workspace();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    parse_batch_while(&backend, &item, || {
        std::fs::write(&item.1, AFTER).unwrap();
        runtime.block_on(backend.on_did_close(DidCloseTextDocumentParams {
            text_document: TextDocumentIdentifier {
                uri: item.0.parse().unwrap(),
            },
        }));
    });
    assert_indexed_as_after(&backend, &item.0);
}

#[test]
fn a_file_nothing_changed_is_published() {
    let (_dir, _root, backend, item) = workspace();
    parse_batch_while(&backend, &item, || {});
    let class = backend.find_or_load_class("App\\Order").unwrap();
    assert!(class.has_method("before"));
}
