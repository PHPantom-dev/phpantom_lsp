use super::*;

fn spans(found: Vec<SymbolSpan>, content: &str) -> Vec<(&str, StringKeyKind, String)> {
    found
        .into_iter()
        .map(|span| {
            let SymbolKind::StringKey { kind, key, .. } = span.kind else {
                panic!("a string key span");
            };
            (&content[span.start as usize..span.end as usize], kind, key)
        })
        .collect()
}

#[test]
fn a_layouts_head_names_static_files() {
    let xml = r#"<page>
    <head>
        <css src="Acme_Shop::css/cart.css"/>
        <script src=" Acme_Shop::js/cart.js " defer="defer"/>
        <link src="mage/calendar.css"/>
        <remove src="Magento_Theme::css/print.css"/>
        <css src="https://fonts.example.com/font.css" src_type="url"/>
        <link src="acme/cart/style" src_type="controller"/>
        <script src="//cdn.example.com/lib.js"/>
        <css src="Acme\Shop::css/odd.css"/>
        <title>Cart</title>
    </head>
    <body>
        <remove name="acme.cart"/>
        <css src="Acme_Shop::css/body.css"/>
    </body>
</page>"#;
    use StringKeyKind::{MagentoAsset as Asset, MagentoModule as Module};
    assert_eq!(
        spans(asset_spans(xml), xml),
        vec![
            ("Acme_Shop", Module, "Acme_Shop".to_string()),
            ("css/cart.css", Asset, "Acme_Shop::css/cart.css".to_string()),
            ("Acme_Shop", Module, "Acme_Shop".to_string()),
            ("js/cart.js", Asset, "Acme_Shop::js/cart.js".to_string()),
            ("mage/calendar.css", Asset, "mage/calendar.css".to_string()),
            ("Magento_Theme", Module, "Magento_Theme".to_string()),
            (
                "css/print.css",
                Asset,
                "Magento_Theme::css/print.css".to_string()
            ),
        ]
    );
}

#[test]
fn an_email_template_names_its_file_in_its_module_and_area() {
    let xml = r#"<config>
    <template id="acme_shop_cart_reminder" label="Cart reminder" file="cart_reminder.html" type="html" module="Acme_Shop" area="frontend"/>
    <template id="acme_shop_admin" file="admin/notice.html" area="adminhtml" module="Acme_Shop"/>
    <template id="no_module" file="nowhere.html" area="frontend"/>
    <template id="odd_area" file="odd.html" module="Acme_Shop" area="somewhere"/>
</config>"#;
    assert_eq!(
        spans(email_template_spans(xml), xml),
        vec![
            (
                "cart_reminder.html",
                StringKeyKind::MagentoEmailTemplate,
                "frontend/Acme_Shop::cart_reminder.html".to_string()
            ),
            (
                "admin/notice.html",
                StringKeyKind::MagentoEmailTemplate,
                "adminhtml/Acme_Shop::admin/notice.html".to_string()
            ),
        ]
    );
    assert_eq!(
        split_email_template_key("adminhtml/Acme_Shop::admin/notice.html"),
        Some((Area::Adminhtml, "Acme_Shop", "admin/notice.html"))
    );
}

fn write(dir: &Path, path: &str) {
    let full = dir.join(path);
    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
    std::fs::write(full, "").unwrap();
}

fn components(dir: &Path) -> MagentoComponents {
    MagentoComponents {
        modules: vec![super::super::Module {
            name: "Acme_Shop".to_string(),
            dir: dir.join("module"),
        }],
        themes: vec![
            super::super::Theme {
                name: "adminhtml/Acme/backend".to_string(),
                area: Area::Adminhtml,
                dir: dir.join("admin_theme"),
                parent: None,
            },
            super::super::Theme {
                name: "frontend/Acme/luma_child".to_string(),
                area: Area::Frontend,
                dir: dir.join("theme"),
                parent: None,
            },
        ],
    }
}

#[test]
fn a_static_file_is_looked_for_in_the_themes_then_the_module_or_lib_web() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    write(dir, "module/view/frontend/web/js/cart.js");
    write(dir, "module/view/base/web/js/cart.js");
    write(dir, "module/view/frontend/web/css/cart.less");
    write(dir, "theme/Acme_Shop/web/js/cart.js");
    write(dir, "theme/web/css/styles.css");
    write(dir, "lib/web/css/styles.css");
    let components = components(dir);
    let lib_web = [dir.join("lib/web")];
    let found = |key: &str| -> Vec<String> {
        let (module, path) = split_asset_key(key);
        files_in(&asset_dirs(&components, module, &lib_web), path)
            .iter()
            .map(|file| {
                file.strip_prefix(dir)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect()
    };
    assert_eq!(
        found("Acme_Shop::js/cart.js"),
        vec![
            "theme/Acme_Shop/web/js/cart.js",
            "module/view/base/web/js/cart.js",
            "module/view/frontend/web/js/cart.js",
        ]
    );
    // A stylesheet compiled from LESS.
    assert_eq!(
        found("Acme_Shop::css/cart.css"),
        vec!["module/view/frontend/web/css/cart.less"]
    );
    assert_eq!(
        found("css/styles.css"),
        vec!["theme/web/css/styles.css", "lib/web/css/styles.css"]
    );
    assert!(found("Acme_Shop::../../registration.php").is_empty());
}

#[test]
fn an_email_template_is_looked_for_in_the_themes_of_its_area_then_the_module() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    write(dir, "module/view/frontend/email/reminder.html");
    write(dir, "module/view/adminhtml/email/notice.html");
    write(dir, "theme/Acme_Shop/email/reminder.html");
    write(dir, "admin_theme/Acme_Shop/email/reminder.html");
    let components = components(dir);
    let found = |area: Area, file: &str| -> Vec<String> {
        files_in(&email_dirs(&components, area, "Acme_Shop"), file)
            .iter()
            .map(|file| {
                file.strip_prefix(dir)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect()
    };
    assert_eq!(
        found(Area::Frontend, "reminder.html"),
        vec![
            "theme/Acme_Shop/email/reminder.html",
            "module/view/frontend/email/reminder.html",
        ]
    );
    // The adminhtml folder serves the admin area only.
    assert!(found(Area::Frontend, "notice.html").is_empty());
    assert_eq!(
        found(Area::Adminhtml, "notice.html"),
        vec!["module/view/adminhtml/email/notice.html"]
    );
}

#[test]
fn a_folder_lists_the_entries_an_element_takes() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    write(dir, "a/css/cart.css");
    write(dir, "a/css/print.less");
    write(dir, "a/css/source/_module.less");
    write(dir, "a/css/_partial.less");
    write(dir, "a/css/cart.js");
    write(dir, "b/css/cart.css");
    write(dir, "b/css/.hidden.css");
    let dirs = [dir.join("a"), dir.join("b")];
    assert_eq!(
        folder_entries(&dirs, "css/", FileFilter::Css),
        vec![
            ("cart.css".to_string(), false),
            ("print.css".to_string(), false),
            ("source".to_string(), true),
        ]
    );
    assert_eq!(
        folder_entries(&dirs, "css/c", FileFilter::Script),
        vec![("cart.js".to_string(), false)]
    );
    assert_eq!(
        folder_entries(&dirs, "C", FileFilter::Any),
        vec![("css".to_string(), true)]
    );
    assert!(folder_entries(&dirs, "../a/", FileFilter::Any).is_empty());
}
