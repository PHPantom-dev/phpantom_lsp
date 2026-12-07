use super::*;

#[test]
fn only_a_block_written_cacheable_false_is_uncacheable() {
    let xml = r#"<page><body>
        <block class="A" name="a" cacheable="false"/>
        <block class="B" name="b" cacheable="true"/>
        <block class="C" name="c"/>
        <referenceBlock name="d" cacheable="false"/>
        <block class="E" name="e" cacheable="FALSE"/>
    </body></page>"#;
    let found: Vec<&str> = uncacheable_blocks(xml)
        .into_iter()
        .map(|(start, end)| &xml[start..end])
        .collect();
    assert_eq!(found, vec!["false"]);
    assert_eq!(
        uncacheable_blocks(xml)[0].0,
        xml.find("cacheable=\"false\"").unwrap() + "cacheable=\"".len()
    );
}

#[test]
fn a_module_xml_declares_its_module_by_its_first_module() {
    let xml = r#"<config>
    <module name=" Acme_Shop ">
        <sequence><module name="Magento_Checkout"/></sequence>
    </module>
</config>"#;
    let (name, start, end) = declared_module_name(xml).unwrap();
    assert_eq!(name, "Acme_Shop");
    assert_eq!(&xml[start..end], "Acme_Shop");
    assert_eq!(declared_module_name("<config/>"), None);
}

#[test]
fn default_layouts_are_told_by_their_file_name() {
    assert!(is_default_layout_uri(
        "file:///s/app/code/Acme/Shop/view/frontend/layout/default.xml"
    ));
    assert!(is_default_layout_uri(
        "file:///s/app/design/frontend/Acme/luma_child/Magento_Theme/layout/default.xml"
    ));
    assert!(!is_default_layout_uri(
        "file:///s/app/code/Acme/Shop/view/frontend/layout/default_head_blocks.xml"
    ));
}

#[test]
fn only_resolver_directives_name_resolvers() {
    let schema = r#"type Query {
    acmeCart(id: Int): Cart @resolver(class: "\\Acme\\Shop\\Model\\Resolver\\Cart") @cache(cacheIdentity: "Acme\\Shop\\Model\\Cache\\Identity")
    other: Cart @resolver (class:"Acme\\Shop\\Model\\Resolver\\Other")
}
union Item @typeResolver(class: "Acme\\Shop\\Model\\Resolver\\ItemType") = A | B
"#;
    let found: Vec<(String, &str)> = crate::magento::xml_names::graphql_resolver_classes(schema)
        .into_iter()
        .map(|site| (site.name, &schema[site.start..site.end]))
        .collect();
    assert_eq!(
        found,
        vec![
            (
                "Acme\\Shop\\Model\\Resolver\\Cart".to_string(),
                "Acme\\\\Shop\\\\Model\\\\Resolver\\\\Cart"
            ),
            (
                "Acme\\Shop\\Model\\Resolver\\Other".to_string(),
                "Acme\\\\Shop\\\\Model\\\\Resolver\\\\Other"
            ),
        ]
    );
}
