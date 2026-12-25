use crate::Backend;
use crate::reference_index::{ReferenceIndexKey, string_key_reference_key};
use crate::symbol_map::StringKeyKind;
use tower_lsp_server::gen_lsp_types::Uri;

#[cfg(unix)]
use std::os::unix::fs::symlink;

/// The files a backend without a reference index finds for one view name.
fn view_candidates(backend: &Backend, name: &str) -> Vec<String> {
    let key = string_key_reference_key(StringKeyKind::View, name);
    let mut uris: Vec<String> = backend
        .reference_candidate_uris_for_keys(&[key])
        .expect("view names are indexed without the reference index")
        .iter()
        .map(|uri| uri.to_string())
        .collect();
    uris.sort();
    uris
}

#[test]
fn headless_view_names_follow_edits_and_removal() {
    let mut backend = Backend::new_test();
    backend.state_mut().skip_reference_index = true;
    let caller = "file:///project/app/Controller.php";
    let page = "file:///project/app/Page.php";
    backend.update_ast(caller, "<?php\nview('shop'); new Item();\n");
    // Only the receiver's type settles this one, so it is a candidate.
    backend.update_ast(
        page,
        "<?php\nclass Page extends \\Filament\\Pages\\Page { protected string $view = 'shop'; }\n",
    );
    assert_eq!(view_candidates(&backend, "shop"), vec![caller, page]);
    assert!(view_candidates(&backend, "cart").is_empty());

    backend.update_ast(caller, "<?php\nview('cart');\n");
    assert_eq!(view_candidates(&backend, "shop"), vec![page]);
    assert_eq!(view_candidates(&backend, "cart"), vec![caller]);

    backend.update_ast(caller, "<?php\n");
    assert!(view_candidates(&backend, "cart").is_empty());

    backend.clear_file_maps(page);
    assert!(view_candidates(&backend, "shop").is_empty());

    // Everything else still has no index to answer from.
    assert!(
        backend
            .reference_candidate_uris_for_keys(&[ReferenceIndexKey::class("Item")])
            .is_none()
    );
}

#[test]
fn headless_inference_skips_non_candidate_callers() {
    let dir = tempfile::tempdir().expect("failed to create test workspace");
    let root = dunce::canonicalize(dir.path()).expect("test workspace should canonicalize");
    let views = root.join("resources/views");
    let app = root.join("app");
    std::fs::create_dir_all(&views).expect("failed to create view directory");
    std::fs::create_dir_all(&app).expect("failed to create app directory");

    let target = views.join("shop.blade.php");
    let matching = app.join("MatchingController.php");
    let unrelated = app.join("UnrelatedController.php");
    let matching_source = "<?php\nview('shop', ['kept' => 1]);\n";
    let unrelated_source = "<?php\nview('other', ['excluded' => 2]);\n";
    std::fs::write(&target, "").expect("failed to write target view");
    std::fs::write(&matching, matching_source).expect("failed to write matching caller");
    std::fs::write(&unrelated, unrelated_source).expect("failed to write unrelated caller");

    let mut backend = Backend::new_test_with_workspace(root, Vec::new());
    backend.state_mut().skip_reference_index = true;
    for (path, source) in [(&matching, matching_source), (&unrelated, unrelated_source)] {
        let uri = Uri::from_file_path(path).expect("caller path should become a file URI");
        backend.update_ast(uri.as_str(), source);
    }

    let snapshot = backend.view_caller_snapshot();
    assert_eq!(snapshot.files.len(), 2);
    assert_eq!(view_candidates(&backend, "shop").len(), 1);
    assert_eq!(view_candidates(&backend, "other").len(), 1);

    let target_uri = Uri::from_file_path(target).expect("target path should become a file URI");
    assert_eq!(
        backend.view_names_for_blade_uri(target_uri.as_str()),
        vec!["shop"]
    );
    let scope = backend.compute_blade_injected_vars(target_uri.as_str(), "", Some(&snapshot), None);

    assert!(
        scope.vars.iter().any(|(name, _)| name == "kept"),
        "matching caller should contribute its data: {scope:?}"
    );
    assert!(
        scope.vars.iter().all(|(name, _)| name != "excluded"),
        "non-candidate caller must be skipped: {scope:?}"
    );
}

#[cfg(unix)]
#[test]
fn view_name_resolution_normalizes_aliased_file_paths() {
    let dir = tempfile::tempdir().expect("failed to create test workspace");
    let real_root = dir.path().join("real-project");
    let linked_root = dir.path().join("linked-project");
    let views = real_root.join("resources/views");
    std::fs::create_dir_all(&views).expect("failed to create view directory");
    symlink(&real_root, &linked_root).expect("failed to create workspace alias");

    let real_template = views.join("shop.blade.php");
    std::fs::write(&real_template, "").expect("failed to write view");
    let linked_template = linked_root.join("resources/views/shop.blade.php");
    let linked_uri =
        Uri::from_file_path(&linked_template).expect("view path should become a file URI");
    let backend = Backend::new_test_with_workspace(linked_root, Vec::new());

    assert_eq!(
        backend.view_names_for_blade_uri(linked_uri.as_str()),
        vec!["shop"]
    );

    std::fs::remove_file(real_template).expect("failed to remove view");
    assert_eq!(
        backend.view_names_for_blade_uri(linked_uri.as_str()),
        vec!["shop"]
    );
}

/// A template that is itself a symlink into a shared directory is
/// still addressable by the name it has inside the view root.
#[cfg(unix)]
#[test]
fn view_name_resolution_keeps_symlinked_templates() {
    let dir = tempfile::tempdir().expect("failed to create test workspace");
    let root = dir.path().join("project");
    let views = root.join("resources/views");
    let shared = dir.path().join("shared");
    std::fs::create_dir_all(&views).expect("failed to create view directory");
    std::fs::create_dir_all(&shared).expect("failed to create shared directory");

    let shared_template = shared.join("shop.blade.php");
    std::fs::write(&shared_template, "").expect("failed to write view");
    let template = views.join("shop.blade.php");
    symlink(&shared_template, &template).expect("failed to link view into the root");

    let uri = Uri::from_file_path(&template).expect("view path should become a file URI");
    let backend = Backend::new_test_with_workspace(root, Vec::new());

    assert_eq!(backend.view_names_for_blade_uri(uri.as_str()), vec!["shop"]);
}
