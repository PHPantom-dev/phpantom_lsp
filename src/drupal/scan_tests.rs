use super::*;

/// Compile filters rooted at the test workspace.
fn test_filters(
    root: &Path,
    exclude: &[&str],
    extensions: &[&str],
) -> std::sync::Arc<IndexFilters> {
    std::sync::Arc::new(IndexFilters::compile(
        Some(root),
        &exclude.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
        &extensions.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
    ))
}

// ── is_drupal_php_file ──────────────────────────────────────────

#[test]
fn drupal_php_file_accepts_php() {
    assert!(is_drupal_php_file(Path::new("module.php")));
}

#[test]
fn drupal_php_file_accepts_module() {
    assert!(is_drupal_php_file(Path::new("mymodule.module")));
}

#[test]
fn drupal_php_file_accepts_install() {
    assert!(is_drupal_php_file(Path::new("mymodule.install")));
}

#[test]
fn drupal_php_file_accepts_theme() {
    assert!(is_drupal_php_file(Path::new("mytheme.theme")));
}

#[test]
fn drupal_php_file_accepts_profile() {
    assert!(is_drupal_php_file(Path::new("myprofile.profile")));
}

#[test]
fn drupal_php_file_accepts_inc() {
    assert!(is_drupal_php_file(Path::new("helpers.inc")));
}

#[test]
fn drupal_php_file_accepts_engine() {
    assert!(is_drupal_php_file(Path::new("phptemplate.engine")));
}

#[test]
fn drupal_php_file_rejects_txt() {
    assert!(!is_drupal_php_file(Path::new("README.txt")));
}

#[test]
fn drupal_php_file_rejects_yml() {
    assert!(!is_drupal_php_file(Path::new("mymodule.info.yml")));
}

#[test]
fn drupal_php_file_rejects_no_extension() {
    assert!(!is_drupal_php_file(Path::new("Makefile")));
}

// ── scan_drupal_directories ─────────────────────────────────────

#[test]
fn scan_drupal_directories_finds_php_and_module_files() {
    let dir = tempfile::tempdir().unwrap();
    let web_root = dir.path();

    // core/lib/Drupal/Core/Entity
    let entity_dir = web_root.join("core/lib/Drupal/Core/Entity");
    std::fs::create_dir_all(&entity_dir).unwrap();
    std::fs::write(
        entity_dir.join("EntityInterface.php"),
        "<?php\nnamespace Drupal\\Core\\Entity;\ninterface EntityInterface {}",
    )
    .unwrap();

    // modules/contrib/token
    let token_dir = web_root.join("modules/contrib/token/src");
    std::fs::create_dir_all(&token_dir).unwrap();
    std::fs::write(
        token_dir.join("TokenService.php"),
        "<?php\nnamespace Drupal\\token;\nclass TokenService {}",
    )
    .unwrap();

    // A .module file in modules/custom
    let custom_dir = web_root.join("modules/custom/mymod");
    std::fs::create_dir_all(&custom_dir).unwrap();
    std::fs::write(
        custom_dir.join("mymod.module"),
        "<?php\nfunction mymod_help() {}",
    )
    .unwrap();

    let (result, _) = scan_drupal_directories(web_root, &IndexFilters::empty(), None);
    assert!(
        result
            .classmap
            .contains_key("Drupal\\Core\\Entity\\EntityInterface"),
        "should index core PHP files; keys: {:?}",
        result.classmap.keys().collect::<Vec<_>>()
    );
    assert!(
        result.classmap.contains_key("Drupal\\token\\TokenService"),
        "should index contrib module PHP files; keys: {:?}",
        result.classmap.keys().collect::<Vec<_>>()
    );
    assert!(
        result.function_index.contains_key("mymod_help"),
        "should index .module files; functions: {:?}",
        result.function_index.keys().collect::<Vec<_>>()
    );
}

