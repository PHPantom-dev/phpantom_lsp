use super::*;

#[test]
fn a_fixture_names_a_method_or_a_file() {
    assert!(names_method("createCart"));
    assert!(names_method("createCart()"));
    assert!(names_method("Acme\\Shop\\Test\\Fixtures::createCart"));
    assert!(!names_method("Magento/Catalog/_files/product_simple.php"));
    assert!(!names_method("Acme_Shop::Test/Integration/_files/cart.php"));
    assert!(!names_method("product_simple.php"));
}

fn spans(reference: &str) -> Vec<(String, StringKeyKind, String)> {
    let mut out = Vec::new();
    push_fixture_spans(reference, 10, &mut out);
    out.into_iter()
        .map(|span| {
            let crate::symbol_map::SymbolKind::StringKey { kind, key, .. } = span.kind else {
                panic!("a string key span");
            };
            let at = (span.start - 10) as usize..(span.end - 10) as usize;
            (reference[at].to_string(), kind, key)
        })
        .collect()
}

#[test]
fn a_fixture_file_is_below_the_test_suite_or_a_module() {
    use StringKeyKind::{MagentoDataFixture as Fixture, MagentoModule as Module};
    assert_eq!(
        spans("Magento/Catalog/_files/product_simple.php"),
        vec![(
            "Magento/Catalog/_files/product_simple.php".to_string(),
            Fixture,
            "Magento/Catalog/_files/product_simple.php".to_string()
        )]
    );
    assert_eq!(
        spans("Acme_Shop::Test/Integration/_files/cart.php"),
        vec![
            ("Acme_Shop".to_string(), Module, "Acme_Shop".to_string()),
            (
                "Test/Integration/_files/cart.php".to_string(),
                Fixture,
                "Acme_Shop::Test/Integration/_files/cart.php".to_string()
            ),
        ]
    );
    assert_eq!(spans("Acme\\Shop::_files/cart.php"), vec![]);
    assert_eq!(spans("Acme_Shop::"), vec![]);
    assert_eq!(spans("/var/fixtures/cart.php"), vec![]);
}

#[test]
fn a_test_suite_file_belongs_to_the_module_its_folders_spell() {
    assert_eq!(
        testsuite_module("Magento/Catalog/_files/product_simple.php").as_deref(),
        Some("Magento_Catalog")
    );
    assert_eq!(testsuite_module("Magento/product_simple.php"), None);
    assert_eq!(
        split_fixture_key("Acme_Shop::/Test/_files/cart.php"),
        (Some("Acme_Shop"), "Test/_files/cart.php")
    );
}

#[test]
fn the_fixture_being_typed_starts_after_its_tag() {
    let line = "    /**\n     * @magentoDataFixture Magento/Cat";
    assert_eq!(
        fixture_start(line, line.len()),
        Some(line.len() - "Magento/Cat".len())
    );
    let empty = "     * @magentoApiDataFixture ";
    assert_eq!(fixture_start(empty, empty.len()), Some(empty.len()));
    // The tag's name, a description after the fixture, and another tag.
    let name = "     * @magentoDataFixture";
    assert_eq!(fixture_start(name, name.len()), None);
    let described = "     * @magentoDataFixture a.php and more";
    assert_eq!(fixture_start(described, described.len()), None);
    let other = "     * @dataProvider cases";
    assert_eq!(fixture_start(other, other.len()), None);
}
