use super::*;

/// Each declaration's path, the text its span covers, and what declares it.
fn declared(xml: &str, declarations: &[Declaration]) -> Vec<(String, String, Declared)> {
    declarations
        .iter()
        .map(|declaration| {
            (
                declaration.path.clone(),
                xml[declaration.start..declaration.end].to_string(),
                declaration.declared.clone(),
            )
        })
        .collect()
}

fn label(text: &str) -> Option<String> {
    Some(text.to_string())
}

/// A field's scopes, from each ID and label.
fn scopes(of: &[(&str, Option<String>)]) -> Vec<Scope> {
    of.iter()
        .map(|(id, label)| Scope {
            id: id.to_string(),
            label: label.clone(),
        })
        .collect()
}

#[test]
fn fields_are_read_under_their_sections_and_nested_groups() {
    let xml = r#"<?xml version="1.0"?>
<config>
    <system>
        <tab id="acme"><label>Acme</label></tab>
        <section id="acme_shop">
            <label>Acme Shop</label>
            <group id="checkout">
                <label>Checkout</label>
                <field id="limit" type="text">
                    <label>Limit</label>
                    <depends><field id="enabled">1</field></depends>
                </field>
                <field id="enabled"/>
                <group id="advanced">
                    <field id="mode"><label>Mode</label></field>
                </group>
                <field id="moved">
                    <label>Moved</label>
                    <config_path> acme_other/moved/value </config_path>
                </field>
            </group>
            <group>
                <field id="nameless"/>
            </group>
        </section>
    </system>
</config>
"#;
    let file = read_system(xml, &[]);
    assert_eq!(
        declared(xml, &file.fields),
        vec![
            (
                "acme_shop/checkout/limit".to_string(),
                "limit".to_string(),
                Declared::Field {
                    scopes: scopes(&[
                        ("acme_shop", label("Acme Shop")),
                        ("checkout", label("Checkout")),
                        ("limit", label("Limit")),
                    ])
                },
            ),
            (
                "acme_shop/checkout/enabled".to_string(),
                "enabled".to_string(),
                Declared::Field {
                    scopes: scopes(&[
                        ("acme_shop", label("Acme Shop")),
                        ("checkout", label("Checkout")),
                        ("enabled", None),
                    ])
                },
            ),
            (
                "acme_shop/checkout/advanced/mode".to_string(),
                "mode".to_string(),
                Declared::Field {
                    scopes: scopes(&[
                        ("acme_shop", label("Acme Shop")),
                        ("checkout", label("Checkout")),
                        ("advanced", None),
                        ("mode", label("Mode")),
                    ])
                },
            ),
            (
                "acme_other/moved/value".to_string(),
                "acme_other/moved/value".to_string(),
                Declared::Field {
                    scopes: scopes(&[
                        ("acme_shop", label("Acme Shop")),
                        ("checkout", label("Checkout")),
                        ("moved", label("Moved")),
                    ])
                },
            ),
        ]
    );
    assert!(file.includes.is_empty());
}

#[test]
fn an_included_file_is_read_in_the_scopes_it_is_included_in() {
    let system = r#"<config><system>
        <section id="payment">
            <label>Payment</label>
            <include path="Acme_Pay::system/card.xml"/>
        </section>
    </system></config>"#;
    let file = read_system(system, &[]);
    assert_eq!(
        file.includes,
        vec![Include {
            module: "Acme_Pay".to_string(),
            file: "system/card.xml".to_string(),
            scopes: vec![Scope {
                id: "payment".to_string(),
                label: label("Payment"),
            }],
        }]
    );

    let included = r#"<include>
        <group id="card"><field id="active"/></group>
    </include>"#;
    let file = read_system(included, &file.includes[0].scopes);
    let paths: Vec<&str> = file.fields.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["payment/card/active"]);
}

#[test]
fn defaults_are_the_leaves_under_default() {
    let xml = r#"<?xml version="1.0"?>
<config xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
    <default>
        <acme_shop>
            <checkout>
                <limit>10</limit>
                <title><![CDATA[Pay & go]]></title>
                <empty/>
                <blank></blank>
            </checkout>
        </acme_shop>
    </default>
    <stores><admin><acme_shop><checkout><limit>5</limit></checkout></acme_shop></admin></stores>
</config>
"#;
    let default = |value: &str| Declared::Default {
        value: value.to_string(),
    };
    assert_eq!(
        declared(xml, &read_defaults(xml)),
        vec![
            (
                "acme_shop/checkout/limit".to_string(),
                "limit".to_string(),
                default("10")
            ),
            (
                "acme_shop/checkout/title".to_string(),
                "title".to_string(),
                default("Pay & go")
            ),
            (
                "acme_shop/checkout/empty".to_string(),
                "empty".to_string(),
                default("")
            ),
            (
                "acme_shop/checkout/blank".to_string(),
                "blank".to_string(),
                default("")
            ),
        ]
    );
}

#[test]
fn constants_and_values_that_hold_a_path() {
    assert!(is_config_path_constant("XML_PATH_LIMIT"));
    assert!(is_config_path_constant("XML_PATH"));
    assert!(is_config_path_constant("SALES_CONFIG_PATH"));
    assert!(!is_config_path_constant("URL_PATH_ADD"));

    assert!(looks_like_config_path("acme_shop/checkout/limit"));
    assert!(looks_like_config_path("payment/card/advanced/mode"));
    assert!(!looks_like_config_path("acme_shop/checkout"));
    assert!(!looks_like_config_path("acme_shop//limit"));
    assert!(!looks_like_config_path("Acme_Shop::cart.phtml"));
}

#[test]
fn a_long_default_is_cut_short_in_the_hover() {
    assert_eq!(shown_value("10"), "10");
    assert_eq!(shown_value("first\nsecond"), "first…");
    let long = "x".repeat(100);
    assert_eq!(shown_value(&long), format!("{}…", "x".repeat(80)));
}
