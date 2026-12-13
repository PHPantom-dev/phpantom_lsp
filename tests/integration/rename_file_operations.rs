//! Files and directories renamed in the editor's file tree
//! (`workspace/willRenameFiles`): the class or namespace they hold moves
//! with them.

use crate::common::{apply_edits, create_test_backend, edits_for_uri, open_php};
use phpantom_lsp::Backend;
use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::*;

/// A backend over an on-disk PSR-4 workspace (`App\` → `src/`) with every
/// file opened.  The moves resolve namespaces from real paths, so these
/// cases cannot run against synthetic `file:///` URIs.
async fn workspace(files: &[(&str, &str)]) -> (Backend, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dunce::canonicalize(dir.path()).expect("canonical root");
    let backend = create_test_backend();
    *backend.workspace_root().write() = Some(root.clone());
    *backend.psr4_mappings().write() = vec![phpantom_lsp::composer::Psr4Mapping {
        prefix: "App\\".to_string(),
        base_path: "src".to_string(),
        is_dev: false,
    }];

    for (rel, content) in files {
        let full = root.join(rel);
        std::fs::create_dir_all(full.parent().expect("parent")).expect("mkdir");
        std::fs::write(&full, content).expect("write");
        open_php(&backend, &uri(&dir, rel), content).await;
    }

    (backend, dir)
}

fn uri(dir: &tempfile::TempDir, rel: &str) -> Uri {
    let root = dunce::canonicalize(dir.path()).expect("canonical root");
    Uri::from_file_path(root.join(rel)).expect("uri")
}

async fn will_rename(
    backend: &Backend,
    dir: &tempfile::TempDir,
    renames: &[(&str, &str)],
) -> Option<WorkspaceEdit> {
    backend
        .will_rename_files(RenameFilesParams {
            files: renames
                .iter()
                .map(|(old, new)| FileRename {
                    old_uri: uri(dir, old),
                    new_uri: uri(dir, new),
                })
                .collect(),
        })
        .await
        .expect("willRenameFiles should not fail")
}

/// `rel`'s content once `edit` is applied to it.
fn edited(edit: &WorkspaceEdit, dir: &tempfile::TempDir, rel: &str, content: &str) -> String {
    apply_edits(content, &edits_for_uri(edit, &uri(dir, rel)))
}

const WIDGET: &str = "<?php\nnamespace App\\Old;\n\nclass Widget {}\n";
const CONSUMER: &str = "<?php\nnamespace App\\Http;\n\nuse App\\Old\\Widget;\n\nfunction make(): Widget { return new Widget(); }\n";

#[tokio::test]
async fn moving_a_file_to_another_directory_moves_its_class() {
    let (backend, dir) = workspace(&[
        ("src/Old/Widget.php", WIDGET),
        ("src/Http/make.php", CONSUMER),
    ])
    .await;

    let edit = will_rename(
        &backend,
        &dir,
        &[("src/Old/Widget.php", "src/New/Widget.php")],
    )
    .await
    .expect("the move should be planned");

    // The editor moves the file, and the edits land before it does.
    assert!(
        edit.document_changes.is_none(),
        "the edit must not move files itself: {edit:?}"
    );
    assert_eq!(
        edited(&edit, &dir, "src/Old/Widget.php", WIDGET),
        "<?php\nnamespace App\\New;\n\nclass Widget {}\n"
    );
    assert_eq!(
        edited(&edit, &dir, "src/Http/make.php", CONSUMER),
        CONSUMER.replace("use App\\Old\\Widget;", "use App\\New\\Widget;")
    );
}

#[tokio::test]
async fn renaming_a_file_renames_the_class_named_after_it() {
    let (backend, dir) = workspace(&[
        ("src/Old/Widget.php", WIDGET),
        ("src/Http/make.php", CONSUMER),
    ])
    .await;

    let edit = will_rename(
        &backend,
        &dir,
        &[("src/Old/Widget.php", "src/Old/Gadget.php")],
    )
    .await
    .expect("the rename should be planned");

    assert_eq!(
        edited(&edit, &dir, "src/Old/Widget.php", WIDGET),
        "<?php\nnamespace App\\Old;\n\nclass Gadget {}\n"
    );
    assert_eq!(
        edited(&edit, &dir, "src/Http/make.php", CONSUMER),
        "<?php\nnamespace App\\Http;\n\nuse App\\Old\\Gadget;\n\nfunction make(): Gadget { return new Gadget(); }\n"
    );
}

