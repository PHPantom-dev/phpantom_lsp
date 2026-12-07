use super::*;

#[test]
fn a_template_key_always_has_its_module() {
    assert_eq!(
        template_key("Acme_Shop::cart/summary.phtml", None).as_deref(),
        Some("Acme_Shop::cart/summary.phtml")
    );
    assert_eq!(
        template_key(" Acme_Shop::/cart.phtml ", Some("Other_Module")).as_deref(),
        Some("Acme_Shop::cart.phtml")
    );
    assert_eq!(
        template_key("cart/summary.phtml", Some("Acme_Shop")).as_deref(),
        Some("Acme_Shop::cart/summary.phtml")
    );
    // A name without its module needs a module to belong to.
    assert_eq!(template_key("cart.phtml", None), None);
    // Only a `.phtml` file is a template.
    assert_eq!(template_key("Acme_Shop::cart.html", None), None);
    assert_eq!(template_key("Acme_Shop::.phtml", None), None);
    assert_eq!(template_key("AcmeShop::cart.phtml", None), None);
    assert_eq!(template_key("Acme\\Shop::cart.phtml", None), None);
}

fn spans(xml: &str) -> Vec<(&str, String)> {
    layout_template_spans(xml, |class| {
        if class == "acmeCartVirtual" {
            "Acme\\Shop\\Block\\Cart".to_string()
        } else {
            class.to_string()
        }
    })
    .into_iter()
    .map(|span| {
        let SymbolKind::StringKey { key, .. } = span.kind else {
            panic!("a template span");
        };
        (&xml[span.start as usize..span.end as usize], key)
    })
    .collect()
}

#[test]
fn a_layout_names_templates_in_the_module_of_its_blocks_class() {
    let xml = r#"<page>
    <body>
        <block class="Acme\Shop\Block\Cart" name="acme.cart" template="cart.phtml">
            <arguments>
                <argument name="template" xsi:type="string">Acme_Shop::cart/argument.phtml</argument>
            </arguments>
        </block>
        <block class="acmeCartVirtual" name="acme.virtual" template="virtual.phtml"/>
        <block name="acme.plain" template="plain.phtml"/>
        <block class="Acme\Shop\ViewModel\Cart" name="acme.no_block" template="nowhere.phtml"/>
        <referenceBlock name="acme.cart">
            <action method="setTemplate">
                <argument name="template" xsi:type="string">reference.phtml</argument>
            </action>
        </referenceBlock>
        <referenceBlock name="catalog.product" template="Magento_Catalog::view.phtml"/>
        <referenceBlock name="catalog.other" template="short.phtml"/>
    </body>
</page>"#;
    assert_eq!(
        spans(xml),
        vec![
            ("cart.phtml", "Acme_Shop::cart.phtml".to_string()),
            // The module part of a name is a module name.
            ("Acme_Shop", "Acme_Shop".to_string()),
            (
                "cart/argument.phtml",
                "Acme_Shop::cart/argument.phtml".to_string()
            ),
            ("virtual.phtml", "Acme_Shop::virtual.phtml".to_string()),
            ("reference.phtml", "Acme_Shop::reference.phtml".to_string()),
            ("Magento_Catalog", "Magento_Catalog".to_string()),
            ("view.phtml", "Magento_Catalog::view.phtml".to_string()),
        ]
    );
}

#[test]
fn completion_starts_inside_a_template_attribute_or_argument() {
    let start = |source: &str| {
        let cursor = source.find('|').expect("a cursor");
        let source = source.replace('|', "");
        layout_template_start(&source, cursor).map(|start| source[start..cursor].to_string())
    };
    assert_eq!(
        start(r#"<block class="A\B" name="template" template="Acme_Shop::ca|"#),
        Some("Acme_Shop::ca".to_string())
    );
    assert_eq!(
        start(r#"<referenceBlock name="x" template='|"#),
        Some("".to_string())
    );
    assert_eq!(
        start(r#"<argument name="template" xsi:type="string"> Acme_|"#),
        Some("Acme_".to_string())
    );
    assert_eq!(start(r#"<block class="A\B" name="templ|"#), None);
    assert_eq!(start(r#"<block template="x.phtml" name="|"#), None);
    assert_eq!(start(r#"<container template="|"#), None);
    assert_eq!(start(r#"<argument name="title" xsi:type="string">|"#), None);
}

#[test]
fn every_template_of_a_module_or_a_theme_is_named() {
    let dir = tempfile::tempdir().unwrap();
    let write = |path: &str| {
        let full = dir.path().join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, "").unwrap();
    };
    write("module/view/frontend/templates/cart.phtml");
    write("module/view/adminhtml/templates/order/view.phtml");
    write("module/view/frontend/templates/notes.txt");
    write("module/view/custom/templates/odd.phtml");
    write("theme/Acme_Shop/templates/cart.phtml");
    write("theme/Acme_Shop/templates/extra.phtml");
    write("theme/web/templates/script.phtml");
    let components = MagentoComponents {
        modules: vec![super::super::Module {
            name: "Acme_Shop".to_string(),
            dir: dir.path().join("module"),
        }],
        themes: vec![super::super::Theme {
            name: "frontend/Acme/luma_child".to_string(),
            area: Area::Frontend,
            dir: dir.path().join("theme"),
            parent: None,
        }],
    };
    assert_eq!(
        all_template_names(&components),
        vec![
            "Acme_Shop::cart.phtml".to_string(),
            "Acme_Shop::extra.phtml".to_string(),
            "Acme_Shop::order/view.phtml".to_string(),
        ]
    );
}
