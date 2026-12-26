use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::framework::FrameworkReferenceKind;
use crate::symbol_map::SymbolKind;

/// How long an update gets to overtake the held scan before it is let go.
const OVERTAKE: Duration = Duration::from_millis(150);

fn services(class: &str) -> String {
    format!("services:\n  App\\{class}: ~\n  App\\{class}\\:\n    resource: '../src/'\n")
}

/// A workspace holding one services file, and the first scan of a text
/// naming `Held` stopped before it publishes anything.
struct Fixture {
    backend: Backend,
    _dir: tempfile::TempDir,
    path: PathBuf,
    uri: String,
    /// Receives once the scan is held.
    held: Receiver<()>,
    /// Lets the held scan go on.
    release: Sender<()>,
}

fn fixture(on_disk: &str) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(dir.path()).unwrap();
    let path = root.join("config/services.yaml");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, services(on_disk)).unwrap();

    let mut backend = Backend::new_test_with_workspace(root, vec![]);
    backend.state_mut().sync_ast_updates = false;
    let (held_tx, held) = channel();
    let (release, release_rx) = channel::<()>();
    let once = Mutex::new(Some((held_tx, release_rx)));
    backend.state_mut().resource_scan_hook = Some(Box::new(move |_, content| {
        if !content.contains("App\\Held") {
            return;
        }
        let Some((held, release)) = once.lock().unwrap().take() else {
            return;
        };
        held.send(()).unwrap();
        release.recv().unwrap();
    }));
    let uri = crate::util::path_to_uri(&path);
    Fixture {
        backend,
        _dir: dir,
        path,
        uri,
        held,
        release,
    }
}

