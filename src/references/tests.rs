use crate::Backend;
#[cfg(feature = "laravel")]
use crate::laravel::virtual_members::extract_macro_registrations;
use crate::references::{MemberRefKind, ReferenceSearchMode};
use std::sync::atomic::Ordering;
#[cfg(feature = "laravel")]
use tower_lsp_server::gen_lsp_types::*;

#[cfg(feature = "laravel")]
fn seed_macro_index(backend: &Backend, uri: &Uri, text: &str) {
    let mut index = backend.laravel.macros.write();
    index.files.set_file(
        uri.to_string(),
        extract_macro_registrations(text, Some(*backend.workspace.php_version.lock())),
    );
    index.rebuild();
    backend.laravel.macros.set_has_any(!index.is_empty());
}

// ─── Laravel macro registrations ────────────────────────────────────────────

/// Loading a class reads the macro index, and a reader queues behind a
/// waiting writer, so a search holding the index across its ancestor walk
/// would deadlock against a rebuild arriving mid-walk.  Holding the stub
/// index stops the walk inside the load of `\Countable`, and the macro index
/// must be free there.
#[cfg(feature = "laravel")]
#[test]
fn macro_targets_leave_the_macro_index_free_while_loading_ancestors() {
    let backend = Backend::new_test_with_stubs(std::collections::HashMap::from([(
        "Countable",
        "<?php interface Countable {}",
    )]));
    let provider_uri = Uri::parse("file:///Provider.php").unwrap();
    let provider_text = concat!(
        "<?php\n",
        "namespace App;\n",
        "use App\\Support\\Widget;\n",
        "Widget::macro('shine', function (): string { return 'ok'; });\n",
    );
    backend.update_ast(
        "file:///Widget.php",
        concat!(
            "<?php\n",
            "namespace App\\Support;\n",
            "class Widget implements \\Countable {}\n",
        ),
    );
    seed_macro_index(&backend, &provider_uri, provider_text);

    let stubs = backend.stub_index.write();
    let (started_tx, started_rx) = std::sync::mpsc::channel();
    let walker = {
        let backend = backend.clone_for_blocking();
        std::thread::spawn(move || {
            started_tx.send(()).expect("report start");
            backend.collect_macro_declaring_targets(&["App\\Support\\Widget".to_string()], "shine")
        })
    };
    started_rx.recv().expect("walker thread started");
    // Time to reach the stub lookup, which cannot finish while `stubs` is held.
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert!(
        !walker.is_finished(),
        "the walk should be waiting to load `\\Countable`"
    );
    assert!(
        backend
            .laravel
            .macros
            .index()
            .try_write_for(std::time::Duration::from_secs(5))
            .is_some(),
        "the macro index must not be held while the walk loads a class"
    );
    drop(stubs);

    assert_eq!(
        walker.join().expect("walker thread"),
        Some(vec!["App\\Support\\Widget".to_string()])
    );
}

#[test]
fn workspace_indexing_batch_merges_disk_files() {
    use crate::reference_index::ReferenceIndexKey;

    let dir = tempfile::tempdir().expect("temp dir");
    let src = dir.path().join("src");
    std::fs::create_dir_all(src.join("Contracts")).expect("contracts dir");
    std::fs::create_dir_all(src.join("Impl")).expect("impl dir");

    std::fs::write(
        src.join("Contracts/Service.php"),
        "<?php\nnamespace App\\Contracts;\ninterface Service {}\n",
    )
    .expect("service file");
    std::fs::write(
        src.join("Impl/A.php"),
        "<?php\nnamespace App\\Impl;\nuse App\\Contracts\\Service;\nclass A implements Service { public function run(): void {} }\n",
    )
    .expect("a file");
    std::fs::write(
        src.join("Impl/B.php"),
        "<?php\nnamespace App\\Impl;\nclass B extends A {}\n",
    )
    .expect("b file");
    std::fs::write(
        src.join("Use.php"),
        "<?php\nnamespace App;\nuse App\\Impl\\A;\nfunction helper(): void {}\ndefine('APP_FLAG', 'yes');\n$a = new A();\n$a->run();\nhelper();\n",
    )
    .expect("use file");

    let backend = Backend::new_test_with_workspace(dir.path().to_path_buf(), Vec::new());
    backend.ensure_workspace_indexed();

    assert!(
        backend
            .workspace_index
            .indexed
            .load(std::sync::atomic::Ordering::Acquire)
    );
    assert_eq!(
        backend.uris_with_symbol_maps().len(),
        4,
        "all disk files should publish symbol maps through the batch merge"
    );
    assert!(
        backend
            .symbols
            .fqn_class_index
            .read()
            .contains_key("App\\Contracts\\Service")
    );
    assert!(
        backend
            .symbols
            .fqn_class_index
            .read()
            .contains_key("App\\Impl\\A")
    );
    assert!(
        backend
            .symbols
            .global_functions
            .read()
            .contains_key("App\\helper")
    );
    assert!(
        backend
            .symbols
            .global_defines
            .read()
            .contains_key("APP_FLAG")
    );

    let service_children = backend
        .symbols
        .gti_index
        .read()
        .get("App\\Contracts\\Service")
        .cloned()
        .unwrap_or_default();
    assert!(service_children.contains(&"App\\Impl\\A".to_string()));

    let use_uri = crate::util::path_to_uri(&src.join("Use.php"));
    let class_candidates = backend
        .reference_candidate_uris_for_keys(&[ReferenceIndexKey::class("App\\Impl\\A")])
        .expect("reference index should be active after workspace indexing");
    assert!(class_candidates.contains(use_uri.as_str()));

    let member_candidates = backend
        .reference_candidate_uris_for_keys(&[ReferenceIndexKey::Member {
            name: "run".to_string(),
            is_static: false,
        }])
        .expect("reference index should be active after workspace indexing");
    assert!(member_candidates.contains(use_uri.as_str()));

    let function_snapshot = backend
        .user_file_symbol_maps_for_reference_keys(&[ReferenceIndexKey::function("App\\helper")]);
    assert_eq!(
        function_snapshot.len(),
        1,
        "reference-key snapshots should use the reference index instead of cloning every user file"
    );
    assert_eq!(function_snapshot[0].0, use_uri);
}

