//! Magento database tables and columns: navigation to the `db_schema.xml`
//! that declares a table or a column, Find References, completion, and
//! hover, in PHP and in the `db_schema.xml` files that name them.

use crate::common::{
    completion_response, hover_text_at, initialize_with_options, open_document, response_labels,
};
use crate::navigation_helpers::{definitions_at, position_in, references_at, uri_for};
use phpantom_lsp::Backend;
use tower_lsp_server::gen_lsp_types::*;

const COMPOSER: &str = r#"{
    "require": { "magento/framework": "*" },
    "autoload": { "psr-4": {
        "Acme\\Shop\\": "app/code/Acme/Shop/",
        "Magento\\Framework\\": "lib/Magento/Framework/"
    } }
}"#;

const SCHEMA_PATH: &str = "app/code/Acme/Shop/etc/db_schema.xml";

const SCHEMA: &str = r#"<?xml version="1.0"?>
<schema xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
    <table name="acme_cart" resource="default" engine="innodb" comment="Acme Shop Cart">
        <column xsi:type="int" name="cart_id" unsigned="true" nullable="false" identity="true" comment="Cart ID"/>
        <column xsi:type="int" name="order_id" unsigned="true" nullable="true" comment="Order ID"/>
        <constraint xsi:type="primary" referenceId="PRIMARY">
            <column name="cart_id"/>
        </constraint>
        <constraint xsi:type="foreign" referenceId="ACME_CART_ORDER_ID" table="acme_cart" column="order_id" referenceTable="sales_order" referenceColumn="entity_id" onDelete="SET NULL"/>
    </table>
</schema>
"#;

const CORE_SCHEMA_PATH: &str = "vendor/magento/module-sales/etc/db_schema.xml";

const CORE_SCHEMA: &str = r#"<?xml version="1.0"?>
<schema xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
    <table name="sales_order" resource="sales" engine="innodb" comment="Sales Flat Order">
        <column xsi:type="int" name="entity_id" unsigned="true" nullable="false" identity="true" comment="Entity ID"/>
    </table>
</schema>
"#;

const RESOURCE_PATH: &str = "app/code/Acme/Shop/Model/ResourceModel/Cart.php";

const RESOURCE: &str = r#"<?php
namespace Acme\Shop\Model\ResourceModel;

use Magento\Framework\App\ResourceConnection;
use Magento\Framework\Model\ResourceModel\Db\AbstractDb;

class Cart extends AbstractDb
{
    public function __construct(private ResourceConnection $resources) {}

    protected function _construct()
    {
        $this->_init('acme_cart', 'cart_id');
    }

    public function tables(): array
    {
        return [
            $this->getTable('sales_order'),
            $this->resources->getTableName('acme_cart'),
            $this->getTable('acme_installed_by_script'),
        ];
    }
}
"#;

const OTHER_PATH: &str = "app/code/Acme/Shop/Model/Other.php";

const OTHER: &str = r#"<?php
namespace Acme\Shop\Model;

class Other
{
    public function getTable(string $name): string { return $name; }

    public function run(): string
    {
        return $this->getTable('acme_cart');
    }
}
"#;

const FILES: &[(&str, &str)] = &[
    (
        "app/code/Acme/Shop/registration.php",
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::MODULE, 'Acme_Shop', __DIR__);\n",
    ),
    (SCHEMA_PATH, SCHEMA),
    (RESOURCE_PATH, RESOURCE),
    (OTHER_PATH, OTHER),
    (
        "lib/Magento/Framework/Model/ResourceModel/Db/AbstractDb.php",
        "<?php\nnamespace Magento\\Framework\\Model\\ResourceModel\\Db;\nabstract class AbstractDb {\n    protected function _init($mainTable, $idFieldName) {}\n    public function getTable($tableName) { return $tableName; }\n}\n",
    ),
    (
        "lib/Magento/Framework/App/ResourceConnection.php",
        "<?php\nnamespace Magento\\Framework\\App;\nclass ResourceConnection {\n    public function getTableName($modelEntity, $connectionName = 'default') { return $modelEntity; }\n}\n",
    ),
    (
        "vendor/composer/autoload_files.php",
        "<?php\n$vendorDir = dirname(__DIR__);\n$baseDir = dirname($vendorDir);\nreturn array(\n    'a1' => $vendorDir . '/magento/module-sales/registration.php',\n);\n",
    ),
    (
        "vendor/magento/module-sales/registration.php",
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\n\nComponentRegistrar::register(ComponentRegistrar::MODULE, 'Magento_Sales', __DIR__);\n",
    ),
    (CORE_SCHEMA_PATH, CORE_SCHEMA),
];

/// A store holding the module and a core module in `vendor/`, with `open`
/// open.
async fn store(open: &[(&str, &str)]) -> (Backend, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("composer.json"), COMPOSER).unwrap();
    for (path, source) in FILES {
        let full = dir.path().join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, source).unwrap();
    }
    let backend = Backend::new_test();
    initialize_with_options(&backend, dir.path(), None).await;
    for (path, source) in open {
        let language = if path.ends_with(".xml") { "xml" } else { "php" };
        open_document(&backend, &uri_for(&dir, path), language, source).await;
    }
    (backend, dir)
}

