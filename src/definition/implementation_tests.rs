use std::fs;

use tower_lsp_server::gen_lsp_types::{Position, Uri};

use super::*;
use crate::config::{Config, IndexingStrategy};

#[test]
fn non_full_indexed_implementation_uses_ready_gti_without_fallback() {
    let dir = tempfile::tempdir().expect("temp dir");
    let src = dir.path().join("src");
    let vendor = dir.path().join("vendor");
    fs::create_dir_all(src.join("Contracts")).expect("src contracts dir");
    fs::create_dir_all(src.join("Impl")).expect("src impl dir");
    fs::create_dir_all(vendor.join("Pkg")).expect("vendor pkg dir");

    let interface_php = concat!(
        "<?php\n",
        "namespace App\\Contracts;\n",
        "interface Service {}\n",
    );
    let user_impl_php = concat!(
        "<?php\n",
        "namespace App\\Impl;\n",
        "use App\\Contracts\\Service;\n",
        "class UserService implements Service {}\n",
    );
    let vendor_impl_php = concat!(
        "<?php\n",
        "namespace Vendor\\Pkg;\n",
        "use App\\Contracts\\Service;\n",
        "class VendorService implements Service {}\n",
    );

    let interface_path = src.join("Contracts/Service.php");
    let user_impl_path = src.join("Impl/UserService.php");
    let vendor_impl_path = vendor.join("Pkg/VendorService.php");
    fs::write(&interface_path, interface_php).expect("interface file");
    fs::write(&user_impl_path, user_impl_php).expect("user impl file");
    fs::write(&vendor_impl_path, vendor_impl_php).expect("vendor impl file");

    let backend = Backend::new_test_with_workspace(dir.path().to_path_buf(), Vec::new());
    backend.add_vendor_dir(&vendor);
    let mut config = Config::default();
    config.indexing.strategy = Some(IndexingStrategy::Composer);
    backend.set_config(config);
    backend
        .workspace_index
        .indexed
        .store(true, std::sync::atomic::Ordering::Release);

    backend.symbols.fqn_uri_index.write().insert(
        "Vendor\\Pkg\\VendorService".to_string(),
        Uri::from_file_path(&vendor_impl_path)
            .expect("vendor uri")
            .to_string(),
    );

    let interface_uri = Uri::from_file_path(&interface_path).expect("interface uri");
    let user_impl_uri = Uri::from_file_path(&user_impl_path).expect("user impl uri");
    backend.update_ast(interface_uri.as_str(), interface_php);
    backend.update_ast(user_impl_uri.as_str(), user_impl_php);

    let locations = backend
        .resolve_implementation(
            interface_uri.as_str(),
            interface_php,
            Position {
                line: 2,
                character: 12,
            },
        )
        .expect("user implementation should be found from the ready GTI index");

    assert_eq!(
        locations.len(),
        1,
        "ready non-full indexing should return GTI results without falling back to vendor scans"
    );
    assert_eq!(locations[0].uri, user_impl_uri);
}

/// Build a backend over a temp workspace holding `files` (relative
/// path, content), with `vendor/` registered as a vendor directory and
/// every `(fqn, relative path)` in `indexed` present in the FQN → URI
/// index the way the Composer classmap scan leaves it.
fn scenario_workspace(
    files: &[(&str, &str)],
    indexed: &[(&str, &str)],
) -> (Backend, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("temp dir");
    fs::write(
        dir.path().join("composer.json"),
        r#"{"autoload":{"psr-4":{"App\\":"src/"}}}"#,
    )
    .expect("composer.json");
    for (rel, content) in files {
        let path = dir.path().join(rel);
        fs::create_dir_all(path.parent().expect("file parent")).expect("file dirs");
        fs::write(&path, content).expect("php file");
    }

    let (mappings, _vendor_dir) = crate::composer::parse_composer_json(dir.path());
    let backend = Backend::new_test_with_workspace(dir.path().to_path_buf(), mappings);
    backend.add_vendor_dir(&dir.path().join("vendor"));
    let mut config = Config::default();
    config.indexing.strategy = Some(IndexingStrategy::Full);
    backend.set_config(config);

    {
        let mut idx = backend.symbols.fqn_uri_index.write();
        for (fqn, rel) in indexed {
            idx.insert(
                (*fqn).to_string(),
                Uri::from_file_path(dir.path().join(rel))
                    .expect("indexed uri")
                    .to_string(),
            );
        }
    }

    (backend, dir)
}

/// Parse `rel` into the backend the way opening it in the editor does,
/// returning its URI and content.
fn open_file(backend: &Backend, dir: &std::path::Path, rel: &str) -> (Uri, String) {
    let path = dir.join(rel);
    let content = fs::read_to_string(&path).expect("read php file");
    let uri = Uri::from_file_path(&path).expect("file uri");
    backend.update_ast(uri.as_str(), &content);
    (uri, content)
}