#[test]
fn indexing_work_order_processes_largest_files_first() {
    assert_eq!(
        crate::indexing::parse_batch::largest_first_work_order(&[10, 1, 50, 3]),
        vec![2, 0, 3, 1]
    );
}

#[test]
fn reference_key_snapshot_falls_back_until_workspace_index_ready() {
    use crate::reference_index::ReferenceIndexKey;

    let backend = Backend::new_test();
    let matching_uri = "file:///project/src/Use.php";
    let unrelated_uri = "file:///project/src/Other.php";

    backend.update_ast(
        matching_uri,
        "<?php\nnamespace App;\nfunction helper(): void {}\nhelper();\n",
    );
    backend.update_ast(unrelated_uri, "<?php\nnamespace App;\nclass Other {}\n");

    let snapshot = backend
        .user_file_symbol_maps_for_reference_keys(&[ReferenceIndexKey::function("App\\helper")]);
    let uris: std::collections::HashSet<_> = snapshot.into_iter().map(|(uri, _)| uri).collect();

    assert!(
        !backend
            .workspace_index
            .indexed
            .load(std::sync::atomic::Ordering::Acquire)
    );
    assert!(uris.contains(matching_uri));
    assert!(
        uris.contains(unrelated_uri),
        "before the full-index flag is ready, reference scans must fall back to all user files"
    );
}

#[test]
fn user_file_symbol_maps_exclude_vendor_and_stubs() {
    let dir = tempfile::tempdir().expect("temp dir");
    let vendor = dir.path().join("vendor");
    std::fs::create_dir_all(&vendor).expect("vendor dir");

    let backend = Backend::new_test();
    backend.add_vendor_dir(&vendor);

    let user_uri = "file:///project/src/User.php";
    let vendor_uri = crate::util::path_to_uri(&vendor.join("Package.php"));
    backend.update_ast(user_uri, "<?php\nnamespace App;\nclass User {}\n");
    backend.update_ast(&vendor_uri, "<?php\nnamespace Vendor;\nclass Package {}\n");
    backend.update_ast("phpantom-stub://core.php", "<?php\nclass StubClass {}\n");
    backend.update_ast(
        "phpantom-stub-fn://core.php",
        "<?php\nfunction stub_fn(): void {}\n",
    );

    let snapshot = backend.user_file_symbol_maps();
    let uris: std::collections::HashSet<_> = snapshot.into_iter().map(|(uri, _)| uri).collect();

    assert!(uris.contains(user_uri));
    assert!(!uris.contains(&vendor_uri));
    assert!(!uris.contains("phpantom-stub://core.php"));
    assert!(!uris.contains("phpantom-stub-fn://core.php"));
}

/// An `[indexing] include` path inside the workspace is the project's own
/// code, also when it lies below the vendor directory. Another package
/// there stays library code.
#[test]
fn user_file_symbol_maps_cover_an_included_path_below_vendor() {
    let dir = tempfile::tempdir().expect("temp dir");
    let vendor = dir.path().join("vendor");
    let included = vendor.join("acme/lib");
    let other = vendor.join("other/pkg");
    std::fs::create_dir_all(&included).expect("included package");
    std::fs::create_dir_all(&other).expect("other package");

    let backend = Backend::new_test();
    *backend.workspace.workspace_root.write() = Some(dir.path().to_path_buf());
    backend.add_vendor_dir(&vendor);
    let mut config = backend.config();
    config.indexing.include = Some(vec!["vendor/acme/lib".to_string()]);
    backend.set_config(config);

    let included_uri = crate::util::path_to_uri(&included.join("Greeter.php"));
    let other_uri = crate::util::path_to_uri(&other.join("Other.php"));
    backend.update_ast(&included_uri, "<?php\nnamespace Acme;\nclass Greeter {}\n");
    backend.update_ast(&other_uri, "<?php\nnamespace Other;\nclass Other {}\n");

    let snapshot = backend.user_file_symbol_maps();
    let uris: std::collections::HashSet<_> = snapshot.into_iter().map(|(uri, _)| uri).collect();

    assert!(uris.contains(&included_uri));
    assert!(!uris.contains(&other_uri));
}

