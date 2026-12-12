use super::*;
use crate::test_fixtures::write_file_at;

#[test]
fn inertia_config_falls_back_to_the_conventions() {
    let root = Path::new("/project");
    let pages = inertia_pages_from_config(None, root);
    assert_eq!(
        pages.roots,
        vec![
            root.join("resources/js/Pages"),
            root.join("resources/js/pages")
        ]
    );
    assert!(pages.extensions.iter().any(|e| e == "vue"));
    assert!(pages.extensions.iter().any(|e| e == "tsx"));
}

#[test]
fn inertia_config_reads_the_newest_keys_first() {
    let root = Path::new("/project");
    let config = "<?php
return [
    'pages' => [
        'paths' => [resource_path('js/Views'), base_path('modules/Pages')],
        'extensions' => ['.svelte'],
    ],
    'testing' => [
        'page_paths' => [resource_path('js/Pages')],
        'page_extensions' => ['vue'],
    ],
];
";
    let pages = inertia_pages_from_config(Some(config), root);
    assert_eq!(
        pages.roots,
        vec![root.join("resources/js/Views"), root.join("modules/Pages")]
    );
    assert_eq!(pages.extensions, vec!["svelte".to_string()]);
}

#[test]
fn inertia_config_reads_the_testing_keys_of_older_releases() {
    let root = Path::new("/project");
    let config = "<?php
return [
    'testing' => [
        'ensure_pages_exist' => true,
        'page_paths' => [realpath(resource_path('js/Screens'))],
        'page_extensions' => ['tsx'],
    ],
];
";
    let pages = inertia_pages_from_config(Some(config), root);
    assert_eq!(pages.roots, vec![root.join("resources/js/Screens")]);
    assert_eq!(pages.extensions, vec!["tsx".to_string()]);
}

#[test]
fn an_inertia_page_is_judged_against_the_page_directories() {
    let dir = tempfile::tempdir().unwrap();
    write_file_at(dir.path(), "resources/js/Pages/Users/Index.vue", "");
    let pages = inertia_pages_from_config(None, dir.path());
    assert_eq!(pages.has_page("Users/Index"), Some(true));
    assert_eq!(pages.has_page("Users/Show"), Some(false));
}

#[test]
fn an_inertia_page_name_cannot_leave_the_page_directories() {
    let dir = tempfile::tempdir().unwrap();
    write_file_at(dir.path(), "resources/js/Pages/Users/Index.vue", "");
    write_file_at(dir.path(), "resources/js/Outside.vue", "");
    let pages = inertia_pages_from_config(None, dir.path());

    for name in ["../Outside", "Users/../../Outside", "./Users/Index"] {
        assert_eq!(pages.has_page(name), Some(false), "{name}");
        assert_eq!(pages.page_file(name), None, "{name}");
        assert_eq!(pages.new_page_file(name), None, "{name}");
    }
}

#[test]
fn an_inertia_page_is_not_judged_without_a_page_directory() {
    let dir = tempfile::tempdir().unwrap();
    let pages = inertia_pages_from_config(None, dir.path());
    assert_eq!(pages.has_page("Dashboard"), None);
}

#[test]
fn page_names_and_new_pages_follow_the_existing_pages() {
    let dir = tempfile::tempdir().unwrap();
    write_file_at(dir.path(), "resources/js/Pages/Dashboard.tsx", "");
    write_file_at(dir.path(), "resources/js/Pages/Users/Index.tsx", "");
    write_file_at(dir.path(), "resources/js/Pages/Users/README.md", "");
    let pages = inertia_pages_from_config(None, dir.path());

    assert_eq!(
        pages.page_names(),
        vec!["Dashboard".to_string(), "Users/Index".to_string()]
    );
    let new_file = pages.new_page_file("Users/Show").unwrap();
    assert!(
        new_file.ends_with(Path::new("Users").join("Show.tsx")),
        "{new_file:?}"
    );
}