/// The workspace-relative files the returned locations point at.
fn located_files(locations: &[Location], dir: &std::path::Path) -> Vec<String> {
    locations
        .iter()
        .map(|loc| {
            let path = loc.uri.to_file_path().expect("location path");
            path.strip_prefix(dir)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect()
}

/// The implementors of a vendor target come from the class headers, so
/// only the subtypes are parsed.  A class whose file never names the
/// target is still found through the intermediate class it extends,
/// including an already-open one whose parent nothing had parsed yet.
#[test]
fn vendor_scan_follows_subtypes_without_parsing_unrelated_files() {
    const TARGET: &str = "vendor/acme/queue/src/ShouldQueue.php";
    const BASE: &str = "vendor/acme/queue/src/QueuedJob.php";
    const LEAF: &str = "vendor/acme/queue/src/RetryingJob.php";
    const UNRELATED: &str = "vendor/acme/queue/src/Clock.php";
    const PROJECT_JOB: &str = "src/SendMail.php";
    let (backend, dir) = scenario_workspace(
        &[
            (
                TARGET,
                "<?php\nnamespace Acme\\Queue;\ninterface ShouldQueue\n{\n}\n",
            ),
            (
                BASE,
                "<?php\nnamespace Acme\\Queue;\nabstract class QueuedJob implements ShouldQueue\n{\n}\n",
            ),
            (
                LEAF,
                "<?php\nnamespace Acme\\Queue;\nclass RetryingJob extends QueuedJob\n{\n}\n",
            ),
            (
                UNRELATED,
                "<?php\nnamespace Acme\\Queue;\nclass Clock\n{\n}\n",
            ),
            (
                PROJECT_JOB,
                "<?php\nnamespace App;\nuse Acme\\Queue\\RetryingJob;\nclass SendMail extends RetryingJob\n{\n}\n",
            ),
        ],
        &[
            ("Acme\\Queue\\ShouldQueue", TARGET),
            ("Acme\\Queue\\QueuedJob", BASE),
            ("Acme\\Queue\\RetryingJob", LEAF),
            ("Acme\\Queue\\Clock", UNRELATED),
            ("App\\SendMail", PROJECT_JOB),
        ],
    );
    let (target_uri, target_text) = open_file(&backend, dir.path(), TARGET);
    open_file(&backend, dir.path(), PROJECT_JOB);

    // Cursor on `ShouldQueue` in the interface declaration.
    let locations = backend
        .resolve_implementation(
            target_uri.as_str(),
            &target_text,
            Position {
                line: 2,
                character: 12,
            },
        )
        .expect("implementors of ShouldQueue should be found");

    let mut files = located_files(&locations, dir.path());
    files.sort();
    assert_eq!(files, vec![PROJECT_JOB.to_string(), LEAF.to_string()]);

    let unrelated_uri = crate::util::path_to_uri(&dir.path().join(UNRELATED));
    assert!(
        !backend.parsed_uris.read().contains(&unrelated_uri),
        "a vendor file that names no subtype should not be parsed"
    );
}

/// Before the workspace index is complete, a project file the class index
/// does not know yet can still implement a vendor target, through a
/// vendor subtype its source names rather than the target itself.
#[test]
fn vendor_target_finds_project_files_the_class_index_does_not_know() {
    const TARGET: &str = "vendor/acme/queue/src/ShouldQueue.php";
    const BASE: &str = "vendor/acme/queue/src/QueuedJob.php";
    const PROJECT_JOB: &str = "src/SendMail.php";
    let (backend, dir) = scenario_workspace(
        &[
            (
                TARGET,
                "<?php\nnamespace Acme\\Queue;\ninterface ShouldQueue\n{\n}\n",
            ),
            (
                BASE,
                "<?php\nnamespace Acme\\Queue;\nclass QueuedJob implements ShouldQueue\n{\n}\n",
            ),
            (
                PROJECT_JOB,
                "<?php\nnamespace App;\nuse Acme\\Queue\\QueuedJob;\nclass SendMail extends QueuedJob\n{\n}\n",
            ),
        ],
        &[
            ("Acme\\Queue\\ShouldQueue", TARGET),
            ("Acme\\Queue\\QueuedJob", BASE),
        ],
    );
    let mut config = Config::default();
    config.indexing.strategy = Some(IndexingStrategy::None);
    backend.set_config(config);
    let (target_uri, target_text) = open_file(&backend, dir.path(), TARGET);

    let locations = backend
        .resolve_implementation(
            target_uri.as_str(),
            &target_text,
            Position {
                line: 2,
                character: 12,
            },
        )
        .expect("implementors of ShouldQueue should be found");

    let mut files = located_files(&locations, dir.path());
    files.sort();
    assert_eq!(files, vec![PROJECT_JOB.to_string(), BASE.to_string()]);
}