#[test]
fn workspace_index_progress_covers_known_and_discovered_files() {
    let dir = tempfile::tempdir().expect("temp dir");
    let src = dir.path().join("src");
    std::fs::create_dir_all(&src).expect("src dir");

    let known_path = src.join("Known.php");
    let disk_path = src.join("Disk.php");
    std::fs::write(&known_path, "<?php\nnamespace App;\nclass Known {}\n").expect("known file");
    std::fs::write(&disk_path, "<?php\nnamespace App;\nclass Disk {}\n").expect("disk file");

    let backend = Backend::new_test_with_workspace(dir.path().to_path_buf(), Vec::new());
    backend.symbols.fqn_uri_index.write().insert(
        "App\\Known".to_string(),
        crate::util::path_to_uri(&known_path),
    );

    let progress = std::sync::Mutex::new(Vec::new());
    backend.ensure_workspace_indexed_with_progress(Some(&|percentage, message| {
        progress
            .lock()
            .expect("progress lock")
            .push((percentage, message));
    }));

    let messages: Vec<String> = progress
        .lock()
        .expect("progress lock")
        .iter()
        .map(|(_, message)| message.clone())
        .collect();
    assert!(
        messages
            .iter()
            .any(|message| message == "Preparing workspace index")
    );
    assert!(
        messages
            .iter()
            .any(|message| message.starts_with("Parsing indexed files"))
    );
    assert!(
        messages
            .iter()
            .any(|message| message.starts_with("Parsing workspace files"))
    );
    assert_eq!(
        progress
            .lock()
            .expect("progress lock")
            .last()
            .map(|(pct, _)| *pct),
        Some(100)
    );
    assert!(
        backend
            .symbols
            .fqn_class_index
            .read()
            .contains_key("App\\Known")
    );
    assert!(
        backend
            .symbols
            .fqn_class_index
            .read()
            .contains_key("App\\Disk")
    );

    let refresh_path = src.join("Refresh.php");
    std::fs::write(&refresh_path, "<?php\nnamespace App;\nclass Refresh {}\n")
        .expect("refresh file");
    backend.ensure_workspace_indexed_with_progress(None);
    assert!(
        backend
            .symbols
            .fqn_class_index
            .read()
            .contains_key("App\\Refresh")
    );
}

/// Once the first workspace pass is complete, each reference-count or
/// CodeLens query must reuse it. In particular, a concurrent caller must not
/// queue behind the workspace lock and begin another disk walk.
#[test]
fn completed_workspace_index_is_reused_without_waiting() {
    let backend = Backend::new_test();
    backend
        .workspace_index
        .indexed
        .store(true, std::sync::atomic::Ordering::Release);
    let indexing = backend.workspace_index.lock.lock();

    let (done_tx, done_rx) = std::sync::mpsc::channel();
    let waiter = {
        let backend = backend.clone_for_blocking();
        std::thread::spawn(move || {
            backend.ensure_workspace_index_ready_with_progress(None);
            done_tx.send(()).expect("report completion");
        })
    };

    done_rx
        .recv_timeout(std::time::Duration::from_secs(1))
        .expect("a completed index should bypass the in-flight lock");
    drop(indexing);
    waiter.join().expect("waiter thread");
}

/// A Find References request still discovers a file created after the
/// index finished, without a watcher event. Files already indexed are not
/// parsed again.
#[test]
fn request_refresh_discovers_a_file_added_after_indexing() {
    let dir = tempfile::tempdir().expect("temp dir");
    let src = dir.path().join("src");
    std::fs::create_dir_all(&src).expect("src dir");
    std::fs::write(
        src.join("Known.php"),
        "<?php\nnamespace App;\nclass Known {}\n",
    )
    .expect("known file");

    let backend = Backend::new_test_with_workspace(dir.path().to_path_buf(), Vec::new());
    backend.ensure_workspace_indexed_for_request();
    assert!(
        backend
            .symbols
            .fqn_class_index
            .read()
            .contains_key("App\\Known")
    );

    std::fs::write(
        src.join("Created.php"),
        "<?php\nnamespace App;\nclass Created {}\n",
    )
    .expect("created file");
    backend.ensure_workspace_indexed_for_request();
    assert!(
        backend
            .symbols
            .fqn_class_index
            .read()
            .contains_key("App\\Created"),
        "a request refresh must parse a file the watcher never reported"
    );
    assert!(
        backend
            .symbols
            .fqn_class_index
            .read()
            .contains_key("App\\Known")
    );
}

#[test]
fn request_progress_maps_indexing_into_lower_window() {
    let dir = tempfile::tempdir().expect("temp dir");
    let src = dir.path().join("src");
    std::fs::create_dir_all(&src).expect("src dir");
    std::fs::write(
        src.join("Target.php"),
        "<?php\nnamespace App;\nclass Target {}\n",
    )
    .expect("target file");

    let mut backend = Backend::new_test_with_workspace(dir.path().to_path_buf(), Vec::new());
    let state = crate::progress::ScanProgress::new();
    backend.request_progress = Some(std::sync::Arc::clone(&state));

    backend.ensure_workspace_indexed_for_request();

    // The indexing pass reports 100% into the request sink, which maps
    // it to the top of the 0..80 indexing window.
    let (percentage, message) = state.take_report().expect("indexing progress forwarded");
    assert_eq!(percentage, 80);
    assert_eq!(message, "Workspace index ready");
}