#[tokio::test]
async fn a_class_not_named_after_its_file_keeps_its_name() {
    let (backend, dir) = workspace(&[("src/Old/helpers.php", WIDGET)]).await;

    let edit = will_rename(
        &backend,
        &dir,
        &[("src/Old/helpers.php", "src/New/functions.php")],
    )
    .await
    .expect("the move should be planned");

    assert_eq!(
        edited(&edit, &dir, "src/Old/helpers.php", WIDGET),
        "<?php\nnamespace App\\New;\n\nclass Widget {}\n"
    );
}

#[tokio::test]
async fn a_class_whose_namespace_never_followed_its_path_keeps_it() {
    // PSR-4 expects `App\Misplaced` here, so the path does not decide the
    // namespace, and renaming the file only renames the class.
    let (backend, dir) = workspace(&[("src/Misplaced/Widget.php", WIDGET)]).await;

    let edit = will_rename(
        &backend,
        &dir,
        &[("src/Misplaced/Widget.php", "src/Other/Gadget.php")],
    )
    .await
    .expect("the rename should be planned");

    assert_eq!(
        edited(&edit, &dir, "src/Misplaced/Widget.php", WIDGET),
        "<?php\nnamespace App\\Old;\n\nclass Gadget {}\n"
    );
}

#[tokio::test]
async fn renaming_a_directory_moves_its_namespace() {
    let (backend, dir) = workspace(&[
        ("src/Old/Widget.php", WIDGET),
        ("src/Http/make.php", CONSUMER),
    ])
    .await;

    let edit = will_rename(&backend, &dir, &[("src/Old", "src/New")])
        .await
        .expect("the move should be planned");

    assert!(
        edit.document_changes.is_none(),
        "the edit must not move files itself: {edit:?}"
    );
    assert_eq!(
        edited(&edit, &dir, "src/Old/Widget.php", WIDGET),
        "<?php\nnamespace App\\New;\n\nclass Widget {}\n"
    );
    assert_eq!(
        edited(&edit, &dir, "src/Http/make.php", CONSUMER),
        CONSUMER.replace("use App\\Old\\Widget;", "use App\\New\\Widget;")
    );
}

#[tokio::test]
async fn files_that_refer_to_each_other_are_not_moved_together() {
    // Planned one at a time, each move would import the other class at
    // the namespace it is leaving.
    let gear = "<?php\nnamespace App\\Old;\n\nclass Gear { public function widget(): Widget { return new Widget(); } }\n";
    let (backend, dir) =
        workspace(&[("src/Old/Widget.php", WIDGET), ("src/Old/Gear.php", gear)]).await;

    let edit = will_rename(
        &backend,
        &dir,
        &[
            ("src/Old/Widget.php", "src/New/Widget.php"),
            ("src/Old/Gear.php", "src/New/Gear.php"),
        ],
    )
    .await;

    assert!(
        edit.is_none(),
        "entangled moves should not be edited: {edit:?}"
    );

    // Either one moved alone is planned.
    let alone = will_rename(&backend, &dir, &[("src/Old/Gear.php", "src/New/Gear.php")]).await;
    assert!(alone.is_some(), "a single move should be planned");
}

#[tokio::test]
async fn a_move_onto_an_existing_class_is_left_unedited() {
    let (backend, dir) = workspace(&[
        ("src/Old/Widget.php", WIDGET),
        (
            "src/Old/Gadget.php",
            "<?php\nnamespace App\\Old;\n\nclass Gadget {}\n",
        ),
    ])
    .await;

    let edit = will_rename(
        &backend,
        &dir,
        &[("src/Old/Widget.php", "src/Old/Gadget.php")],
    )
    .await;

    assert!(edit.is_none(), "the move should be refused: {edit:?}");
}

#[tokio::test]
async fn a_file_outside_any_mapping_keeps_its_namespace() {
    let (backend, dir) = workspace(&[("lib/Widget.php", WIDGET)]).await;

    let edit = will_rename(&backend, &dir, &[("lib/Widget.php", "lib/Gadget.php")])
        .await
        .expect("the rename should be planned");

    assert_eq!(
        edited(&edit, &dir, "lib/Widget.php", WIDGET),
        "<?php\nnamespace App\\Old;\n\nclass Gadget {}\n"
    );
}

#[tokio::test]
async fn file_renames_are_advertised() {
    let backend = create_test_backend();
    let result = backend
        .initialize(InitializeParams::default())
        .await
        .expect("initialize");
    let will_rename = result
        .capabilities
        .workspace
        .and_then(|workspace| workspace.file_operations)
        .and_then(|operations| operations.will_rename)
        .expect("willRenameFiles should be advertised");
    assert!(
        will_rename
            .filters
            .iter()
            .any(|filter| filter.pattern.glob == "**/*.php")
    );
}