/// Extensions outside `contrib` and `custom`: grouped by vendor, directly
/// under `modules/`, and inside an install profile.
#[test]
fn scan_drupal_directories_finds_extensions_outside_contrib_and_custom() {
    let dir = tempfile::tempdir().unwrap();
    let web_root = dir.path();
    for (path, content) in [
        (
            "modules/acme/acme_shop/src/Cart.php",
            "<?php\nnamespace Drupal\\acme_shop;\nclass Cart {}",
        ),
        (
            "modules/acme/acme_shop/acme_shop.module",
            "<?php\nfunction acme_shop_help() {}",
        ),
        (
            "modules/acme/acme_shop/acme_shop.services.yml",
            "services: {}\n",
        ),
        (
            "modules/acme/acme_shop/src/AcmeShopServiceProvider.php",
            "<?php\nnamespace Drupal\\acme_shop;\nclass AcmeShopServiceProvider {}",
        ),
        (
            "modules/example/src/Greeter.php",
            "<?php\nnamespace Drupal\\example;\nclass Greeter {}",
        ),
        (
            "themes/acme/acme_theme/src/ThemeHelper.php",
            "<?php\nnamespace Drupal\\acme_theme;\nclass ThemeHelper {}",
        ),
        (
            "profiles/acme_profile/modules/acme_base/src/Base.php",
            "<?php\nnamespace Drupal\\acme_base;\nclass Base {}",
        ),
        (
            "profiles/acme_profile/modules/acme_base/acme_base.services.yml",
            "services: {}\n",
        ),
    ] {
        let full = web_root.join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, content).unwrap();
    }

    let (result, files) = scan_drupal_directories(web_root, &IndexFilters::empty(), None);
    for class in [
        "Drupal\\acme_shop\\Cart",
        "Drupal\\example\\Greeter",
        "Drupal\\acme_theme\\ThemeHelper",
        "Drupal\\acme_base\\Base",
    ] {
        assert!(
            result.classmap.contains_key(class),
            "{class}; keys: {:?}",
            result.classmap.keys().collect::<Vec<_>>()
        );
    }
    assert!(result.function_index.contains_key("acme_shop_help"));
    for services in [
        "modules/acme/acme_shop/acme_shop.services.yml",
        "profiles/acme_profile/modules/acme_base/acme_base.services.yml",
    ] {
        assert!(
            files.declarations.contains(&web_root.join(services)),
            "{services}: {:?}",
            files.declarations
        );
    }
    assert!(
        files
            .declarations
            .contains(&web_root.join("modules/acme/acme_shop/acme_shop.module")),
        "the module file documents or implements hooks"
    );
    assert_eq!(
        files.service_providers,
        vec![web_root.join("modules/acme/acme_shop/src/AcmeShopServiceProvider.php")]
    );
}

#[test]
fn scan_drupal_directories_indexes_test_dirs_by_default() {
    let dir = tempfile::tempdir().unwrap();
    let web_root = dir.path();

    // Module tests extend base classes living under core/tests/, so
    // test directories must be indexed for those tests to resolve.
    let base_dir = web_root.join("core/tests/Drupal/Tests");
    std::fs::create_dir_all(&base_dir).unwrap();
    std::fs::write(
        base_dir.join("UnitTestCase.php"),
        "<?php\nnamespace Drupal\\Tests;\nclass UnitTestCase {}",
    )
    .unwrap();

    let test_dir = web_root.join("modules/contrib/token/tests/src");
    std::fs::create_dir_all(&test_dir).unwrap();
    std::fs::write(
        test_dir.join("TokenTest.php"),
        "<?php\nnamespace Drupal\\Tests\\token;\nclass TokenTest {}",
    )
    .unwrap();

    let (result, _) = scan_drupal_directories(web_root, &IndexFilters::empty(), None);
    assert!(
        result.classmap.contains_key("Drupal\\Tests\\UnitTestCase"),
        "core test base classes must be indexed"
    );
    assert!(
        result
            .classmap
            .contains_key("Drupal\\Tests\\token\\TokenTest"),
        "module tests are indexed by default"
    );

    // Projects that want the old behaviour opt in via the exclude list.
    let filters = test_filters(dir.path(), &["tests/", "Tests/"], &[]);
    let (result, _) = scan_drupal_directories(web_root, &filters, None);
    assert!(
        !result
            .classmap
            .contains_key("Drupal\\Tests\\token\\TokenTest"),
        "exclude patterns trim test directories on demand"
    );
    assert!(
        !result.classmap.contains_key("Drupal\\Tests\\UnitTestCase"),
        "exclude patterns apply to core tests too"
    );
}

#[test]
fn scan_drupal_directories_skips_nonexistent_dirs() {
    let dir = tempfile::tempdir().unwrap();
    // Empty web root — none of the expected subdirectories exist
    let (result, _) = scan_drupal_directories(dir.path(), &IndexFilters::empty(), None);
    assert!(result.classmap.is_empty());
    assert!(result.function_index.is_empty());
    assert!(result.constant_index.is_empty());
}

