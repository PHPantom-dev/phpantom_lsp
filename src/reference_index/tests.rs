use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::*;
use crate::Backend;
#[cfg(feature = "laravel")]
use crate::symbol_map::LaravelConfigResource;
use crate::symbol_map::{SelfStaticParentKind, SymbolKind, SymbolMap, SymbolSpan};

#[cfg(feature = "laravel")]
#[test]
fn method_candidates_match_arbitrary_case_without_changing_member_keys() {
    let mut index = ReferenceIndexInner::default();
    for (name, is_static, uri) in [
        ("extendDependent", false, "file:///project/instance.php"),
        ("eXtEnDiMpLiCiT", true, "file:///project/static.php"),
        ("EXTENDDEPENDENT", false, "file:///project/static.php"),
        ("extendOther", false, "file:///project/unrelated.php"),
    ] {
        index.by_key.insert(
            ReferenceIndexKey::Member {
                name: name.to_string(),
                is_static,
            },
            FxMap::from_iter([(Arc::from(uri), 1)]),
        );
    }
    index.by_key.insert(
        ReferenceIndexKey::function("extendDependent"),
        FxMap::from_iter([(Arc::from("file:///project/function.php"), 1)]),
    );
    let candidates = index.method_candidate_uris(&["extenddependent", "EXTENDIMPLICIT"]);
    assert_eq!(candidates.len(), 2);
    assert!(candidates.contains("file:///project/instance.php"));
    assert!(candidates.contains("file:///project/static.php"));
    assert!(index.method_candidate_uris(&["missing"]).is_empty());
    assert!(
        index
            .get(&ReferenceIndexKey::Member {
                name: "extendDependent".to_string(),
                is_static: false
            })
            .is_some()
    );
    assert!(
        index
            .get(&ReferenceIndexKey::Member {
                name: "extenddependent".to_string(),
                is_static: false
            })
            .is_none()
    );
}

#[cfg(feature = "laravel")]
#[test]
fn candidate_lookup_is_disabled_until_workspace_is_indexed() {
    let backend = Backend::new_test();
    let uri = "file:///project/src/Foo.php";
    backend.update_ast(
        uri,
        "<?php\nnamespace App;\nclass Foo {}\n$foo = new Foo();\n",
    );

    let candidates =
        backend.reference_candidate_uris_for_keys(&[ReferenceIndexKey::class("App\\Foo")]);

    assert!(candidates.is_none());
    assert!(
        backend
            .reference_candidate_uris_for_methods(&["extend"])
            .is_none()
    );
}

#[cfg(feature = "laravel")]
#[test]
fn candidate_lookup_is_disabled_when_reference_indexing_is_skipped() {
    let mut backend = Backend::new_test();
    backend.state_mut().skip_reference_index = true;
    backend
        .workspace_index
        .indexed
        .store(true, Ordering::Release);

    let candidates =
        backend.reference_candidate_uris_for_keys(&[ReferenceIndexKey::class("App\\Foo")]);

    assert!(candidates.is_none());
    assert!(
        backend
            .reference_candidate_uris_for_methods(&["extend"])
            .is_none()
    );
}

#[test]
fn reference_index_populates_candidates_from_parsed_file() {
    let backend = Backend::new_test();
    let uri = "file:///project/src/Foo.php";
    backend.update_ast(
        uri,
        "<?php\nnamespace App;\nclass Foo { public string $name; public function save(): void {} }\nfunction helper(): void {}\n$foo = new Foo();\n$foo->save();\nconfig('app.name');\n",
    );
    backend
        .workspace_index
        .indexed
        .store(true, Ordering::Release);

    assert_candidate_contains(&backend, ReferenceIndexKey::class("App\\Foo"), uri);
    assert_candidate_contains(&backend, ReferenceIndexKey::function("App\\helper"), uri);
    assert_candidate_contains(
        &backend,
        ReferenceIndexKey::Member {
            name: "save".to_string(),
            is_static: false,
        },
        uri,
    );
    assert_candidate_contains(
        &backend,
        ReferenceIndexKey::Member {
            name: "name".to_string(),
            is_static: false,
        },
        uri,
    );
    // `config()` keys are recorded by the Laravel support.
    #[cfg(feature = "laravel")]
    assert_candidate_contains(
        &backend,
        ReferenceIndexKey::StringKey {
            kind: StringKeyKind::Config,
            key: "app.name".to_string(),
        },
        uri,
    );
}