/// A request that arrives while the background full index holds
/// `workspace_index_lock` still waits for a complete index, but it must
/// not look stalled: it mirrors the in-flight index's own status into
/// its progress sink until the lock frees up.
#[test]
fn blocked_request_reports_in_flight_index_status() {
    let dir = tempfile::tempdir().expect("temp dir");
    let src = dir.path().join("src");
    std::fs::create_dir_all(&src).expect("src dir");
    std::fs::write(
        src.join("Target.php"),
        "<?php\nnamespace App;\nclass Target {}\n",
    )
    .expect("target file");

    let backend = Backend::new_test_with_workspace(dir.path().to_path_buf(), Vec::new());
    *backend.workspace_index.status.lock() =
        Some((37, "Parsing workspace files (3/9)".to_string()));
    let indexing = backend.workspace_index.lock.lock();

    let reports = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let waiter = {
        let backend = backend.clone_for_blocking();
        let reports = std::sync::Arc::clone(&reports);
        std::thread::spawn(move || {
            backend.ensure_workspace_index_ready_with_progress(Some(&|percentage, message| {
                reports
                    .lock()
                    .expect("reports lock")
                    .push((percentage, message));
            }));
        })
    };

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while reports.lock().expect("reports lock").is_empty() {
        assert!(
            std::time::Instant::now() < deadline,
            "blocked request never reported the wait"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let (percentage, message) = reports.lock().expect("reports lock")[0].clone();
    assert_eq!(percentage, 37);
    assert_eq!(
        message,
        "Waiting for workspace index: Parsing workspace files (3/9)"
    );

    // Stand in for the lock owner publishing the completed index before it
    // releases the single-flight guard.
    backend
        .workspace_index
        .indexed
        .store(true, std::sync::atomic::Ordering::Release);
    *backend.workspace_index.status.lock() = None;
    drop(indexing);
    waiter.join().expect("waiter thread");

    assert!(
        backend.workspace_index.status.lock().is_none(),
        "a finished indexing pass clears the shared status"
    );
    let reports = reports.lock().expect("reports lock");
    assert!(
        !reports
            .iter()
            .any(|(_, message)| message == "Preparing workspace index"),
        "the waiting request must reuse the index published by the lock owner"
    );
    assert_eq!(
        reports.last(),
        Some(&(100, "Workspace index ready".to_string()))
    );
}

#[test]
fn request_progress_reports_per_file_reference_scan() {
    let dir = tempfile::tempdir().expect("temp dir");
    let src = dir.path().join("src");
    std::fs::create_dir_all(&src).expect("src dir");
    std::fs::write(
        src.join("Target.php"),
        "<?php\nnamespace App;\nclass Target {}\n",
    )
    .expect("target file");
    std::fs::write(
        src.join("Usage.php"),
        "<?php\nnamespace App;\n$t = new Target();\n",
    )
    .expect("usage file");

    let mut backend = Backend::new_test_with_workspace(dir.path().to_path_buf(), Vec::new());
    let state = crate::progress::ScanProgress::new();
    backend.request_progress = Some(std::sync::Arc::clone(&state));

    let locations =
        backend.find_class_references("App\\Target", true, ReferenceSearchMode::References);
    assert!(!locations.is_empty(), "reference scan found the usage");

    // After the scan, the sink holds the completed 80..100 scan window
    // with per-file counts.
    let (percentage, message) = state.take_report().expect("scan progress reported");
    assert_eq!(percentage, 100);
    assert!(
        message.starts_with("Scanning for class references ("),
        "unexpected message: {message}"
    );
}

#[test]
fn parse_weighed_uris_parallel_with_progress_merges_large_batches() {
    let backend = Backend::new_test();
    let dir = tempfile::tempdir().unwrap();
    let files: Vec<(String, u64)> = (0..3)
        .map(|idx| {
            let path = dir.path().join(format!("File{idx}.php"));
            let content = format!("<?php\nnamespace App;\nclass File{idx} {{}}\n");
            std::fs::write(&path, &content).unwrap();
            (crate::util::path_to_uri(&path), content.len() as u64)
        })
        .collect();
    let progress = std::sync::Mutex::new(Vec::new());

    backend.parse_weighed_uris_parallel_with_progress(
        &files,
        Some(&|done, total, done_units, total_units| {
            progress
                .lock()
                .expect("progress lock")
                .push((done, total, done_units, total_units));
        }),
    );

    for idx in 0..3 {
        assert!(
            backend
                .symbols
                .fqn_class_index
                .read()
                .contains_key(format!("App\\File{idx}").as_str())
        );
    }
    assert!(progress.lock().expect("progress lock").iter().any(
        |(done, total, done_units, total_units)| {
            *done == 3 && *total == 3 && *done_units == *total_units
        }
    ));
}

#[test]
fn parse_paths_parallel_with_progress_handles_small_batches_and_missing_files() {
    let dir = tempfile::tempdir().expect("temp dir");
    let first = dir.path().join("First.php");
    let missing = dir.path().join("Missing.php");
    std::fs::write(&first, "<?php\nnamespace App;\nclass First {}\n").expect("first file");

    let backend = Backend::new_test();
    let work = vec![
        (crate::util::path_to_uri(&first), first),
        (crate::util::path_to_uri(&missing), missing),
    ];
    let progress = std::sync::Mutex::new(Vec::new());
    backend.parse_paths_parallel_with_progress(
        &work,
        Some(&|done, total, done_units, total_units| {
            progress
                .lock()
                .expect("progress lock")
                .push((done, total, done_units, total_units));
        }),
    );

    assert!(
        backend
            .symbols
            .fqn_class_index
            .read()
            .contains_key("App\\First")
    );
    assert!(progress.lock().expect("progress lock").iter().any(
        |(done, total, done_units, total_units)| {
            *done == 2 && *total == 2 && *done_units == *total_units
        }
    ));
}

#[test]
fn workspace_parse_percentage_handles_empty_and_weighted_totals() {
    assert_eq!(
        crate::indexing::preload::workspace_parse_percentage(0, 0),
        95
    );
    assert_eq!(
        crate::indexing::preload::workspace_parse_percentage(0, 200),
        5
    );
    assert_eq!(
        crate::indexing::preload::workspace_parse_percentage(100, 200),
        50
    );
    assert_eq!(
        crate::indexing::preload::workspace_parse_percentage(200, 200),
        95
    );
    assert_eq!(
        crate::indexing::preload::workspace_parse_percentage(500, 200),
        95
    );
}

#[test]
fn index_progress_weight_prefers_supplied_and_open_file_content() {
    let backend = Backend::new_test();
    let uri = "file:///project/src/Open.php";

    assert_eq!(backend.index_progress_weight_for_uri(uri, Some("")), 1);

    backend
        .open_files
        .write()
        .insert(uri.to_string(), std::sync::Arc::new("abcdef".to_string()));
    assert_eq!(backend.index_progress_weight_for_uri(uri, None), 6);
}

// ─── Interior symlinks: collect_php_files_gitignore (issue #383) ──
// The Find References / rename / preload walker is a *serial* `ignore`
// walk (`.build()` + `flatten()`).  The same symlink contract as
// `walk_roots` applies, and a symlink cycle must terminate instead of
// panicking: `flatten()` silently drops `Err` entries, which is where
// the loop error lands.

#[test]
fn collect_php_files_gitignore_follows_interior_symlink() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("ws");
    let real = dir.path().join("real");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(&real).unwrap();
    std::fs::write(real.join("Hidden.php"), "<?php\n").unwrap();

    let link = root.join("link");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&real, &link).unwrap();
    #[cfg(windows)]
    std::os::windows::fs::symlink_dir(&real, &link).unwrap();

    let files = crate::classmap_scanner::collect_php_files_gitignore(
        &root,
        &[],
        &crate::classmap_scanner::IndexFilters::empty(),
        None,
    );
    let linked = files
        .iter()
        .find(|p| p.ends_with("Hidden.php"))
        .unwrap_or_else(|| panic!("linked file must be indexed: {files:?}"));
    assert!(
        linked.starts_with(&link),
        "paths must keep the symlink spelling: {linked:?} vs {link:?}"
    );
}