/// The file `uri` is, relative to the store, with `/` separators.
fn relative(dir: &tempfile::TempDir, uri: &Uri) -> String {
    let root = dunce::canonicalize(dir.path()).unwrap();
    let path = dunce::canonicalize(uri.to_file_path().unwrap()).unwrap();
    path.strip_prefix(&root)
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/")
}

fn line_of(content: &str, needle: &str) -> u32 {
    position_in(content, needle, 0).line
}

/// The position just inside the quoted name in `needle`.
fn in_quotes(content: &str, needle: &str) -> Position {
    let quote = needle.find(['\'', '"']).unwrap();
    position_in(content, needle, quote + 2)
}

/// The files and lines of what go-to-definition finds at `at` in the file
/// at `path`.
async fn definitions(
    backend: &Backend,
    dir: &tempfile::TempDir,
    path: &str,
    at: Position,
) -> Vec<(String, u32)> {
    definitions_at(backend, &uri_for(dir, path), at)
        .await
        .iter()
        .map(|location| (relative(dir, &location.uri), location.range.start.line))
        .collect()
}

#[tokio::test]
async fn a_table_and_a_column_go_to_the_db_schema_that_declares_them() {
    let (backend, dir) = store(&[(RESOURCE_PATH, RESOURCE), (SCHEMA_PATH, SCHEMA)]).await;
    let cart = vec![(SCHEMA_PATH.to_string(), line_of(SCHEMA, "\"acme_cart\""))];
    let cart_id = vec![(
        SCHEMA_PATH.to_string(),
        line_of(SCHEMA, "name=\"cart_id\" unsigned"),
    )];
    let order = vec![(
        CORE_SCHEMA_PATH.to_string(),
        line_of(CORE_SCHEMA, "\"sales_order\""),
    )];
    let entity_id = vec![(
        CORE_SCHEMA_PATH.to_string(),
        line_of(CORE_SCHEMA, "\"entity_id\""),
    )];

    let at = in_quotes(RESOURCE, "_init('acme_cart'");
    assert_eq!(definitions(&backend, &dir, RESOURCE_PATH, at).await, cart);
    let at = in_quotes(RESOURCE, "'cart_id')");
    assert_eq!(
        definitions(&backend, &dir, RESOURCE_PATH, at).await,
        cart_id
    );
    let at = in_quotes(RESOURCE, "getTable('sales_order')");
    assert_eq!(definitions(&backend, &dir, RESOURCE_PATH, at).await, order);
    let at = in_quotes(RESOURCE, "getTableName('acme_cart')");
    assert_eq!(definitions(&backend, &dir, RESOURCE_PATH, at).await, cart);

    // A foreign key leads to the table and the column it references, in
    // `vendor/`.
    let at = in_quotes(SCHEMA, "referenceTable=\"sales_order\"");
    assert_eq!(definitions(&backend, &dir, SCHEMA_PATH, at).await, order);
    let at = in_quotes(SCHEMA, "referenceColumn=\"entity_id\"");
    assert_eq!(
        definitions(&backend, &dir, SCHEMA_PATH, at).await,
        entity_id
    );
    let at = in_quotes(SCHEMA, "<column name=\"cart_id\"/>");
    assert_eq!(definitions(&backend, &dir, SCHEMA_PATH, at).await, cart_id);
}

#[tokio::test]
async fn a_get_table_on_another_class_names_no_table() {
    let (backend, dir) = store(&[(OTHER_PATH, OTHER)]).await;
    let at = in_quotes(OTHER, "getTable('acme_cart')");
    assert_eq!(definitions(&backend, &dir, OTHER_PATH, at).await, vec![]);
}

#[tokio::test]
async fn references_on_a_declaration_list_every_place_that_names_the_table() {
    let (backend, dir) = store(&[(RESOURCE_PATH, RESOURCE), (SCHEMA_PATH, SCHEMA)]).await;
    let found = references_at(
        &backend,
        &uri_for(&dir, SCHEMA_PATH),
        in_quotes(SCHEMA, "name=\"acme_cart\""),
    )
    .await;
    let mut found: Vec<(String, u32)> = found
        .iter()
        .map(|(uri, line)| (relative(&dir, uri), *line))
        .collect();
    found.sort();
    found.dedup();
    let mut expected = vec![
        (
            SCHEMA_PATH.to_string(),
            line_of(SCHEMA, "name=\"acme_cart\""),
        ),
        (
            SCHEMA_PATH.to_string(),
            line_of(SCHEMA, "table=\"acme_cart\""),
        ),
        (RESOURCE_PATH.to_string(), line_of(RESOURCE, "_init(")),
        (
            RESOURCE_PATH.to_string(),
            line_of(RESOURCE, "getTableName("),
        ),
    ];
    expected.sort();
    assert_eq!(found, expected);

    // A column's references are its table's.
    let found = references_at(
        &backend,
        &uri_for(&dir, SCHEMA_PATH),
        in_quotes(SCHEMA, "name=\"cart_id\" unsigned"),
    )
    .await;
    let mut found: Vec<(String, u32)> = found
        .iter()
        .map(|(uri, line)| (relative(&dir, uri), *line))
        .collect();
    found.sort();
    found.dedup();
    let mut expected = vec![
        (
            SCHEMA_PATH.to_string(),
            line_of(SCHEMA, "name=\"cart_id\" unsigned"),
        ),
        (
            SCHEMA_PATH.to_string(),
            line_of(SCHEMA, "<column name=\"cart_id\"/>"),
        ),
        (RESOURCE_PATH.to_string(), line_of(RESOURCE, "_init(")),
    ];
    expected.sort();
    assert_eq!(found, expected);
}

