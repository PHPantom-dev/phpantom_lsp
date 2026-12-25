use super::*;
use crate::test_fixtures::make_backend;
use tower_lsp_server::gen_lsp_types::{DidChangeWatchedFilesParams, FileChangeType, FileEvent};

#[test]
fn translation_catalog_merges_roots_locales_groups_and_providers() {
    let backend = make_backend();
    let dir = tempfile::tempdir().unwrap();
    *backend.workspace.workspace_root.write() = Some(dir.path().to_path_buf());
    for directory in [
        "lang/en",
        "resources/lang/fr",
        "lang/es",
        "lang/vendor",
        "package/de",
    ] {
        std::fs::create_dir_all(dir.path().join(directory)).unwrap();
    }
    for (path, content) in [
        (
            "lang/en/messages.php",
            "<?php return ['hello' => 'Hello', 'group' => ['child' => 'yes']];",
        ),
        (
            "resources/lang/fr/messages.php",
            "<?php return ['hello' => 'Bonjour', 'group' => 'Groupe'];",
        ),
        ("lang/en.json", r#"{"Hello":"first", "Hello":"last"}"#),
        ("resources/lang/it.json", r#"{"Hello":"Ciao"}"#),
        ("lang/en/ignore.txt", "ignore"),
        ("lang/vendor/ignored.php", "<?php return ['key'=>'no'];"),
        ("package/de/mail.php", "<?php return ['sent'=>'Gesendet'];"),
        ("package/ignored.json", r#"{"ignored":"ignored"}"#),
    ] {
        std::fs::write(dir.path().join(path), content).unwrap();
    }
    backend
        .laravel
        .provider_resources
        .write()
        .trans_dirs
        .push(ProviderResource {
            path: dir.path().join("package"),
            namespace: "shop".to_string(),
        });
    let catalog = backend.cached_translations();
    assert_eq!(
        catalog
            .locales
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        ["de", "en", "es", "fr", "it"]
    );
    assert_eq!(catalog.entries["Hello"][0].value.as_deref(), Some("last"));
    assert_eq!(catalog.entries["messages.hello"].len(), 2);
    assert_eq!(
        catalog.entries["shop::mail.sent"][0].value.as_deref(),
        Some("Gesendet")
    );
    assert!(!catalog.entries.contains_key("ignored"));
    assert_eq!(backend.translation_definitions("messages").len(), 2);
    assert!(
        backend
            .translation_definitions("messages.missing")
            .is_empty()
    );
    assert_eq!(
        backend.resolve_trans_type("messages.hello").unwrap(),
        crate::php_type::PhpType::string()
    );
    assert_ne!(
        backend.resolve_trans_type("messages.group").unwrap(),
        crate::php_type::PhpType::string()
    );
    assert_eq!(backend.cached_trans_keys().len(), catalog.entries.len());
    assert!(Arc::ptr_eq(&catalog, &backend.cached_translations()));
    assert!(
        catalog.contains_uri(
            Uri::from_file_path(dir.path().join("package/de/mail.php"))
                .unwrap()
                .as_str()
        )
    );
}

#[test]
fn translation_catalog_resolves_relative_workspace_roots_and_absolute_providers() {
    let backend = make_backend();
    let cwd = std::env::current_dir().unwrap();
    let dir = tempfile::tempdir_in(&cwd).unwrap();
    *backend.workspace.workspace_root.write() =
        Some(dir.path().strip_prefix(&cwd).unwrap().to_path_buf());
    for directory in ["lang/en", "package/en"] {
        std::fs::create_dir_all(dir.path().join(directory)).unwrap();
    }
    for (path, content) in [
        ("lang/en/messages.php", "<?php return ['hello' => 'Hello'];"),
        ("lang/en.json", r#"{"Welcome":"Welcome home"}"#),
        (
            "package/en/provider.php",
            "<?php return ['registered' => 'Registered'];",
        ),
    ] {
        std::fs::write(dir.path().join(path), content).unwrap();
    }
    backend
        .laravel
        .provider_resources
        .write()
        .trans_dirs
        .extend(["package", "lang"].map(|path| ProviderResource {
            path: dir.path().join(path),
            namespace: String::new(),
        }));

    let catalog = backend.cached_translations();
    for (key, path, value) in [
        ("messages.hello", "lang/en/messages.php", "Hello"),
        ("Welcome", "lang/en.json", "Welcome home"),
        (
            "provider.registered",
            "package/en/provider.php",
            "Registered",
        ),
    ] {
        let uri = Uri::from_file_path(dir.path().join(path)).unwrap();
        let found = backend.translation_definitions(key);
        assert_eq!(found.len(), 1, "{key}: got {found:?}");
        assert_eq!(found[0].uri, uri, "{key}");
        assert_eq!(catalog.entries[key][0].value.as_deref(), Some(value));
        assert!(catalog.contains_uri(uri.as_str()), "{key}: {uri}");
    }
}

#[test]
fn translation_catalog_refreshes_buffers_close_and_watched_files() {
    let backend = make_backend();
    backend
        .resolved_class_cache
        .write()
        .laravel_mut()
        .set_enabled(true);
    let dir = tempfile::tempdir().unwrap();
    *backend.workspace.workspace_root.write() = Some(dir.path().to_path_buf());
    std::fs::create_dir_all(dir.path().join("resources/lang/en")).unwrap();
    let path = dir.path().join("resources/lang/en/messages.php");
    let uri = Uri::from_file_path(&path).unwrap();
    std::fs::write(&path, "<?php return ['key'=>'disk'];").unwrap();
    let catalog = backend.cached_translations();
    backend
        .laravel
        .string_key_cache
        .write()
        .invalidate_for_uri("file:///project/other.php", "<?php");
    assert!(Arc::ptr_eq(&catalog, &backend.cached_translations()));
    backend.open_files.write().insert(
        uri.to_string(),
        Arc::new("<?php return ['key'=>'buffer'];".to_string()),
    );
    backend
        .laravel
        .string_key_cache
        .write()
        .invalidate_for_uri(uri.as_str(), "");
    assert_eq!(
        backend.cached_translations().entries["messages.key"][0]
            .value
            .as_deref(),
        Some("buffer")
    );
    backend.open_files.write().remove(uri.as_str());
    backend.clear_file_maps(uri.as_str());
    assert_eq!(
        backend.cached_translations().entries["messages.key"][0]
            .value
            .as_deref(),
        Some("disk")
    );
    std::fs::write(&path, "<?php return ['new'=>'new'];").unwrap();
    assert!(backend.apply_watched_file_changes(
        &DidChangeWatchedFilesParams {
            changes: vec![FileEvent {
                uri,
                kind: FileChangeType::Changed
            }],
        },
        dir.path()
    ));
    assert!(
        backend
            .cached_translations()
            .entries
            .contains_key("messages.new")
    );
    let json = dir.path().join("resources/lang/fr.json");
    std::fs::write(&json, r#"{"Bonjour":"Salut"}"#).unwrap();
    assert!(backend.apply_watched_file_changes(
        &DidChangeWatchedFilesParams {
            changes: vec![FileEvent {
                uri: Uri::from_file_path(json).unwrap(),
                kind: FileChangeType::Created
            }],
        },
        dir.path()
    ));
    assert!(
        backend
            .cached_translations()
            .entries
            .contains_key("Bonjour")
    );
}

#[test]
fn translation_catalog_handles_missing_and_unreadable_files() {
    let backend = make_backend();
    assert!(backend.cached_translations().entries.is_empty());
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("lang/en/bad.php")).unwrap();
    std::fs::write(dir.path().join("lang/en/invalid.php"), [0xff]).unwrap();
    *backend.workspace.workspace_root.write() = Some(dir.path().to_path_buf());
    backend
        .laravel
        .string_key_cache
        .write()
        .translations
        .forget();
    assert!(backend.cached_translations().entries.is_empty());
}

#[test]
fn translation_catalog_decodes_php_keys_and_preserves_their_raw_ranges() {
    let backend = make_backend();
    let dir = tempfile::tempdir().unwrap();
    *backend.workspace.workspace_root.write() = Some(dir.path().to_path_buf());
    std::fs::create_dir_all(dir.path().join("lang/en")).unwrap();
    std::fs::write(
        dir.path().join("lang/en/messages.php"),
        "<?php return ['it\\'s' => 'It\\'s :name'];",
    )
    .unwrap();
    let catalog = backend.cached_translations();
    let entry = &catalog.entries["messages.it's"][0];
    assert_eq!(entry.value.as_deref(), Some("It's :name"));
    assert_eq!(entry.range.end.character - entry.range.start.character, 5);
}

#[cfg(unix)]
#[test]
fn translation_catalog_handles_invalid_and_removed_paths() {
    use std::os::unix::ffi::OsStringExt;
    let backend = make_backend();
    let dir = tempfile::tempdir().unwrap();
    let mut catalog = TranslationCatalog::default();
    catalog.insert_file(&backend, Path::new("relative.php"), "en", "", None);
    assert!(catalog.files.is_empty());
    let invalid = dir.path().join(std::ffi::OsString::from_vec(vec![0xff]));
    catalog.insert_locale(&backend, &invalid, "");
    assert!(catalog.locales.is_empty());
    // Editor URIs can describe paths the host filesystem cannot create.
    let invalid_file = dir.path().join(std::ffi::OsString::from_vec(vec![
        0xff, b'.', b'p', b'h', b'p',
    ]));
    let uri = Uri::from_file_path(&invalid_file).unwrap();
    backend
        .open_files
        .write()
        .insert(uri.to_string(), Arc::new("<?php return [];".to_string()));
    catalog.insert_file(&backend, &invalid_file, "en", "", None);
    catalog.insert_locale_entry(&backend, &invalid_file, "en", "", "", false);
    assert!(catalog.files.is_empty());
    catalog.insert_locale(&backend, &dir.path().join("removed"), "");
    assert!(catalog.entries.is_empty());
}

#[test]
fn translation_catalog_rejects_invalid_open_group_uris() {
    let backend = make_backend();
    let mut catalog = TranslationCatalog::default();

    for uri in ["relative.php", "https://example.test/lang/en/messages.php"] {
        catalog.insert_open_group(&backend, uri, "en", "messages");
        assert!(catalog.files.is_empty(), "{uri}");
        assert!(catalog.entries.is_empty(), "{uri}");
        assert!(catalog.locales.is_empty(), "{uri}");
    }
}

// macOS filesystems reject non-UTF-8 filenames before the scanner sees them.
#[cfg(target_os = "linux")]
#[test]
fn translation_catalog_skips_non_utf8_entries_without_losing_valid_translations() {
    use std::os::unix::ffi::OsStringExt;

    let backend = make_backend();
    let dir = tempfile::tempdir().unwrap();
    let locale = dir.path().join("en");
    std::fs::create_dir(&locale).unwrap();
    let invalid_name = std::ffi::OsString::from_vec(vec![0xff, b'.', b'p', b'h', b'p']);
    std::fs::write(
        locale.join(invalid_name),
        "<?php return ['ignored' => 'no'];",
    )
    .unwrap();
    std::fs::write(
        locale.join("messages.php"),
        "<?php return ['saved' => 'Saved'];",
    )
    .unwrap();

    let mut catalog = TranslationCatalog::default();
    catalog.insert_locale(&backend, &locale, "");

    assert_eq!(catalog.files.len(), 1);
    assert_eq!(catalog.entries.len(), 1);
    assert_eq!(
        catalog.entries["messages.saved"][0].value.as_deref(),
        Some("Saved")
    );
}
