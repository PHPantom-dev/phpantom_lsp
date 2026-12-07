use super::*;
use crate::symbol_map::SymbolKind;

/// Each item span's key, text, and whether it declares the key.
fn items(content: &str) -> Vec<(String, String, bool)> {
    menu_item_spans(content)
        .iter()
        .filter_map(|span| match &span.kind {
            SymbolKind::StringKey {
                kind: StringKeyKind::MagentoMenuItem,
                key,
                is_write,
                ..
            } => Some((
                key.clone(),
                content[span.start as usize..span.end as usize].to_string(),
                *is_write,
            )),
            SymbolKind::StringKey {
                kind: StringKeyKind::MagentoModule,
                ..
            } => None,
            other => panic!("{other:?}"),
        })
        .collect()
}

#[test]
fn an_add_declares_an_item_and_the_rest_read_it() {
    let xml = r#"<config><menu>
    <add id="Acme_Shop::orders" title="Orders" parent=" Magento_Sales::sales " resource="Acme_Shop::carts"/>
    <update id="Magento_Sales::sales_order" title="All Orders" parent="Acme_Shop::orders"/>
    <remove id="Magento_Backend::system_currency"/>
    <add id="not an id" title="Skipped"/>
    <add id="Acme_Shop::top" title="Top"></add>
</menu></config>"#;
    assert_eq!(
        items(xml),
        vec![
            ("Acme_Shop::orders".to_string(), "orders".to_string(), true),
            (
                "Magento_Sales::sales".to_string(),
                "sales".to_string(),
                false
            ),
            (
                "Magento_Sales::sales_order".to_string(),
                "sales_order".to_string(),
                false
            ),
            ("Acme_Shop::orders".to_string(), "orders".to_string(), false),
            (
                "Magento_Backend::system_currency".to_string(),
                "system_currency".to_string(),
                false
            ),
            ("Acme_Shop::top".to_string(), "top".to_string(), true),
        ]
    );
    let commands = read_menu(xml);
    assert_eq!(commands[0].title.as_deref(), Some("Orders"));
    assert_eq!(
        commands[1].parent.as_ref().map(|parent| parent.id.as_str()),
        Some("Acme_Shop::orders")
    );
    assert_eq!(commands[2].command, MenuCommand::Remove);
    // The module part goes to the module, and is not judged.
    let module = &menu_item_spans(xml)[0];
    assert!(matches!(
        &module.kind,
        SymbolKind::StringKey {
            kind: StringKeyKind::MagentoModule,
            key,
            is_optional: true,
            ..
        } if key == "Acme_Shop"
    ));
}

#[test]
fn a_resource_attribute_is_not_an_item() {
    let xml = r#"<menu><add id="Acme_Shop::orders" resource="Acme_Shop::other"/></menu>"#;
    assert_eq!(
        items(xml),
        vec![("Acme_Shop::orders".to_string(), "orders".to_string(), true)]
    );
}
