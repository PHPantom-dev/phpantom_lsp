//! Magento configuration mistakes Magento accepts and then misbehaves on: a
//! non-cacheable block in a `default.xml` layout, a GraphQL resolver that
//! implements no resolver interface, and a `module.xml` whose module name
//! differs from the one its `registration.php` registers.

use crate::common::{initialize_with_options, message_text, open_document};
use crate::navigation_helpers::{position_in, uri_for};
use phpantom_lsp::Backend;
use tower_lsp_server::gen_lsp_types::*;

const COMPOSER: &str = r#"{
    "require": { "magento/framework": "*" },
    "autoload": { "psr-4": {
        "Acme\\Shop\\": "app/code/Acme/Shop/",
        "Magento\\Framework\\": "lib/Magento/Framework/"
    } }
}"#;

const DEFAULT_LAYOUT_PATH: &str = "app/code/Acme/Shop/view/frontend/layout/default.xml";
const ADMIN_DEFAULT_LAYOUT_PATH: &str = "app/code/Acme/Shop/view/adminhtml/layout/default.xml";
const PAGE_LAYOUT_PATH: &str = "app/code/Acme/Shop/view/frontend/layout/acme_cart_index.xml";

const LAYOUT: &str = r#"<?xml version="1.0"?>
<page>
    <body>
        <referenceContainer name="header.panel">
            <block class="Acme\Shop\Block\MiniCart" name="acme.minicart" cacheable="false"/>
            <block class="Acme\Shop\Block\MiniCart" name="acme.links"/>
        </referenceContainer>
    </body>
</page>
"#;

const SCHEMA_PATH: &str = "app/code/Acme/Shop/etc/schema.graphqls";

const SCHEMA: &str = r#"type Query {
    acmeCart(id: Int): Cart @resolver(class: "Acme\\Shop\\Model\\Resolver\\Cart")
    acmeCarts: [Cart] @resolver(class: "Acme\\Shop\\Model\\Resolver\\Carts")
    acmeNotes: [Note] @resolver(class: "Acme\\Shop\\Model\\Resolver\\Notes")
    acmeItems: [Item] @resolver(class: "Acme\\Shop\\Model\\Resolver\\Items")
    acmeMissing: Cart @resolver(class: "Acme\\Shop\\Model\\Resolver\\Missing")
}
union Item @typeResolver(class: "Acme\\Shop\\Model\\Resolver\\Items") = A | B
"#;

const MODULE_XML_PATH: &str = "app/code/Acme/Shop/etc/module.xml";

const MODULE_XML: &str = r#"<?xml version="1.0"?>
<config>
    <module name="Acme_Shop">
        <sequence>
            <module name="Magento_Checkout"/>
        </sequence>
    </module>
</config>
"#;

const RESOLVER_DIR: &str = "lib/Magento/Framework/GraphQl/Query";

const FILES: &[(&str, &str)] = &[
    (
        "app/code/Acme/Shop/registration.php",
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::MODULE, 'Acme_Shop', __DIR__);\n",
    ),
    (MODULE_XML_PATH, MODULE_XML),
    (SCHEMA_PATH, SCHEMA),
    (
        "app/code/Acme/Shop/Model/Resolver/Cart.php",
        "<?php\nnamespace Acme\\Shop\\Model\\Resolver;\nuse Magento\\Framework\\GraphQl\\Query\\ResolverInterface;\nclass Cart implements ResolverInterface {}\n",
    ),
    (
        "app/code/Acme/Shop/Model/Resolver/Carts.php",
        "<?php\nnamespace Acme\\Shop\\Model\\Resolver;\nuse Magento\\Framework\\GraphQl\\Query\\Resolver\\BatchResolverInterface;\nclass Carts implements BatchResolverInterface {}\n",
    ),
    (
        "app/code/Acme/Shop/Model/Resolver/Notes.php",
        "<?php\nnamespace Acme\\Shop\\Model\\Resolver;\nclass Notes {}\n",
    ),
    (
        "app/code/Acme/Shop/Model/Resolver/Items.php",
        "<?php\nnamespace Acme\\Shop\\Model\\Resolver;\nuse Magento\\Framework\\GraphQl\\Query\\Resolver\\TypeResolverInterface;\nclass Items implements TypeResolverInterface {}\n",
    ),
    (
        "lib/Magento/Framework/GraphQl/Query/ResolverInterface.php",
        "<?php\nnamespace Magento\\Framework\\GraphQl\\Query;\ninterface ResolverInterface {}\n",
    ),
    (
        "lib/Magento/Framework/GraphQl/Query/Resolver/BatchResolverInterface.php",
        "<?php\nnamespace Magento\\Framework\\GraphQl\\Query\\Resolver;\ninterface BatchResolverInterface {}\n",
    ),
    (
        "lib/Magento/Framework/GraphQl/Query/Resolver/TypeResolverInterface.php",
        "<?php\nnamespace Magento\\Framework\\GraphQl\\Query\\Resolver;\ninterface TypeResolverInterface {}\n",
    ),
    (DEFAULT_LAYOUT_PATH, LAYOUT),
    (ADMIN_DEFAULT_LAYOUT_PATH, LAYOUT),
    (PAGE_LAYOUT_PATH, LAYOUT),
];

