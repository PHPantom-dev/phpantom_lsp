use std::path::{Path, PathBuf};

use super::project::*;
use crate::Backend;
use crate::composer::ComposerPackage;
use crate::test_fixtures::write_file;

fn package(json: &str) -> ComposerPackage {
    json.parse::<ComposerPackage>().unwrap()
}

fn module_registration(name: &str) -> String {
    format!(
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\n\nComponentRegistrar::register(ComponentRegistrar::MODULE, '{name}', __DIR__);\n"
    )
}

fn theme_registration(name: &str) -> String {
    format!(
        "<?php\n\\Magento\\Framework\\Component\\ComponentRegistrar::register(\n    \\Magento\\Framework\\Component\\ComponentRegistrar::THEME,\n    \"{name}\",\n    __DIR__\n);\n"
    )
}

fn theme_xml(parent: &str) -> String {
    format!(
        "<?xml version=\"1.0\"?>\n<theme>\n    <title>Child</title>\n    <parent>{parent}</parent>\n</theme>\n"
    )
}

/// A store: a module and a theme under `app/`, and a module and the theme
/// the store's extends installed in `vendor/`, which Composer's autoload
/// files list.
fn store() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write_file(&root.join("bin/magento"), "#!/usr/bin/env php\n");
    write_file(&root.join("app/etc/di.xml"), "<config/>\n");
    write_file(
        &root.join("app/code/Acme/Shop/registration.php"),
        &module_registration("Acme_Shop"),
    );
    write_file(
        &root.join("app/code/Acme/Shop/etc/module.xml"),
        "<config/>\n",
    );
    write_file(
        &root.join("app/design/frontend/Acme/luma_child/registration.php"),
        &theme_registration("frontend/Acme/luma_child"),
    );
    write_file(
        &root.join("app/design/frontend/Acme/luma_child/theme.xml"),
        &theme_xml("Magento/luma"),
    );
    write_file(
        &root.join("vendor/magento/module-catalog/registration.php"),
        &module_registration("Magento_Catalog"),
    );
    write_file(
        &root.join("vendor/magento/theme-frontend-luma/registration.php"),
        &theme_registration("frontend/Magento/luma"),
    );
    write_file(
        &root.join("vendor/magento/theme-frontend-luma/theme.xml"),
        &theme_xml("Magento/blank"),
    );
    write_file(
        &root.join("vendor/magento/framework/registration.php"),
        "<?php\nComponentRegistrar::register(ComponentRegistrar::LIBRARY, 'magento/framework', __DIR__);\n",
    );
    write_file(
        &root.join("vendor/composer/autoload_files.php"),
        "<?php\n\n$vendorDir = dirname(__DIR__);\n$baseDir = dirname($vendorDir);\n\nreturn array(\n    'a' => $vendorDir . '/magento/module-catalog/registration.php',\n    'b' => $vendorDir . '/magento/theme-frontend-luma/registration.php',\n    'c' => $vendorDir . '/magento/framework/registration.php',\n    'd' => $baseDir . '/app/etc/NonComposerComponentRegistration.php',\n);\n",
    );
    dir
}

fn canonical(path: &Path) -> PathBuf {
    dunce::canonicalize(path).unwrap()
}