#[test]
fn collect_php_files_gitignore_walks_a_link_target_once() {
    // Two links to the same tree must not report its files twice, or
    // find-references reports every hit once per spelling.
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("ws");
    let ext = dir.path().join("ext");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(&ext).unwrap();
    std::fs::write(ext.join("Dup.php"), "<?php\n").unwrap();

    for name in ["a", "b"] {
        let link = root.join(name);
        #[cfg(unix)]
        std::os::unix::fs::symlink(&ext, &link).unwrap();
        #[cfg(windows)]
        std::os::windows::fs::symlink_dir(&ext, &link).unwrap();
    }

    let files = crate::classmap_scanner::collect_php_files_gitignore(
        &root,
        &[],
        &crate::classmap_scanner::IndexFilters::empty(),
        None,
    );
    assert_eq!(
        files.len(),
        1,
        "the linked tree must be reported once, not once per link: {files:?}"
    );
}

#[test]
fn collect_php_files_gitignore_follows_symlink_cycle_safely() {
    // The walker's cycle guard reports the loop as an `Err` entry,
    // which the walk drops instead of panicking, so it terminates and
    // still finds the workspace files.
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("ws");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("App.php"), "<?php\n").unwrap();

    let link = root.join("loop");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&root, &link).unwrap();
    #[cfg(windows)]
    std::os::windows::fs::symlink_dir(&root, &link).unwrap();

    let files = crate::classmap_scanner::collect_php_files_gitignore(
        &root,
        &[],
        &crate::classmap_scanner::IndexFilters::empty(),
        None,
    );
    assert!(
        files.iter().any(|p| p.ends_with("App.php")),
        "workspace files must still be found next to a cycle: {files:?}"
    );
}

// ─── Candidate narrowing by settled receivers ───────────────────────────────

/// Index `text` as a workspace file the scanners can reach.
fn parse_file(backend: &Backend, uri: &str, text: &str) {
    backend
        .open_files
        .write()
        .insert(uri.to_string(), std::sync::Arc::new(text.to_string()));
    backend.update_ast(uri, text);
    backend
        .workspace_index
        .indexed
        .store(true, Ordering::Release);
}

fn symbol_map_of(backend: &Backend, uri: &str) -> std::sync::Arc<crate::symbol_map::SymbolMap> {
    backend.symbol_map_for(uri).expect("the file was parsed")
}

