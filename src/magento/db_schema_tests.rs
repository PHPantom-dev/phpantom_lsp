use super::*;

/// Each name's kind, key, text, and whether it declares the key.
fn names(content: &str) -> Vec<(StringKeyKind, String, String, bool)> {
    read_db_schema(content)
        .into_iter()
        .map(|name| {
            let text = content[name.start..name.end].to_string();
            (name.kind, name.key, text, name.declares)
        })
        .collect()
}

#[test]
fn tables_and_columns_are_plain_names() {
    assert!(is_db_name("acme_cart"));
    assert!(is_db_name("cart_id"));
    assert!(!is_db_name(""));
    assert!(!is_db_name("acme cart"));
    assert!(!is_db_name("Acme\\Shop\\Model\\Cart"));
    assert_eq!(column_key("acme_cart", "cart_id"), "acme_cart.cart_id");
    assert_eq!(
        split_column_key("acme_cart.cart_id"),
        ("acme_cart", "cart_id")
    );
}

#[test]
fn a_db_schema_declares_its_tables_and_their_columns() {
    let xml = r#"<schema xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
    <table name="acme_cart" comment="Cart">
        <column xsi:type="int" name="cart_id" comment="Cart ID"/>
        <column xsi:type="int" name="customer_id"/>
        <column xsi:type="int" name="gone" disabled="true"/>
        <constraint xsi:type="primary" referenceId="PRIMARY">
            <column name="cart_id"/>
        </constraint>
        <constraint xsi:type="foreign" referenceId="FK" table="acme_cart" column="customer_id"
                    referenceTable="customer_entity" referenceColumn="entity_id"/>
        <index referenceId="IDX" indexType="btree">
            <column name="customer_id"/>
        </index>
    </table>
    <table name="sales_order">
        <column xsi:type="int" name="acme_cart_id"/>
    </table>
</schema>"#;
    use StringKeyKind::{MagentoTable as T, MagentoTableColumn as C};
    let s = |value: &str| value.to_string();
    assert_eq!(
        names(xml),
        vec![
            (T, s("acme_cart"), s("acme_cart"), true),
            (C, s("acme_cart.cart_id"), s("cart_id"), true),
            (C, s("acme_cart.customer_id"), s("customer_id"), true),
            (C, s("acme_cart.gone"), s("gone"), false),
            (C, s("acme_cart.cart_id"), s("cart_id"), false),
            (T, s("acme_cart"), s("acme_cart"), false),
            (C, s("acme_cart.customer_id"), s("customer_id"), false),
            (T, s("customer_entity"), s("customer_entity"), false),
            (C, s("customer_entity.entity_id"), s("entity_id"), false),
            (C, s("acme_cart.customer_id"), s("customer_id"), false),
            (T, s("sales_order"), s("sales_order"), true),
            (C, s("sales_order.acme_cart_id"), s("acme_cart_id"), true),
        ]
    );
    let read = read_db_schema(xml);
    assert_eq!(read[0].comment.as_deref(), Some("Cart"));
    assert_eq!(read[1].comment.as_deref(), Some("Cart ID"));
    assert_eq!(read[1].column_type.as_deref(), Some("int"));
}

#[test]
fn a_disabled_table_declares_nothing() {
    let xml = r#"<schema>
    <table name="acme_old" disabled="true">
        <column name="id"/>
    </table>
</schema>"#;
    assert!(names(xml).iter().all(|(.., declares)| !declares));
}

#[test]
fn the_table_init_names_first_is_read_before_the_column() {
    let php = "$this->_init('acme_cart', 'cart_id');";
    let quote = php.find("'cart_id'").unwrap();
    assert_eq!(first_argument_before(php, quote), Some("acme_cart"));
    let php = "$this->_init( \"acme_cart\" ,'";
    assert_eq!(first_argument_before(php, php.len() - 1), Some("acme_cart"));
    // Not the first argument.
    let php = "$this->foo($a, 'acme_cart', '";
    assert_eq!(first_argument_before(php, php.len() - 1), None);
    // Not a string.
    let php = "$this->_init(self::TABLE, '";
    assert_eq!(first_argument_before(php, php.len() - 1), None);
}