#[cfg(feature = "laravel")]
#[test]
fn config_resources_and_generic_config_keys_share_one_canonical_candidate_key() {
    let backend = Backend::new_test();
    backend
        .workspace_index
        .indexed
        .store(true, Ordering::Release);
    let resource_uri = "file:///project/src/CacheConsumer.php";
    let config_uri = "file:///project/src/ConfigConsumer.php";
    let queue_uri = "file:///project/src/QueueConsumer.php";

    backend.reindex_references_for_symbol_maps_batch(vec![
        (
            resource_uri.to_string(),
            string_key_map(
                StringKeyKind::ConfigResource(LaravelConfigResource::CacheStore),
                "redis",
            ),
        ),
        (
            config_uri.to_string(),
            string_key_map(StringKeyKind::Config, "cache.stores.redis"),
        ),
        (
            queue_uri.to_string(),
            string_key_map(
                StringKeyKind::ConfigResource(LaravelConfigResource::QueueConnection),
                "redis",
            ),
        ),
    ]);

    let resource_key = string_key_reference_key(
        StringKeyKind::ConfigResource(LaravelConfigResource::CacheStore),
        "redis",
    );
    let config_key = string_key_reference_key(StringKeyKind::Config, "cache.stores.redis");
    assert_eq!(resource_key, config_key);
    assert_candidate_contains(&backend, config_key.clone(), resource_uri);
    assert_candidate_contains(&backend, config_key, config_uri);
    let queue_key = string_key_reference_key(
        StringKeyKind::ConfigResource(LaravelConfigResource::QueueConnection),
        "redis",
    );
    assert_candidate_contains(&backend, queue_key.clone(), queue_uri);
    assert_candidate_not_contains(&backend, queue_key, resource_uri);

    let index = backend.reference_index.read();
    assert_eq!(index.by_key.len(), 2);
    assert_eq!(index.uri_keys.get(resource_uri).map(Vec::len), Some(1));
    assert_eq!(index.uri_keys.get(config_uri).map(Vec::len), Some(1));
    assert_eq!(index.uri_keys.get(queue_uri).map(Vec::len), Some(1));
}

#[cfg(feature = "laravel")]
#[test]
fn non_config_laravel_string_keys_keep_their_original_identity() {
    assert_eq!(
        string_key_reference_key(StringKeyKind::View, "dashboard"),
        ReferenceIndexKey::StringKey {
            kind: StringKeyKind::View,
            key: "dashboard".to_string(),
        }
    );
    assert_eq!(
        string_key_reference_key(
            StringKeyKind::ConfigResource(LaravelConfigResource::CacheStore),
            "null",
        ),
        ReferenceIndexKey::StringKey {
            kind: StringKeyKind::ConfigResource(LaravelConfigResource::CacheStore),
            key: "null".to_string(),
        }
    );
    assert_eq!(
        string_key_reference_key(
            StringKeyKind::ConfigResource(LaravelConfigResource::DatabaseConnection),
            "mysql::read",
        ),
        ReferenceIndexKey::StringKey {
            kind: StringKeyKind::Config,
            key: "database.connections.mysql".to_string(),
        }
    );
}

#[test]
fn reference_index_evicts_candidates_when_file_maps_clear() {
    let backend = Backend::new_test();
    let uri = "file:///project/src/Foo.php";
    backend.update_ast(uri, "<?php\nnamespace App;\nclass Foo {}\nnew Foo();\n");
    backend
        .workspace_index
        .indexed
        .store(true, Ordering::Release);

    assert_candidate_contains(&backend, ReferenceIndexKey::class("App\\Foo"), uri);

    backend.clear_file_maps(uri);

    let candidates =
        backend.reference_candidate_uris_for_keys(&[ReferenceIndexKey::class("App\\Foo")]);
    assert!(candidates.unwrap().is_empty());
}