impl Fixture {
    async fn open(&self, class: &str) {
        self.backend
            .on_did_open(DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: self.uri.parse().unwrap(),
                    language_id: "yaml".to_string().into(),
                    version: 1,
                    text: services(class),
                },
            })
            .await;
    }

    async fn edit(&self, class: &str) {
        self.backend
            .on_did_change(DidChangeTextDocumentParams {
                text_document: VersionedTextDocumentIdentifier {
                    text_document_identifier: self.document(),
                    version: 2,
                },
                content_changes: vec![
                    TextDocumentContentChangeEvent::TextDocumentContentChangeWholeDocument(
                        TextDocumentContentChangeWholeDocument {
                            text: services(class),
                        },
                    ),
                ],
            })
            .await;
    }

    async fn close(&self) {
        self.backend
            .on_did_close(DidCloseTextDocumentParams {
                text_document: self.document(),
            })
            .await;
    }

    fn document(&self) -> TextDocumentIdentifier {
        TextDocumentIdentifier {
            uri: self.uri.parse().unwrap(),
        }
    }

    async fn wait_until_held(&self) {
        for _ in 0..500 {
            if self.held.try_recv().is_ok() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("the scan was never started");
    }

    /// Give the newer update the chance to finish first, let the older scan
    /// go, and wait for both.
    async fn let_the_older_scan_finish_last(&self) {
        tokio::time::sleep(OVERTAKE).await;
        self.release.send(()).unwrap();
        // An update holds its file's lock while it runs, and the last one
        // to finish drops the lock.
        for _ in 0..500 {
            tokio::time::sleep(Duration::from_millis(10)).await;
            if self.backend.did_change_parse_locks.lock().is_empty()
                && self.backend.diag.edits_awaiting_parse.lock().is_empty()
            {
                // The held scan publishes right after it is let go.
                tokio::time::sleep(Duration::from_millis(50)).await;
                return;
            }
        }
        panic!("the updates never finished");
    }

    /// Everything indexed of the file names `class` and none of `others`.
    fn assert_indexed(&self, class: &str, others: &[&str]) {
        let map = self
            .backend
            .published_symbol_map(&self.uri)
            .expect("the file is indexed");
        let content = services(class);
        assert_eq!(map.source_len as usize, content.len());
        let classes: Vec<&str> = map
            .spans
            .iter()
            .filter_map(|span| match &span.kind {
                SymbolKind::ClassReference { name, .. } => Some(name.as_str()),
                _ => None,
            })
            .collect();
        let fqn = format!("App\\{class}");
        assert!(classes.contains(&fqn.as_str()), "{classes:?}");

        let prefixes: Vec<String> = self
            .backend
            .framework_references
            .read()
            .get(&self.uri)
            .map(|references| {
                references
                    .iter()
                    .filter_map(|reference| match &reference.kind {
                        FrameworkReferenceKind::Namespace { prefix } => Some(prefix.clone()),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(prefixes, vec![fqn]);

        assert!(self.is_candidate(class), "no reference to {class}");
        for other in others {
            assert!(!self.is_candidate(other), "stale reference to {other}");
        }
    }

    fn is_candidate(&self, class: &str) -> bool {
        let key = crate::reference_index::ReferenceIndexKey::class(&format!("App\\{class}"));
        self.backend
            .reference_index
            .read()
            .get(&key)
            .is_some_and(|uris| uris.contains_key(self.uri.as_str()))
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_older_scan_does_not_overwrite_a_newer_edit() {
    let fixture = fixture("Disk");
    fixture.open("Disk").await;
    fixture.edit("Held").await;
    fixture.wait_until_held().await;
    fixture.edit("Newer").await;
    fixture.let_the_older_scan_finish_last().await;
    fixture.assert_indexed("Newer", &["Held", "Disk"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_older_scan_does_not_overwrite_the_file_restored_by_closing() {
    let fixture = fixture("Disk");
    fixture.open("Disk").await;
    fixture.edit("Held").await;
    fixture.wait_until_held().await;
    fixture.close().await;
    fixture.let_the_older_scan_finish_last().await;
    fixture.assert_indexed("Disk", &["Held"]);
}

/// A request about another file reads what an edit still waiting for its
/// scan holds, and the background task does not scan that edit again.
#[test]
fn a_request_indexes_an_edit_still_waiting_for_its_scan() {
    let mut fixture = fixture("Disk");
    let scans = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = Arc::clone(&scans);
    fixture.backend.state_mut().resource_scan_hook = Some(Box::new(move |_, _| {
        counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }));
    let edited = Arc::new(services("Edited"));
    fixture
        .backend
        .open_files
        .write()
        .insert(fixture.uri.clone(), Arc::clone(&edited));
    fixture.backend.edit_awaiting_parse(&fixture.uri, &edited);

    fixture
        .backend
        .parse_pending_edits(Some("file:///Other.php"));
    fixture.assert_indexed("Edited", &["Disk"]);

    // The background task still does what follows the scan.
    assert!(fixture.backend.index_resource_edit(&fixture.uri, &edited));
    assert_eq!(scans.load(std::sync::atomic::Ordering::Relaxed), 1);
}

/// The file on disk is read under the lock as well, so a watched change
/// held mid-scan gives way to the buffer opened and edited since.
#[tokio::test(flavor = "multi_thread")]
async fn an_older_watched_change_does_not_overwrite_an_edit() {
    let fixture = fixture("Held");
    let backend = fixture.backend.clone_for_blocking();
    let uri = fixture.uri.clone();
    let watched = std::thread::spawn(move || backend.refresh_resource_symbol_index(&uri));
    fixture.wait_until_held().await;
    let buffer = Arc::new(services("Newer"));
    fixture
        .backend
        .open_files
        .write()
        .insert(fixture.uri.clone(), buffer);
    fixture.edit("Newest").await;
    fixture.let_the_older_scan_finish_last().await;
    watched.join().unwrap();
    fixture.assert_indexed("Newest", &["Held", "Newer"]);
}

/// The workspace walk publishes a batch at a time, so a file opened after
/// the walk read it from disk must still end up as its buffer.
#[tokio::test(flavor = "multi_thread")]
async fn the_workspace_walk_does_not_overwrite_a_file_opened_meanwhile() {
    let fixture = fixture("Held");
    let backend = fixture.backend.clone_for_blocking();
    let files = vec![(fixture.uri.clone(), fixture.path.clone())];
    let walk = std::thread::spawn(move || backend.index_resource_paths_batch(&files));
    fixture.wait_until_held().await;
    fixture.open("Opened").await;
    fixture.assert_indexed("Opened", &["Held"]);
    fixture.release.send(()).unwrap();
    walk.join().unwrap();
    fixture.assert_indexed("Opened", &["Held"]);
}

#[test]
fn a_parse_lock_stays_while_someone_waits_for_it() {
    let backend = Backend::new_test();
    let uri = "file:///config/services.yaml";
    let waiting = backend.with_parse_lock(uri, || backend.buffer_parse_lock(uri));
    assert!(Arc::ptr_eq(&waiting, &backend.buffer_parse_lock(uri)));
    drop(waiting);
    backend.with_parse_lock(uri, || {});
    assert!(backend.did_change_parse_locks.lock().is_empty());
}
