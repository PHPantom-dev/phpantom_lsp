use super::*;

fn indexed(backend: &Backend, fqn: &str) -> bool {
    backend.symbols.fqn_class_index.read().contains_key(fqn)
}

fn write_class(dir: &Path, name: &str) {
    std::fs::write(
        dir.join(format!("{name}.php")),
        format!("<?php\nnamespace App;\nclass {name} {{}}\n"),
    )
    .expect("class file");
}

/// An HTML file gets no symbol map unless it is a template of a Twig
/// project. A refresh must not list it as new each time, which would
/// re-infer every Blade template on every request.
#[test]
fn a_refresh_leaves_out_resource_files_the_index_does_not_read() {
    for is_twig in [true, false] {
        refresh_finds_nothing_new_with_an_html_file(is_twig);
    }
}

fn refresh_finds_nothing_new_with_an_html_file(is_twig: bool) {
    let dir = tempfile::tempdir().expect("temp dir");
    let src = dir.path().join("src");
    std::fs::create_dir_all(&src).expect("src dir");
    write_class(&src, "Known");
    std::fs::write(dir.path().join("page.html"), "<p>{{ title }}</p>\n").expect("html");
    std::fs::write(dir.path().join("services.yaml"), "services: {}\n").expect("yaml");

    let backend = Backend::new_test_with_workspace(dir.path().to_path_buf(), Vec::new());
    backend.set_is_twig(is_twig);
    backend.ensure_workspace_indexed();

    let work = backend.discover_workspace_index_work(Some(dir.path()), None, Some(1));
    assert!(work.phase2_work.is_empty());
    assert!(
        work.resource_work.is_empty(),
        "nothing changed, but the refresh queued {:?} (Twig project: {is_twig})",
        work.resource_work
    );
}

/// Once the client's watchers are live and one refresh has walked, a
/// refresh leaves the walk to them; losing them brings the walk back.
#[test]
fn a_refresh_stops_walking_once_the_watchers_are_live() {
    let dir = tempfile::tempdir().expect("temp dir");
    let src = dir.path().join("src");
    std::fs::create_dir_all(&src).expect("src dir");
    write_class(&src, "Known");

    let backend = Backend::new_test_with_workspace(dir.path().to_path_buf(), Vec::new());
    backend.ensure_workspace_indexed_for_request();
    backend.workspace_index.watchers_accepted();

    // Created before the client began watching: the first refresh after
    // the registration still walks for it.
    write_class(&src, "Early");
    backend.ensure_workspace_indexed_for_request();
    assert!(indexed(&backend, "App\\Early"));

    write_class(&src, "Late");
    backend.ensure_workspace_indexed_for_request();
    assert!(
        !indexed(&backend, "App\\Late"),
        "a live watcher reports the file, so the refresh must not walk"
    );

    backend.workspace_index.watchers_lost();
    backend.ensure_workspace_indexed_for_request();
    assert!(indexed(&backend, "App\\Late"));
}

/// A registration replaced while its walk ran needs a walk of its own.
#[test]
fn a_walk_counts_only_for_the_registration_it_started_under() {
    let state = crate::backend::WorkspaceIndexState::default();
    assert_eq!(state.refresh_walk(), RefreshWalk::Walk);

    state.watchers_accepted();
    let RefreshWalk::WalkThenTrust(first) = state.refresh_walk() else {
        panic!("a new registration walks once");
    };
    state.watchers_accepted();
    state.refresh_walked(first);
    assert!(matches!(
        state.refresh_walk(),
        RefreshWalk::WalkThenTrust(_)
    ));

    let RefreshWalk::WalkThenTrust(second) = state.refresh_walk() else {
        unreachable!()
    };
    state.refresh_walked(second);
    assert_eq!(state.refresh_walk(), RefreshWalk::Skip);
}

/// A tree reached through a symlink is watched only by a client that can
/// base a pattern on it, so for any other client the refresh keeps walking.
#[cfg(unix)]
#[test]
fn a_refresh_walks_a_linked_tree_the_watchers_cannot_reach() {
    let dir = tempfile::tempdir().expect("temp dir");
    let outside = tempfile::tempdir().expect("outside dir");
    let workspace = dir.path().join("project");
    let src = workspace.join("src");
    std::fs::create_dir_all(&src).expect("src dir");
    write_class(&src, "Known");
    write_class(outside.path(), "Linked");
    std::os::unix::fs::symlink(outside.path(), src.join("linked")).expect("link");

    let backend = Backend::new_test_with_workspace(workspace.clone(), Vec::new());
    backend.ensure_workspace_indexed_for_request();
    assert!(
        indexed(&backend, "App\\Linked"),
        "the walk follows the link"
    );
    assert!(!backend.caps().relative_pattern_watchers);

    backend.workspace_index.watchers_accepted();
    backend.ensure_workspace_indexed_for_request();

    write_class(outside.path(), "Added");
    backend.ensure_workspace_indexed_for_request();
    assert!(indexed(&backend, "App\\Added"));
}