/// A file selected as a candidate only because it accesses the same *name*
/// on a class of its own is ruled out from the symbol map, so the search
/// never opens it.  The receiver the file cannot settle by itself is still
/// resolved the long way.
#[test]
fn a_file_whose_accesses_are_all_on_its_own_class_is_never_walked() {
    const SERVICE_URI: &str = "file:///Service.php";
    const UNRELATED_URI: &str = "file:///Unrelated.php";
    const CONSUMER_URI: &str = "file:///Consumer.php";
    const SERVICE: &str = "<?php\nclass Service {\n    public function save(): void {}\n}\n";
    const UNRELATED: &str = r#"<?php
class Unrelated {
    public function save(): void {}
    public function run(): void {
        $this->save();
    }
}
"#;
    const CONSUMER: &str = r#"<?php
function persist(Service $service): void {
    $service->save();
}
"#;

    let backend = Backend::new_test();
    parse_file(&backend, SERVICE_URI, SERVICE);
    parse_file(&backend, UNRELATED_URI, UNRELATED);
    parse_file(&backend, CONSUMER_URI, CONSUMER);

    let save_offset = SERVICE.find("save").unwrap() as u32;
    let locations = backend.member_declaration_references(
        SERVICE_URI,
        save_offset,
        "save",
        false,
        MemberRefKind::Method,
    );

    assert_eq!(
        locations.len(),
        1,
        "only the consumer calls Service::save: {locations:?}"
    );
    assert!(locations[0].uri.as_str().ends_with("Consumer.php"));
    assert!(
        backend
            .resolved_member_file(UNRELATED_URI, &symbol_map_of(&backend, UNRELATED_URI))
            .is_none(),
        "a file whose `$this->save()` settles to another class is ruled out unread"
    );
    assert!(
        backend
            .resolved_member_file(CONSUMER_URI, &symbol_map_of(&backend, CONSUMER_URI))
            .is_some(),
        "a variable receiver is not settled by the file, so it is still walked"
    );
}

/// The narrowing drops only the receivers that settle *outside* the
/// hierarchy: `$this` in a subclass and `parent::` both stay references.
#[test]
fn settled_receivers_inside_the_hierarchy_are_still_references() {
    const BASE_URI: &str = "file:///Base.php";
    const CHILD_URI: &str = "file:///Child.php";
    const BASE: &str = r#"<?php
class Base {
    public function save(): void {}
    public function persist(): void {
        $this->save();
    }
}
"#;
    const CHILD: &str = r#"<?php
class Child extends Base {
    public function store(): void {
        $this->save();
        parent::save();
    }
}
"#;

    let backend = Backend::new_test();
    parse_file(&backend, BASE_URI, BASE);
    parse_file(&backend, CHILD_URI, CHILD);

    let save_offset = BASE.find("save").unwrap() as u32;
    let locations = backend.member_declaration_references(
        BASE_URI,
        save_offset,
        "save",
        false,
        MemberRefKind::Method,
    );

    assert_eq!(
        locations.len(),
        3,
        "the own call, the inherited call, and the parent call: {locations:?}"
    );
}

/// A static access names its receiver outright, so a call on a namesake
/// class is ruled out while the one on the searched class is kept.
#[test]
fn a_static_access_on_a_namesake_class_is_ruled_out() {
    const REGISTRY_URI: &str = "file:///Registry.php";
    const OTHER_URI: &str = "file:///Other.php";
    const CALLER_URI: &str = "file:///Caller.php";
    const REGISTRY: &str =
        "<?php\nclass Registry {\n    public static function flush(): void {}\n}\n";
    const OTHER: &str = concat!(
        "<?php\n",
        "class Other {\n",
        "    public static function flush(): void {}\n",
        "}\n",
        "Other::flush();\n",
    );
    const CALLER: &str = "<?php\nRegistry::flush();\n";

    let backend = Backend::new_test();
    parse_file(&backend, REGISTRY_URI, REGISTRY);
    parse_file(&backend, OTHER_URI, OTHER);
    parse_file(&backend, CALLER_URI, CALLER);

    let flush_offset = REGISTRY.find("flush").unwrap() as u32;
    let locations = backend.member_declaration_references(
        REGISTRY_URI,
        flush_offset,
        "flush",
        true,
        MemberRefKind::Method,
    );

    assert_eq!(
        locations.len(),
        1,
        "only the caller names Registry: {locations:?}"
    );
    assert!(locations[0].uri.as_str().ends_with("Caller.php"));
    assert!(
        backend
            .resolved_member_file(OTHER_URI, &symbol_map_of(&backend, OTHER_URI))
            .is_none(),
        "`Other::flush()` names its own class, so the file is ruled out unread"
    );
}

/// A docblock reference names its class outright too, so a `@see` on an
/// unrelated class is ruled out the same way a static call is.
#[test]
fn a_docblock_reference_to_another_class_is_ruled_out() {
    const SERVICE_URI: &str = "file:///Service.php";
    const UNRELATED_URI: &str = "file:///Unrelated.php";
    const SERVICE: &str = "<?php\nclass Service {\n    public function save(): void {}\n}\n";
    const UNRELATED: &str = r#"<?php
class Unrelated {
    public function save(): void {}
    /** @see Unrelated::save() */
    public function run(): void {}
}
"#;

    let backend = Backend::new_test();
    parse_file(&backend, SERVICE_URI, SERVICE);
    parse_file(&backend, UNRELATED_URI, UNRELATED);

    let save_offset = SERVICE.find("save").unwrap() as u32;
    let locations = backend.member_declaration_references(
        SERVICE_URI,
        save_offset,
        "save",
        false,
        MemberRefKind::Method,
    );

    assert!(
        locations.is_empty(),
        "nothing calls Service::save: {locations:?}"
    );
    assert!(
        backend
            .resolved_member_file(UNRELATED_URI, &symbol_map_of(&backend, UNRELATED_URI))
            .is_none(),
        "the docblock names the class it refers to, so the file is ruled out unread"
    );
}

