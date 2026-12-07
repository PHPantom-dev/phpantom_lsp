use super::*;

/// Each span's kind, key, text, and whether it declares the key.
fn spans(uri: &str, content: &str) -> Vec<(StringKeyKind, String, String, bool)> {
    acl_resource_spans(uri, content)
        .iter()
        .map(|span| match &span.kind {
            SymbolKind::StringKey {
                kind,
                key,
                is_write,
                ..
            } => (
                *kind,
                key.clone(),
                content[span.start as usize..span.end as usize].to_string(),
                *is_write,
            ),
            other => panic!("{other:?}"),
        })
        .collect()
}

/// The resource spans alone, by key and whether each declares it.
fn resources(uri: &str, content: &str) -> Vec<(String, bool)> {
    spans(uri, content)
        .into_iter()
        .filter(|(kind, ..)| *kind == StringKeyKind::MagentoAclResource)
        .map(|(_, key, _, is_write)| (key, is_write))
        .collect()
}

#[test]
fn resources_are_a_module_and_a_name() {
    assert!(is_resource_id("Acme_Shop::carts"));
    assert!(is_resource_id("Magento_Backend::all"));
    assert!(!is_resource_id("self"));
    assert!(!is_resource_id("anonymous"));
    assert!(!is_resource_id("Acme::carts"));
    assert!(!is_resource_id("Acme_Shop::"));
    assert!(!is_resource_id("Acme_Shop::cart.phtml"));
}

#[test]
fn an_acl_xml_declares_the_resources_it_gives_a_title() {
    let xml = r#"<config><acl><resources>
    <resource id="Magento_Backend::admin">
        <resource id="Acme_Shop::carts" title="Carts">
            <resource id=" Acme_Shop::carts_delete " title="Delete"/>
        </resource>
        <resource id="Acme_Shop::other"/>
    </resource>
</resources></acl></config>"#;
    let read = read_acl(xml);
    let ids: Vec<(&str, Option<&str>, Option<usize>)> = read
        .iter()
        .map(|r| (r.id.as_str(), r.title.as_deref(), r.parent))
        .collect();
    assert_eq!(
        ids,
        vec![
            ("Magento_Backend::admin", None, None),
            ("Acme_Shop::carts", Some("Carts"), Some(0)),
            ("Acme_Shop::carts_delete", Some("Delete"), Some(1)),
            ("Acme_Shop::other", None, Some(0)),
        ]
    );
    let uri = "file:///m/etc/acl.xml";
    assert_eq!(
        resources(uri, xml),
        vec![
            ("Magento_Backend::admin".to_string(), false),
            ("Acme_Shop::carts".to_string(), true),
            ("Acme_Shop::carts_delete".to_string(), true),
            ("Acme_Shop::other".to_string(), false),
        ]
    );
    // The module part is the module's, and not judged.
    let first = &acl_resource_spans(uri, xml)[..2];
    assert_eq!(
        spans(uri, xml)[..2],
        [
            (
                StringKeyKind::MagentoModule,
                "Magento_Backend".to_string(),
                "Magento_Backend".to_string(),
                false
            ),
            (
                StringKeyKind::MagentoAclResource,
                "Magento_Backend::admin".to_string(),
                "admin".to_string(),
                false
            ),
        ]
    );
    assert!(matches!(
        first[0].kind,
        SymbolKind::StringKey {
            is_optional: true,
            ..
        }
    ));
}

#[test]
fn menu_system_and_webapi_files_name_resources() {
    let menu = r#"<config><menu>
    <add id="Acme_Shop::menu" resource="Acme_Shop::carts"/>
    <update id="Acme_Shop::other" resource="Acme_Shop::other"/>
</menu></config>"#;
    assert_eq!(
        resources("file:///m/etc/adminhtml/menu.xml", menu),
        vec![
            ("Acme_Shop::carts".to_string(), false),
            ("Acme_Shop::other".to_string(), false),
        ]
    );
    let system = r#"<config><system><section id="acme">
    <resource>
        Acme_Shop::config
    </resource>
    <group id="g"><label>Acme_Shop::not</label></group>
</section></system></config>"#;
    assert_eq!(
        resources("file:///m/etc/adminhtml/system.xml", system),
        vec![("Acme_Shop::config".to_string(), false)]
    );
    let webapi = r#"<routes><route url="/V1/x" method="GET">
    <service class="A\B" method="c"/>
    <resources>
        <resource ref="Acme_Shop::carts"/>
        <resource ref="self"/>
        <resource ref="anonymous"/>
    </resources>
</route></routes>"#;
    assert_eq!(
        resources("file:///m/etc/webapi.xml", webapi),
        vec![("Acme_Shop::carts".to_string(), false)]
    );
    // Not every file of those names.
    assert!(resources("file:///m/etc/frontend/menu.xml", menu).is_empty());
}