#[test]
fn batch_reindex_replaces_existing_uri_and_keeps_last_duplicate() {
    let backend = Backend::new_test();
    backend
        .workspace_index
        .indexed
        .store(true, Ordering::Release);
    let uri = "file:///project/src/Foo.php".to_string();

    backend.reindex_references_for_symbol_maps_batch(vec![(
        uri.clone(),
        class_declaration_symbol_map("Old"),
    )]);
    assert_candidate_contains(&backend, ReferenceIndexKey::class("Old"), &uri);

    backend.reindex_references_for_symbol_maps_batch(vec![
        (uri.clone(), class_declaration_symbol_map("First")),
        (uri.clone(), class_declaration_symbol_map("Second")),
    ]);

    assert_candidate_not_contains(&backend, ReferenceIndexKey::class("Old"), &uri);
    assert_candidate_not_contains(&backend, ReferenceIndexKey::class("First"), &uri);
    assert_candidate_contains(&backend, ReferenceIndexKey::class("Second"), &uri);
}

#[test]
fn batch_reindex_empty_input_is_noop() {
    let backend = Backend::new_test();
    backend.reindex_references_for_symbol_maps_batch(Vec::new());
    assert!(backend.reference_index.read().is_empty());
}

#[test]
fn headless_backend_skips_reference_indexing() {
    let backend = Backend::new_headless();
    let uri = "file:///project/src/Foo.php".to_string();

    backend.reindex_references_for_symbol_maps_batch(vec![(
        uri,
        class_declaration_symbol_map("App\\Foo"),
    )]);

    assert!(backend.reference_index.read().is_empty());
}

#[test]
fn batch_reindex_skips_vendor_and_stub_uris() {
    let dir = tempfile::tempdir().expect("temp dir");
    let vendor = dir.path().join("vendor");
    std::fs::create_dir_all(&vendor).expect("vendor dir");

    let backend = Backend::new_test();
    backend.add_vendor_dir(&vendor);
    backend
        .workspace_index
        .indexed
        .store(true, Ordering::Release);

    let user_uri = "file:///project/src/User.php".to_string();
    let vendor_uri = crate::util::path_to_uri(&vendor.join("Package.php"));
    backend.reindex_references_for_symbol_maps_batch(vec![
        (user_uri.clone(), class_declaration_symbol_map("User")),
        (vendor_uri.clone(), class_declaration_symbol_map("Package")),
        (
            "phpantom-stub://core.php".to_string(),
            class_declaration_symbol_map("StubClass"),
        ),
        (
            "phpantom-stub-fn://core.php".to_string(),
            class_declaration_symbol_map("StubFunctionClass"),
        ),
    ]);

    assert_candidate_contains(&backend, ReferenceIndexKey::class("User"), &user_uri);
    assert_candidate_not_contains(&backend, ReferenceIndexKey::class("Package"), &vendor_uri);
    assert_candidate_not_contains(
        &backend,
        ReferenceIndexKey::class("StubClass"),
        "phpantom-stub://core.php",
    );
    assert_candidate_not_contains(
        &backend,
        ReferenceIndexKey::class("StubFunctionClass"),
        "phpantom-stub-fn://core.php",
    );
}

#[test]
fn self_static_parent_without_enclosing_class_is_not_indexed() {
    let backend = Backend::new_test();
    backend
        .workspace_index
        .indexed
        .store(true, Ordering::Release);
    let uri = "file:///project/src/Loose.php".to_string();

    backend.reindex_references_for_symbol_maps_batch(vec![(
        uri,
        Arc::new(SymbolMap {
            spans: vec![SymbolSpan {
                start: 6,
                end: 10,
                kind: SymbolKind::SelfStaticParent(SelfStaticParentKind::Self_),
            }],
            ..SymbolMap::default()
        }),
    )]);

    let candidates = backend
        .reference_candidate_uris_for_keys(&[ReferenceIndexKey::class("self")])
        .expect("workspace should be marked indexed");
    assert!(candidates.is_empty());
}