/// Walking a body is the expensive half of resolving a receiver, and the body
/// answers for every access inside it.  A search records those too, so the
/// file's entry grows past the name that pulled the walk in.
#[test]
fn a_walked_body_records_the_other_member_names_it_answers_for() {
    const SERVICE_URI: &str = "file:///Service.php";
    const CONSUMER_URI: &str = "file:///Consumer.php";
    const SERVICE: &str = r#"<?php
class Service {
    public function save(): void {}
    public function cancel(): void {}
}
"#;
    const CONSUMER: &str = r#"<?php
function run(Service $service): void {
    $service->save();
    $service->cancel();
}
function elsewhere(Service $service): void {
    $service->purge();
}
"#;

    let backend = Backend::new_test();
    parse_file(&backend, SERVICE_URI, SERVICE);
    parse_file(&backend, CONSUMER_URI, CONSUMER);

    let save_offset = SERVICE.find("save").unwrap() as u32;
    backend.member_declaration_references(
        SERVICE_URI,
        save_offset,
        "save",
        false,
        MemberRefKind::Method,
    );

    let entry = backend
        .resolved_member_file(CONSUMER_URI, &symbol_map_of(&backend, CONSUMER_URI))
        .expect("the candidate file was walked for `save`");
    assert!(
        entry.covers([crate::atom::atom("cancel")]),
        "`cancel` sits in the body the walk already entered"
    );
    assert!(
        !entry.covers([crate::atom::atom("purge")]),
        "`purge` sits in a body the walk never entered, so nothing resolved it"
    );
}

/// What a walk recorded is what the next search filters on: a file whose
/// accesses the layer already resolved to another class is dropped before
/// anything opens it, even though its receivers are variables the file's own
/// text cannot settle.
#[test]
fn a_file_the_layer_has_already_resolved_is_ruled_out_unread() {
    const SERVICE_URI: &str = "file:///Service.php";
    const OTHER_URI: &str = "file:///Other.php";
    const CONSUMER_URI: &str = "file:///Consumer.php";
    const SERVICE: &str = "<?php\nclass Service {\n    public function save(): void {}\n}\n";
    const OTHER: &str = "<?php\nclass Other {\n    public function save(): void {}\n}\n";
    const CONSUMER: &str = r#"<?php
function run(Service $service): void {
    $service->save();
}
"#;

    let backend = Backend::new_test();
    parse_file(&backend, SERVICE_URI, SERVICE);
    parse_file(&backend, OTHER_URI, OTHER);
    parse_file(&backend, CONSUMER_URI, CONSUMER);

    let consumer_map = symbol_map_of(&backend, CONSUMER_URI);
    let save = crate::atom::atom("save");
    let other_hierarchy = crate::references::member_scope::MemberScope::exact(
        std::iter::once("Other".to_string()).collect(),
    );

    assert!(
        !backend.member_accesses_ruled_out(
            CONSUMER_URI,
            &consumer_map,
            &[(save, &other_hierarchy, MemberRefKind::Method)],
        ),
        "with nothing resolved yet the variable receiver keeps the file"
    );

    let save_offset = SERVICE.find("save").unwrap() as u32;
    let locations = backend.member_declaration_references(
        SERVICE_URI,
        save_offset,
        "save",
        false,
        MemberRefKind::Method,
    );
    assert_eq!(locations.len(), 1, "the consumer calls Service::save");

    assert!(
        backend.member_accesses_ruled_out(
            CONSUMER_URI,
            &consumer_map,
            &[(save, &other_hierarchy, MemberRefKind::Method)],
        ),
        "the entry says the only `save` here is on Service, so a search for \
         Other::save can drop the file without reading it"
    );
    let service_hierarchy = crate::references::member_scope::MemberScope::exact(
        std::iter::once("Service".to_string()).collect(),
    );
    assert!(
        !backend.member_accesses_ruled_out(
            CONSUMER_URI,
            &consumer_map,
            &[(save, &service_hierarchy, MemberRefKind::Method)],
        ),
        "the same entry keeps the file for the class it did resolve to"
    );
}