#[test]
fn a_project_requiring_magento_or_mage_os_is_magento() {
    for name in [
        "magento/framework",
        "magento/product-community-edition",
        "magento/product-enterprise-edition",
        "mage-os/product-community-edition",
    ] {
        let json = format!(r#"{{"require": {{"{name}": "*"}}}}"#);
        assert!(is_magento_package(&package(&json)), "{name}");
    }
    assert!(is_magento_package(&package(
        r#"{"require-dev": {"magento/framework": "*"}}"#
    )));
    assert!(!is_magento_package(&package(
        r#"{"require": {"magento/magento-composer-installer": "*", "laminas/laminas-db": "*"}}"#
    )));
}

#[test]
fn a_store_or_a_module_on_its_own_is_magento_on_disk() {
    let store = store();
    assert!(is_magento_root_on_disk(store.path()));

    let module = tempfile::tempdir().unwrap();
    write_file(
        &module.path().join("registration.php"),
        &module_registration("Acme_Shop"),
    );
    assert!(!is_magento_root_on_disk(module.path()));
    write_file(&module.path().join("etc/module.xml"), "<config/>\n");
    assert!(is_magento_root_on_disk(module.path()));

    // `bin/magento` alone is some other tool's.
    let other = tempfile::tempdir().unwrap();
    write_file(&other.path().join("bin/magento"), "");
    assert!(!is_magento_root_on_disk(other.path()));
}

#[test]
fn registrations_name_modules_and_themes_only() {
    assert_eq!(
        registrations(&module_registration("Acme_Shop")),
        vec![(ComponentKind::Module, "Acme_Shop".to_string())]
    );
    assert_eq!(
        registrations(&theme_registration("frontend/Acme/luma_child")),
        vec![(ComponentKind::Theme, "frontend/Acme/luma_child".to_string())]
    );
    assert!(
        registrations(
            "<?php\nComponentRegistrar::register(ComponentRegistrar::LANGUAGE, 'acme_de_de', __DIR__);\n"
        )
        .is_empty()
    );
}

#[test]
fn the_components_of_a_store_are_read_from_app_and_vendor() {
    let store = store();
    let root = store.path();
    let components = MagentoComponents::discover(root, "vendor", None);

    let modules: Vec<&str> = components
        .modules()
        .iter()
        .map(|module| module.name.as_str())
        .collect();
    assert_eq!(modules, ["Acme_Shop", "Magento_Catalog"]);
    assert_eq!(
        components.module("Acme_Shop").map(|module| &module.dir),
        Some(&canonical(&root.join("app/code/Acme/Shop")))
    );

    let chain: Vec<&str> = components
        .theme_chain("frontend/Acme/luma_child")
        .iter()
        .map(|theme| theme.name.as_str())
        .collect();
    // `Magento/blank` is not installed, so the chain stops before it.
    assert_eq!(chain, ["frontend/Acme/luma_child", "frontend/Magento/luma"]);
    assert_eq!(
        components
            .theme("frontend/Magento/luma")
            .and_then(|theme| theme.parent.as_deref()),
        Some("frontend/Magento/blank")
    );
}

/// Before `composer install`, the root package's own autoload files are
/// where its modules register, as in a package holding several modules.
#[test]
fn the_root_packages_autoload_files_register_its_modules() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write_file(
        &root.join("src/module-core/registration.php"),
        &module_registration("Acme_Core"),
    );
    let package = package(
        r#"{"require": {"magento/framework": "*"}, "autoload": {"files": ["src/module-core/registration.php"]}}"#,
    );
    let components = MagentoComponents::discover(root, "vendor", Some(&package));
    assert!(components.module("Acme_Core").is_some());
}

#[test]
fn a_theme_whose_parents_loop_ends_its_chain() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for (name, parent) in [("a", "Acme/b"), ("b", "Acme/a")] {
        let theme = root.join("app/design/frontend/Acme").join(name);
        write_file(
            &theme.join("registration.php"),
            &theme_registration(&format!("frontend/Acme/{name}")),
        );
        write_file(&theme.join("theme.xml"), &theme_xml(parent));
    }
    let components = MagentoComponents::discover(root, "vendor", None);
    assert_eq!(components.theme_chain("frontend/Acme/a").len(), 2);
}