#[test]
fn zero_offset_property_declaration_is_not_indexed() {
    let backend = Backend::new_test();
    backend
        .workspace_index
        .indexed
        .store(true, Ordering::Release);
    let uri = "file:///project/src/Foo.php".to_string();

    let mut class = crate::types::ClassInfo {
        name: crate::atom::atom("Foo"),
        ..crate::types::ClassInfo::default()
    };
    class.properties = crate::types::SharedVec::from_vec(vec![Arc::new(
        crate::types::PropertyInfo::virtual_property("name", None),
    )]);
    backend
        .symbols
        .uri_classes_index
        .write()
        .insert(uri.clone(), vec![Arc::new(class)]);

    backend.reindex_references_for_symbol_maps_batch(vec![(uri, Arc::new(SymbolMap::default()))]);

    let candidates = backend
        .reference_candidate_uris_for_keys(&[ReferenceIndexKey::Member {
            name: "name".to_string(),
            is_static: false,
        }])
        .expect("workspace should be marked indexed");
    assert!(candidates.is_empty());
}

/// A typed receiver's candidate is filed only under the kinds the
/// project reads: a Symfony `->get('page')` could be a Drupal config
/// factory's or config object's read, but never is outside Drupal.
#[cfg(feature = "symfony")]
#[test]
fn typed_receiver_candidates_file_only_enabled_kinds() {
    let backend = Backend::new_test();
    backend.set_is_symfony(true);
    let map = SymbolMap {
        typed_receiver_sites: vec![crate::symbol_map::TypedReceiverSite {
            start: 0,
            end: 4,
            key: "page".to_string(),
            is_write: false,
            is_optional: false,
            guards: 0,
            receiver: crate::symbol_map::ReceiverClass::ContainerLookup,
        }],
        ..SymbolMap::default()
    };
    let kinds: Vec<StringKeyKind> = backend
        .reference_entries_for_symbol_map(
            backend
                .published_file("file:///project/src/Foo.php")
                .view("file:///project/src/Foo.php"),
            &map,
        )
        .into_iter()
        .filter_map(|(key, _)| match key {
            ReferenceIndexKey::StringKey { kind, .. } => Some(kind),
            _ => None,
        })
        .collect();
    assert_eq!(
        kinds,
        [StringKeyKind::ContainerParameter, StringKeyKind::ServiceId]
    );
}

#[cfg(feature = "laravel")]
#[test]
fn queue_name_completion_indexes_a_candidate_file_once_and_evicts_it_on_edit() {
    let backend = Backend::new_test();
    let uri = crate::util::path_to_uri(&std::env::temp_dir().join("QueueIndex.php"));
    let source = "<?php $job->onQueue('emails'); $job->onQueue('reports');";
    let marker = ReferenceIndexKey::QueueNameSites;
    backend.mark_workspace_indexed();
    backend
        .resolved_class_cache
        .write()
        .laravel_mut()
        .set_enabled(false);
    backend.update_ast(&uri, "<?php $job->onQueue('emails');");
    assert_candidate_not_contains(&backend, marker.clone(), &uri);

    backend
        .resolved_class_cache
        .write()
        .laravel_mut()
        .set_enabled(true);
    backend.update_ast(&uri, source);
    let entries = backend.reference_entries_for_symbol_map(
        backend.published_file(&uri).view(&uri),
        &backend.symbol_map_for(&uri).unwrap(),
    );
    assert_eq!(entries.iter().filter(|(key, _)| key == &marker).count(), 1);
    #[cfg(feature = "mem-audit")]
    assert_eq!(marker.audit_heap(), 0);
    assert_candidate_contains(&backend, marker.clone(), &uri);
    backend.update_ast(&uri, "<?php $job->onQueue($name);");
    assert_candidate_not_contains(&backend, marker, &uri);
}

