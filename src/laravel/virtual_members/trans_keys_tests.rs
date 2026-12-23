use crate::Backend;
use crate::php_type::PhpType;

/// `__()` return types are resolved through the shared loaders, which run
/// inside the workspace index pass. Building the translation shapes must
/// therefore not wait on the index lock, or the index would lock it twice.
#[test]
fn translation_types_resolve_while_the_workspace_index_is_held() {
    let dir = tempfile::tempdir().expect("temp dir");
    let lang = dir.path().join("lang/en");
    std::fs::create_dir_all(&lang).expect("lang dir");
    std::fs::write(
        lang.join("messages.php"),
        "<?php\nreturn [\n    'welcome' => 'Welcome',\n    'checkout' => ['headline' => 'Check out'],\n];\n",
    )
    .expect("lang file");

    let backend = Backend::new_test_with_workspace(dir.path().to_path_buf(), Vec::new());
    let indexing = backend.workspace_index.lock.lock();

    let (done_tx, done_rx) = std::sync::mpsc::channel();
    let resolver = {
        let backend = backend.clone_for_blocking();
        std::thread::spawn(move || {
            let leaf = backend.resolve_trans_type("messages.welcome");
            let group = backend.resolve_trans_type("messages.checkout");
            done_tx.send((leaf, group)).expect("report result");
        })
    };

    let (leaf, group) = done_rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("translation types must not wait on the workspace index");
    drop(indexing);
    resolver.join().expect("resolver thread");

    assert_eq!(leaf, Some(PhpType::string()));
    assert_eq!(group, Some(super::trans_group_type()));
}

#[test]
fn application_translation_files_report_their_locale_and_group() {
    use super::app_lang_locale_and_group;

    let root = "file:///app";
    for (uri, group) in [
        ("file:///app/lang/en/messages.php", Some(("en", "messages"))),
        (
            "file:///app/resources/lang/en/validation.php",
            Some(("en", "validation")),
        ),
        (
            "file:///app/lang/en/admin/users.php",
            Some(("en", "admin/users")),
        ),
        ("file:///app/lang/vendor/billing/en/invoice.php", None),
        ("file:///app/packages/billing/lang/en/invoice.php", None),
        ("file:///app/lang/en.php", None),
        ("file:///app/language/en/messages.php", None),
        ("file:///other/lang/en/messages.php", None),
    ] {
        assert_eq!(app_lang_locale_and_group(root, uri), group, "{uri}");
    }
}

/// Runs `build` on another thread against a workspace holding a file whose
/// DQL receiver is typed by `helper`, and fails when it does not return or
/// confirms what the DQL names.
///
/// Confirming what that DQL names runs the type engine, so a build that asks
/// for confirmed symbol maps while it holds its build lock reaches the same
/// lock again.
fn build_beside_a_dql_receiver_typed_by(helper: &str, build: fn(&crate::Backend)) {
    let dir = tempfile::tempdir().expect("temp dir");
    let root = dunce::canonicalize(dir.path()).expect("canonical root");
    let backend = Backend::new_test_with_workspace(root.clone(), Vec::new());
    let path = root.join("Repository.php");
    let source = format!(
        "<?php\nfunction load(): void {{\n    $manager = {helper};\n    \
         $manager->createQuery('SELECT u FROM App\\\\User u');\n    \
         $manager->extend('sku');\n}}\n"
    );
    // Confirmation reads the file, so it has to exist as well as be parsed.
    std::fs::write(&path, &source).expect("source file");
    let uri = crate::util::path_to_uri(&path);
    backend.update_ast(&uri, &source);
    assert!(
        backend
            .published_symbol_map(&uri)
            .is_some_and(|map| map.doctrine.has_dql_names()),
        "the file must name a class in DQL"
    );

    let (done_tx, done_rx) = std::sync::mpsc::channel();
    let worker = backend.clone_for_blocking();
    std::thread::spawn(move || {
        build(&worker);
        done_tx.send(()).expect("report result");
    });
    done_rx
        .recv_timeout(std::time::Duration::from_secs(20))
        .expect("the build must not wait on its own lock");
    assert!(
        backend.doctrine_confirmed_maps.read().is_empty(),
        "the build must not confirm what the DQL names"
    );
}

#[test]
fn building_translations_beside_a_dql_receiver_does_not_wait_on_itself() {
    build_beside_a_dql_receiver_typed_by("__('messages.welcome')", |backend| {
        backend.cached_translations();
    });
}

#[test]
fn building_config_trees_beside_a_dql_receiver_does_not_wait_on_itself() {
    build_beside_a_dql_receiver_typed_by("config('app.name')", |backend| {
        backend.cached_config_trees();
    });
}

#[test]
fn building_routes_does_not_confirm_dql() {
    build_beside_a_dql_receiver_typed_by("__('messages.welcome')", |backend| {
        backend.cached_routes();
    });
}

#[test]
fn building_validation_rules_does_not_confirm_dql() {
    build_beside_a_dql_receiver_typed_by("__('messages.welcome')", |backend| {
        backend.cached_validation_rules();
    });
}