#[tokio::test]
async fn tables_and_columns_complete() {
    let source = RESOURCE.replace("getTable('sales_order')", "getTable('')");
    let (backend, dir) = store(&[(RESOURCE_PATH, &source)]).await;
    let uri = uri_for(&dir, RESOURCE_PATH);
    let at = position_in(&source, "getTable('')", "getTable('".len());
    let labels =
        response_labels(completion_response(&backend, &uri, at.line, at.character, None).await);
    assert_eq!(labels, vec!["acme_cart", "sales_order"]);

    let source = RESOURCE.replace("'cart_id')", "'')");
    open_document(&backend, &uri, "php", &source).await;
    let at = position_in(
        &source,
        "_init('acme_cart', '')",
        "_init('acme_cart', '".len(),
    );
    let labels =
        response_labels(completion_response(&backend, &uri, at.line, at.character, None).await);
    assert_eq!(labels, vec!["cart_id", "order_id"]);
}

#[tokio::test]
async fn hover_shows_the_comment_and_the_columns() {
    let (backend, dir) = store(&[(RESOURCE_PATH, RESOURCE)]).await;
    let uri = uri_for(&dir, RESOURCE_PATH);
    let at = in_quotes(RESOURCE, "_init('acme_cart'");
    let hover = hover_text_at(&backend, &uri, at.line, at.character)
        .await
        .unwrap();
    assert!(hover.contains("Comment: Acme Shop Cart"), "{hover}");
    assert!(hover.contains("Columns: `cart_id`, `order_id`"), "{hover}");

    let at = in_quotes(RESOURCE, "'cart_id')");
    let hover = hover_text_at(&backend, &uri, at.line, at.character)
        .await
        .unwrap();
    assert!(hover.contains("Type: `int`"), "{hover}");
    assert!(hover.contains("Comment: Cart ID"), "{hover}");
}

#[tokio::test]
async fn a_table_no_db_schema_declares_is_not_reported() {
    let (backend, dir) = store(&[(RESOURCE_PATH, RESOURCE)]).await;
    let mut out = Vec::new();
    backend.collect_slow_diagnostics(uri_for(&dir, RESOURCE_PATH).as_str(), RESOURCE, &mut out);
    let at = line_of(RESOURCE, "acme_installed_by_script");
    assert!(out.iter().all(|d| d.range.start.line != at), "{out:#?}");
}

/// The labels completion offers at the end of `needle`, written in place of
/// `from` in the module's `db_schema.xml`.
async fn schema_labels(from: &str, needle: &str) -> Vec<String> {
    let source = SCHEMA.replace(from, needle);
    let (backend, dir) = store(&[(SCHEMA_PATH, &source)]).await;
    let uri = uri_for(&dir, SCHEMA_PATH);
    let at = position_in(&source, needle, needle.len() - 1);
    response_labels(completion_response(&backend, &uri, at.line, at.character, None).await)
}

#[tokio::test]
async fn a_foreign_key_completes_the_tables_and_their_columns() {
    assert_eq!(
        schema_labels("referenceTable=\"sales_order\"", "referenceTable=\"\"").await,
        vec!["acme_cart", "sales_order"]
    );
    assert_eq!(
        schema_labels("referenceTable=\"sales_order\"", "referenceTable=\"sa\"").await,
        vec!["sales_order"]
    );
    assert_eq!(
        schema_labels("referenceColumn=\"entity_id\"", "referenceColumn=\"\"").await,
        vec!["entity_id"]
    );
    assert_eq!(
        schema_labels("column=\"order_id\"", "column=\"\"").await,
        vec!["cart_id", "order_id"]
    );
}

#[tokio::test]
async fn a_constraint_completes_the_columns_of_its_table() {
    assert_eq!(
        schema_labels("<column name=\"cart_id\"/>", "<column name=\"\"").await,
        vec!["cart_id", "order_id"]
    );
    // A column directly in a table declares one.
    let labels = schema_labels("name=\"order_id\" unsigned", "name=\"\"").await;
    assert!(!labels.contains(&"cart_id".to_string()), "{labels:?}");
}