async fn store() -> (Backend, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("composer.json"), COMPOSER).unwrap();
    for (path, source) in FILES {
        let full = dir.path().join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, source).unwrap();
    }
    assert!(dir.path().join(RESOLVER_DIR).is_dir());
    let backend = Backend::new_test();
    initialize_with_options(&backend, dir.path(), None).await;
    (backend, dir)
}

/// The diagnostics of `code` the file at `path`, holding `content`, gets,
/// by line.
async fn found(
    backend: &Backend,
    dir: &tempfile::TempDir,
    path: &str,
    content: &str,
    code: &str,
) -> Vec<(u32, String)> {
    let uri = uri_for(dir, path);
    let language = if path.ends_with(".xml") {
        "xml"
    } else {
        "graphql"
    };
    open_document(backend, &uri, language, content).await;
    let mut out = Vec::new();
    backend.collect_resource_diagnostics(uri.as_str(), content, &mut out);
    out.iter()
        .filter(|d| matches!(&d.code, Some(Code::String(found)) if found == code))
        .map(|d| (d.range.start.line, message_text(&d.message).to_string()))
        .collect()
}

#[tokio::test]
async fn a_non_cacheable_block_in_a_storefront_default_layout_is_reported() {
    let (backend, dir) = store().await;
    let code = "magento_uncacheable_default_layout";
    assert_eq!(
        found(&backend, &dir, DEFAULT_LAYOUT_PATH, LAYOUT, code).await,
        vec![(
            position_in(LAYOUT, "cacheable", 0).line,
            "A non-cacheable block in default.xml turns the full page cache off for every page"
                .to_string()
        )]
    );
    // The admin has no full page cache, and a page's own handle turns it off
    // for that page alone.
    assert_eq!(
        found(&backend, &dir, ADMIN_DEFAULT_LAYOUT_PATH, LAYOUT, code).await,
        vec![]
    );
    assert_eq!(
        found(&backend, &dir, PAGE_LAYOUT_PATH, LAYOUT, code).await,
        vec![]
    );
}

#[tokio::test]
async fn a_resolver_that_implements_no_resolver_interface_is_reported() {
    let (backend, dir) = store().await;
    // A class that is not there is reported as one; a type resolver is a
    // different directive's.
    assert_eq!(
        found(&backend, &dir, SCHEMA_PATH, SCHEMA, "invalid_magento_resolver").await,
        vec![
            (
                position_in(SCHEMA, "Notes", 0).line,
                "Acme\\Shop\\Model\\Resolver\\Notes cannot function as a GraphQL resolver: it implements no resolver interface".to_string()
            ),
            (
                position_in(SCHEMA, "acmeItems", 0).line,
                "Acme\\Shop\\Model\\Resolver\\Items cannot function as a GraphQL resolver: it implements no resolver interface".to_string()
            ),
        ]
    );
}

#[tokio::test]
async fn a_module_xml_naming_another_module_than_its_registration_is_reported() {
    let (backend, dir) = store().await;
    let code = "invalid_magento_module_name";
    assert_eq!(
        found(&backend, &dir, MODULE_XML_PATH, MODULE_XML, code).await,
        vec![]
    );
    let misnamed = MODULE_XML.replace("\"Acme_Shop\"", "\"Acme_Store\"");
    assert_eq!(
        found(&backend, &dir, MODULE_XML_PATH, &misnamed, code).await,
        vec![(
            position_in(&misnamed, "Acme_Store", 0).line,
            "The module is registered as 'Acme_Shop' in registration.php, so Magento cannot find the folder of 'Acme_Store'".to_string()
        )]
    );
}