/// A warm-up walks every body, not just the ones holding the accesses a
/// search asked about, so the entry it leaves answers for names nothing has
/// searched for yet.  That is what lets the *first* search for one of them
/// rule the file out without opening it.
#[test]
fn warming_a_file_records_the_receiver_of_every_access_in_it() {
    const SERVICE_URI: &str = "file:///Service.php";
    const CONSUMER_URI: &str = "file:///Consumer.php";
    const SERVICE: &str = r#"<?php
class Service {
    public function save(): void {}
    public function cancel(): void {}
}
"#;
    const CONSUMER: &str = r#"<?php
function run(Service $service): void {
    $service->save();
    $service->cancel();
}
function elsewhere(Service $service): void {
    $service->purge();
}
"#;

    let backend = Backend::new_test();
    parse_file(&backend, SERVICE_URI, SERVICE);
    parse_file(&backend, CONSUMER_URI, CONSUMER);

    assert!(
        backend.warm_member_receivers(CONSUMER_URI),
        "the file has accesses nothing has resolved yet"
    );

    let consumer_map = symbol_map_of(&backend, CONSUMER_URI);
    let entry = backend
        .resolved_member_file(CONSUMER_URI, &consumer_map)
        .expect("the warm-up left an entry");
    for name in ["save", "cancel", "purge"] {
        assert!(
            entry.covers([crate::atom::atom(name)]),
            "the whole-file walk reached the body holding `{name}`"
        );
    }

    let purge = crate::atom::atom("purge");
    let other_hierarchy = crate::references::member_scope::MemberScope::exact(
        std::iter::once("Other".to_string()).collect(),
    );
    let service_hierarchy = crate::references::member_scope::MemberScope::exact(
        std::iter::once("Service".to_string()).collect(),
    );
    assert!(
        backend.member_accesses_ruled_out(
            CONSUMER_URI,
            &consumer_map,
            &[(purge, &other_hierarchy, MemberRefKind::Method)],
        ),
        "the recorded receiver is a Service, so a search for Other::purge \
         drops the file unread"
    );
    assert!(
        !backend.member_accesses_ruled_out(
            CONSUMER_URI,
            &consumer_map,
            &[(purge, &service_hierarchy, MemberRefKind::Method)],
        ),
        "the same entry keeps the file for the class it did resolve to"
    );

    assert!(
        !backend.warm_member_receivers(CONSUMER_URI),
        "a file whose every access is already recorded is not walked again"
    );
}

/// What the warm-up records is what the search would have computed itself,
/// so a session that warmed the layer finds exactly the references a session
/// that did not would.
#[test]
fn a_warmed_layer_finds_the_same_references_as_an_unwarmed_one() {
    const SERVICE_URI: &str = "file:///Service.php";
    const CONSUMER_URI: &str = "file:///Consumer.php";
    const SERVICE: &str = r#"<?php
class Service {
    public function save(): void {}
}
"#;
    const OTHER: &str = r#"<?php
class Other {
    public function save(): void {}
}
"#;
    const OTHER_URI: &str = "file:///Other.php";
    const CONSUMER: &str = r#"<?php
function run(Service $service, Other $other): void {
    $service->save();
    $other->save();
}
"#;

    let save_offset = SERVICE.find("save").unwrap() as u32;
    let references = |warm: bool| {
        let backend = Backend::new_test();
        parse_file(&backend, SERVICE_URI, SERVICE);
        parse_file(&backend, OTHER_URI, OTHER);
        parse_file(&backend, CONSUMER_URI, CONSUMER);
        if warm {
            backend.warm_member_receivers(CONSUMER_URI);
        }
        backend.member_declaration_references(
            SERVICE_URI,
            save_offset,
            "save",
            false,
            MemberRefKind::Method,
        )
    };

    let cold = references(false);
    assert_eq!(cold.len(), 1, "only the Service receiver is a reference");
    assert_eq!(references(true), cold);
}

/// The warm-up's scope build infers the return type of every untyped
/// method it meets, so it runs under the same body-inference memo as the
/// resolutions after it: a method called twice has its body walked once.
#[test]
fn warming_a_file_walks_an_untyped_callee_once() {
    const URI: &str = "file:///Consumer.php";
    const CONSUMER: &str = r#"<?php
class Box { public function open(): void {} }
class Factory {
    public static function make() { return new Box(); }
}
function run(): void {
    $first = Factory::make();
    $first->open();
    $second = Factory::make();
    $second->open();
}
"#;

    let backend = Backend::new_test();
    parse_file(&backend, URI, CONSUMER);

    let before = crate::type_engine::call_resolution::test_body_inferences();
    assert!(backend.warm_member_receivers(URI));
    assert_eq!(
        crate::type_engine::call_resolution::test_body_inferences() - before,
        1,
        "both call sites share one reading of `make()`"
    );
}

/// A callee first reached at the bottom of a longer chain of untyped
/// methods is read with no budget left for the methods it calls itself.
/// That cut-off reading must not answer for a call site that reaches the
/// same callee with budget to spare.
#[test]
fn warming_a_file_reads_past_a_callee_first_reached_at_the_depth_cap() {
    const URI: &str = "file:///Factory.php";
    const SOURCE: &str = r#"<?php
class Box { public function open(): void {} }
class Factory {
    public static function a() { $value = self::b(); return $value; }
    public static function b() { $value = self::c(); return $value; }
    public static function c() { $value = self::d(); return $value; }
    public static function d() { $value = self::e(); return $value; }
    public static function e() { return new Box(); }
}
function run(): void {
    $box = Factory::d();
    $box->open();
}
"#;

    let backend = Backend::new_test();
    parse_file(&backend, URI, SOURCE);
    assert!(backend.warm_member_receivers(URI));

    let map = symbol_map_of(&backend, URI);
    let entry = backend
        .resolved_member_file(URI, &map)
        .expect("the warm-up left an entry");
    let open = crate::atom::atom("open");
    let targets: Vec<String> = map
        .member_access_indices(&open)
        .iter()
        .filter_map(|&span_index| entry.resolved_access(span_index))
        .flat_map(|(_, targets)| targets.iter().map(|t| t.to_string()))
        .collect();
    assert_eq!(targets, ["Box"]);
}