#[test]
fn a_file_belongs_to_the_area_its_folders_name() {
    let store = store();
    let root = canonical(store.path());
    let components = MagentoComponents::discover(&root, "vendor", None);
    let module = root.join("app/code/Acme/Shop");
    let area = |path: PathBuf| components.area_of(&path);

    assert_eq!(area(module.join("etc/di.xml")), None);
    assert_eq!(
        area(module.join("etc/frontend/di.xml")),
        Some(Area::Frontend)
    );
    assert_eq!(
        area(module.join("etc/adminhtml/routes.xml")),
        Some(Area::Adminhtml)
    );
    assert_eq!(
        area(module.join("view/base/templates/x.phtml")),
        Some(Area::Base)
    );
    assert_eq!(
        area(module.join("view/frontend/layout/default.xml")),
        Some(Area::Frontend)
    );
    // A folder named like an area deeper in the module is not one.
    assert_eq!(area(module.join("Model/frontend/Cart.php")), None);
    assert_eq!(
        area(root.join("app/design/frontend/Acme/luma_child/Acme_Shop/templates/cart.phtml")),
        Some(Area::Frontend)
    );
    assert_eq!(area(root.join("pub/index.php")), None);

    assert_eq!(
        components
            .module_at(&module.join("view/frontend/templates/cart.phtml"))
            .map(|module| module.name.as_str()),
        Some("Acme_Shop")
    );
}

#[test]
fn templates_are_the_phtml_files_of_a_modules_or_themes_templates_folder() {
    let store = store();
    let root = canonical(store.path());
    let components = MagentoComponents::discover(&root, "vendor", None);
    let module = root.join("app/code/Acme/Shop");
    let theme = root.join("app/design/frontend/Acme/luma_child");
    let is_template = |path: PathBuf| components.is_template(&path);

    assert!(is_template(
        module.join("view/frontend/templates/cart.phtml")
    ));
    assert!(is_template(
        module.join("view/adminhtml/templates/order/view.phtml")
    ));
    assert!(is_template(theme.join("Acme_Shop/templates/cart.phtml")));

    assert!(!is_template(
        module.join("view/frontend/templates/cart.html")
    ));
    assert!(!is_template(
        module.join("view/custom/templates/cart.phtml")
    ));
    assert!(!is_template(module.join("templates/cart.phtml")));
    assert!(!is_template(theme.join("templates/cart.phtml")));
    assert!(!is_template(theme.join("web/templates/cart.phtml")));
    assert!(!is_template(root.join("pub/cart.phtml")));
}

/// Detecting a store reads its templates as PHP and its components, and a
/// new registration is read when the watcher reports it.
#[tokio::test]
async fn a_magento_workspace_reads_templates_as_php() {
    let store = store();
    let root = store.path();
    write_file(
        &root.join("composer.json"),
        r#"{"require": {"magento/product-community-edition": "*"}}"#,
    );
    let backend = Backend::new_test();
    *backend.workspace.workspace_root.write() = Some(root.to_path_buf());
    assert!(!backend.index_filters().is_php_file(Path::new("cart.phtml")));

    let package = crate::composer::read_composer_package(root);
    backend
        .discover_workspace_symbols(root, Default::default(), package, None)
        .await;
    assert!(backend.is_magento_project());
    assert!(backend.index_filters().is_php_file(Path::new("cart.phtml")));
    assert_eq!(backend.magento_components().modules().len(), 2);

    let registration = root.join("app/code/Acme/Blog/registration.php");
    write_file(&registration, &module_registration("Acme_Blog"));
    backend.note_magento_component_changes([crate::util::path_to_uri(&registration).as_str()]);
    assert!(backend.magento_components().module("Acme_Blog").is_some());
}

#[tokio::test]
async fn other_workspaces_leave_templates_alone() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write_file(
        &root.join("composer.json"),
        r#"{"require": {"php": "^8.2"}}"#,
    );
    let backend = Backend::new_test();
    *backend.workspace.workspace_root.write() = Some(root.to_path_buf());
    let package = crate::composer::read_composer_package(root);
    backend
        .discover_workspace_symbols(root, Default::default(), package, None)
        .await;
    assert!(!backend.is_magento_project());
    assert!(!backend.index_filters().is_php_file(Path::new("cart.phtml")));
    assert!(backend.magento_components().modules().is_empty());
}

#[test]
fn a_magic_getters_data_key_is_its_name_in_snake_case() {
    use super::templates::data_key;
    assert_eq!(data_key("ViewModel"), "view_model");
    assert_eq!(data_key("Title"), "title");
    assert_eq!(data_key("Address2Line"), "address_2_line");
    assert_eq!(data_key("Item10"), "item_10");
}