#[test]
fn direct_entry_build_skips_non_indexable_uri() {
    let backend = Backend::new_test();
    let uri = "phpantom-stub://core.php";
    let entries = backend.reference_entries_for_symbol_map(
        backend.published_file(uri).view(uri),
        &class_declaration_symbol_map("StubClass"),
    );
    assert!(entries.is_empty());
}

#[test]
fn evicting_unknown_uri_is_noop() {
    let mut index = ReferenceIndexInner::default();
    let key = ReferenceIndexKey::class("Foo");
    let uri: Arc<str> = Arc::from("file:///project/src/Foo.php");
    index
        .by_key
        .entry(key.clone())
        .or_default()
        .insert(Arc::clone(&uri), 0);
    index.uri_keys.insert(uri, vec![key.clone()]);

    evict_reference_index_uri_locked(&mut index, "file:///project/src/Other.php");
    assert!(index.by_key.contains_key(&key));
}

#[test]
fn a_constants_own_declaration_is_not_one_of_its_references() {
    let backend = Backend::new_test();
    let uri = "file:///project/src/constants.php";
    backend.update_ast(uri, "<?php\nconst FOO = 1;\necho FOO;\n");
    backend
        .workspace_index
        .indexed
        .store(true, Ordering::Release);

    assert_eq!(
        reference_count(&backend, ReferenceIndexKey::Constant("FOO".to_string())),
        1,
        "only the `echo FOO` use is a reference; the `const FOO` declaration is not"
    );
}

#[test]
fn a_define_declaration_is_not_one_of_its_references() {
    let backend = Backend::new_test();
    let uri = "file:///project/src/constants.php";
    backend.update_ast(uri, "<?php\ndefine('FOO', 1);\necho FOO;\n");
    backend
        .workspace_index
        .indexed
        .store(true, Ordering::Release);

    assert_eq!(
        reference_count(&backend, ReferenceIndexKey::Constant("FOO".to_string())),
        1
    );
}

#[test]
fn an_unqualified_call_credits_the_global_function_it_can_fall_back_to() {
    let backend = Backend::new_test();
    let uri = "file:///project/src/Service.php";
    backend.update_ast(
        uri,
        "<?php\nnamespace App;\nfunction run(): void {\n    helper();\n    helper();\n}\n",
    );
    backend
        .workspace_index
        .indexed
        .store(true, Ordering::Release);

    // PHP calls `App\helper` when it exists and the global `helper`
    // otherwise, so both spellings are credited.
    assert_eq!(
        reference_count(&backend, ReferenceIndexKey::function("App\\helper")),
        2
    );
    assert_eq!(
        reference_count(&backend, ReferenceIndexKey::function("helper")),
        2
    );
}

#[test]
fn an_imported_call_credits_only_the_function_it_imports() {
    let backend = Backend::new_test();
    let uri = "file:///project/src/Service.php";
    backend.update_ast(
        uri,
        "<?php\nnamespace App;\nuse function Support\\helper;\nfunction run(): void {\n    helper();\n}\n",
    );
    backend
        .workspace_index
        .indexed
        .store(true, Ordering::Release);

    // The `use function` import names it too, so both spans count.
    assert_eq!(
        reference_count(&backend, ReferenceIndexKey::function("Support\\helper")),
        2
    );
    assert_eq!(
        reference_count(&backend, ReferenceIndexKey::function("helper")),
        0,
        "an import resolves outright, so a global `helper` is not a fallback target"
    );
}

#[test]
fn function_keys_ignore_the_case_the_call_is_spelled_with() {
    let backend = Backend::new_test();
    let uri = "file:///project/src/Service.php";
    backend.update_ast(uri, "<?php\nfunction helper(): void {}\nHELPER();\n");
    backend
        .workspace_index
        .indexed
        .store(true, Ordering::Release);

    assert_eq!(
        reference_count(&backend, ReferenceIndexKey::function("helper")),
        1
    );
}