#[test]
fn scan_drupal_directories_ignores_non_php_files() {
    let dir = tempfile::tempdir().unwrap();
    let web_root = dir.path();

    let core_dir = web_root.join("core");
    std::fs::create_dir_all(&core_dir).unwrap();
    std::fs::write(core_dir.join("core.services.yml"), "services: {}").unwrap();
    std::fs::write(core_dir.join("README.txt"), "Drupal core").unwrap();
    std::fs::write(
        core_dir.join("install.php"),
        "<?php\nfunction install_begin() {}",
    )
    .unwrap();

    let (result, _) = scan_drupal_directories(web_root, &IndexFilters::empty(), None);
    // Only the .php file should be indexed
    assert!(
        result.function_index.contains_key("install_begin"),
        "should index .php files"
    );
    assert_eq!(
        result.classmap.len() + result.function_index.len() + result.constant_index.len(),
        1,
        "should not index .yml or .txt files"
    );
}

#[test]
fn drupal_scan_honors_exclude_globs() {
    let dir = tempfile::tempdir().unwrap();
    let web_root = dir.path();
    let custom = web_root.join("modules").join("custom").join("mymod");
    let fixtures = custom.join("fixtures");
    std::fs::create_dir_all(&fixtures).unwrap();
    std::fs::write(custom.join("Mymod.php"), "<?php\nclass Mymod {}").unwrap();
    std::fs::write(
        fixtures.join("FixtureClass.php"),
        "<?php\nclass FixtureClass {}",
    )
    .unwrap();

    let filters = test_filters(dir.path(), &["fixtures"], &[]);
    let (result, _) = scan_drupal_directories(web_root, &filters, None);

    assert!(result.classmap.contains_key("Mymod"));
    assert!(
        !result.classmap.contains_key("FixtureClass"),
        "exclude globs should apply to the Drupal scanner too"
    );
}

#[test]
fn scan_drupal_directories_collects_declaration_files_outside_tests() {
    let dir = tempfile::tempdir().unwrap();
    let web_root = dir.path();
    for (path, content) in [
        ("core/core.services.yml", "services: {}\n"),
        ("modules/contrib/token/token.services.yml", "services: {}\n"),
        ("modules/contrib/token/token.info.yml", "name: Token\n"),
        ("sites/default/services.yml", "parameters: {}\n"),
        (
            "core/modules/system/tests/modules/fixture/fixture.services.yml",
            "services: {}\n",
        ),
    ] {
        let full = web_root.join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, content).unwrap();
    }

    let (_, files) = scan_drupal_directories(web_root, &IndexFilters::empty(), None);
    let mut files = files.declarations;
    files.sort();
    assert_eq!(
        files,
        vec![
            web_root.join("core/core.services.yml"),
            web_root.join("modules/contrib/token/token.info.yml"),
            web_root.join("modules/contrib/token/token.services.yml"),
            web_root.join("sites/default/services.yml"),
        ]
    );
}

/// Core's and contributed extensions' field storage files are read for
/// their fields; the other default configuration files are only listed.
#[test]
fn scan_drupal_directories_reads_field_storage_files_of_extensions() {
    let dir = tempfile::tempdir().unwrap();
    let web_root = dir.path();
    for path in [
        "core/profiles/standard/config/install/field.storage.user.user_picture.yml",
        "core/profiles/standard/config/install/user.settings.yml",
        "core/recipes/article_tags/config/field.storage.node.field_tags.yml",
        "core/modules/node/tests/modules/node_test/config/install/field.storage.node.field_test.yml",
    ] {
        let full = web_root.join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, "id: example\n").unwrap();
    }

    let (_, files) = scan_drupal_directories(web_root, &IndexFilters::empty(), None);
    assert_eq!(
        files.declarations,
        vec![
            web_root
                .join("core/profiles/standard/config/install/field.storage.user.user_picture.yml")
        ]
    );
    assert_eq!(files.default_config.len(), 2);
}

#[test]
fn scan_drupal_directories_records_templates_outside_tests() {
    let dir = tempfile::tempdir().unwrap();
    let web_root = dir.path();
    for path in [
        "core/modules/system/templates/item-list.html.twig",
        "themes/contrib/olivo/templates/content/node.html.twig",
        "core/modules/system/tests/themes/fixture/templates/item-list.html.twig",
        "modules/custom/acme/templates/acme.txt.twig",
    ] {
        let full = web_root.join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, "{{ x }}\n").unwrap();
    }

    let (_, files) = scan_drupal_directories(web_root, &IndexFilters::empty(), None);
    let mut templates = files.templates;
    templates.sort();
    assert_eq!(
        templates,
        vec![
            web_root.join("core/modules/system/templates/item-list.html.twig"),
            web_root.join("themes/contrib/olivo/templates/content/node.html.twig"),
        ]
    );
    assert!(files.declarations.is_empty());
}
