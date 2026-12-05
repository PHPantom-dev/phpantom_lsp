use super::*;

/// Each span's key, its text, and whether it is optional.
fn keys(spans: &[SymbolSpan], content: &str) -> Vec<(String, String, bool)> {
    spans
        .iter()
        .map(|span| match &span.kind {
            SymbolKind::StringKey {
                key, is_optional, ..
            } => (
                key.clone(),
                content[span.start as usize..span.end as usize].to_string(),
                *is_optional,
            ),
            other => panic!("{other:?}"),
        })
        .collect()
}

#[test]
fn module_names_are_spelled_vendor_underscore_module() {
    assert!(is_module_name("Acme_Shop"));
    assert!(is_module_name("Magento_CatalogSearch"));
    assert!(!is_module_name("Acme"));
    assert!(!is_module_name("_Shop"));
    assert!(!is_module_name("Acme_"));
    assert!(!is_module_name("Acme_Shop::cart"));
}

#[test]
fn a_module_xml_names_its_module_and_its_sequence() {
    let xml = r#"<?xml version="1.0"?>
<config>
    <module name="Acme_Shop">
        <sequence>
            <module name=" Magento_Checkout "/>
            <module name="not a module"/>
        </sequence>
    </module>
</config>"#;
    let spans = module_xml_spans(xml);
    assert_eq!(
        keys(&spans, xml),
        vec![
            // Judged against its registration instead.
            ("Acme_Shop".to_string(), "Acme_Shop".to_string(), true),
            // The module loader skips one that is not installed.
            (
                "Magento_Checkout".to_string(),
                "Magento_Checkout".to_string(),
                true
            ),
        ]
    );
}

#[test]
fn the_module_part_of_a_template_name_is_its_own_span() {
    let (span, path_start) = template_module_span("Acme_Shop::cart.phtml", 10).unwrap();
    assert_eq!((span.start, span.end), (10, 19));
    assert_eq!(path_start, 21);
    assert!(template_module_span("cart.phtml", 10).is_none());
}

#[test]
fn the_name_is_found_in_its_registration() {
    let content =
        "<?php\nComponentRegistrar::register(ComponentRegistrar::MODULE, 'Acme_Shop', __DIR__);\n";
    let (start, end) = registration_name_range(content, "Acme_Shop").unwrap();
    assert_eq!(&content[start..end], "Acme_Shop");
}

#[test]
fn completion_starts_inside_a_module_name() {
    let xml = r#"<sequence><module name="Mag"#;
    assert_eq!(module_name_start(xml, xml.len()), Some(xml.len() - 3));
    let other = r#"<sequence name="Mag"#;
    assert_eq!(module_name_start(other, other.len()), None);
}