#[test]
fn class_keys_ignore_the_case_the_reference_is_spelled_with() {
    let backend = Backend::new_test();
    let uri = "file:///project/src/Widget.php";
    backend.update_ast(
        uri,
        "<?php\nnamespace App;\nclass Widget {}\n$a = new WIDGET();\n$b = new widget();\n",
    );
    backend
        .workspace_index
        .indexed
        .store(true, Ordering::Release);

    assert_eq!(
        reference_count(&backend, ReferenceIndexKey::class("App\\Widget")),
        2
    );
    assert_candidate_contains(&backend, ReferenceIndexKey::class("App\\WIDGET"), uri);
}

/// How many references the whole index credits to `key`.
fn reference_count(backend: &Backend, key: ReferenceIndexKey) -> u32 {
    backend
        .reference_index
        .read()
        .get(&key)
        .map(|entries| entries.values().copied().sum())
        .unwrap_or(0)
}

fn assert_candidate_contains(backend: &Backend, key: ReferenceIndexKey, uri: &str) {
    let candidates = backend
        .reference_candidate_uris_for_keys(&[key])
        .expect("workspace should be marked indexed");
    assert!(
        candidates.contains(uri),
        "expected candidates to contain {uri}, got {candidates:?}"
    );
}

fn assert_candidate_not_contains(backend: &Backend, key: ReferenceIndexKey, uri: &str) {
    let candidates = backend
        .reference_candidate_uris_for_keys(&[key])
        .expect("workspace should be marked indexed");
    assert!(
        !candidates.contains(uri),
        "expected candidates not to contain {uri}, got {candidates:?}"
    );
}

fn class_declaration_symbol_map(name: &str) -> Arc<SymbolMap> {
    Arc::new(SymbolMap {
        spans: vec![SymbolSpan {
            start: 0,
            end: name.len() as u32,
            kind: SymbolKind::ClassDeclaration {
                name: crate::atom::atom(name),
            },
        }],
        ..SymbolMap::default()
    })
}

#[cfg(feature = "laravel")]
fn string_key_map(kind: StringKeyKind, key: &str) -> Arc<SymbolMap> {
    Arc::new(SymbolMap {
        spans: vec![SymbolSpan {
            start: 0,
            end: key.len() as u32,
            kind: SymbolKind::StringKey {
                kind,
                key: key.to_string(),
                is_write: false,
                is_optional: false,
            },
        }],
        ..SymbolMap::default()
    })
}

/// A file parsed while it was library code gets its reference entries
/// once an include entry added later turns it into project code, and
/// loses them again when the entry is removed.
#[test]
fn an_include_entry_added_later_indexes_a_parsed_vendor_file() {
    let dir = tempfile::tempdir().expect("temp dir");
    let vendor = dir.path().join("vendor");
    std::fs::create_dir_all(vendor.join("acme/lib")).expect("package dir");

    let backend = Backend::new_test();
    *backend.workspace.workspace_root.write() = Some(dir.path().to_path_buf());
    backend.add_vendor_dir(&vendor);
    backend
        .workspace_index
        .indexed
        .store(true, Ordering::Release);

    let uri = crate::util::path_to_uri(&vendor.join("acme/lib/Package.php"));
    backend.update_ast(&uri, "<?php\nclass Package {}\n");
    assert_candidate_not_contains(&backend, ReferenceIndexKey::class("Package"), &uri);

    let previous = backend.discovery_inputs();
    backend.set_config(toml::from_str("[indexing]\ninclude = [\"vendor/acme/lib\"]\n").unwrap());
    backend.reconcile_index_for_input_change(&previous);

    assert_candidate_contains(&backend, ReferenceIndexKey::class("Package"), &uri);

    let previous = backend.discovery_inputs();
    backend.set_config(crate::config::Config::default());
    backend.reconcile_index_for_input_change(&previous);

    assert_candidate_not_contains(&backend, ReferenceIndexKey::class("Package"), &uri);
}
