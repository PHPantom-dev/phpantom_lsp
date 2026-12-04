use super::*;

fn module(name: &str) -> Module {
    Module {
        name: name.to_string(),
        dir: PathBuf::from(format!("/m/{name}")),
    }
}

fn source(area: Option<Area>, xml: &str) -> DiSource {
    DiSource {
        uri: "file:///di.xml".to_string(),
        area,
        file: Arc::new(read_di_file(xml)),
    }
}

#[test]
fn preferences_and_virtual_types_are_read_with_where_their_names_are() {
    let xml = r#"<config>
    <preference for="\Acme\Api\CartInterface" type="Acme\Model\Cart"/>
    <virtualType name="acmeLogger" type="Magento\Framework\Logger\Monolog">
        <arguments><argument name="name" xsi:type="string">acme</argument></arguments>
    </virtualType>
    <preference for="Acme\Api\Broken"/>
</config>"#;
    let file = read_di_file(xml);

    assert_eq!(file.preferences.len(), 1);
    let preference = &file.preferences[0];
    assert_eq!(preference.name, "Acme\\Api\\CartInterface");
    assert_eq!(preference.target, "Acme\\Model\\Cart");
    assert_eq!(preference.range.start.line, 1);
    assert_eq!(
        preference.range.start.character as usize,
        xml.lines().nth(1).unwrap().find("\\Acme").unwrap()
    );
    assert_eq!(file.virtual_types.len(), 1);
    assert_eq!(file.virtual_types[0].name, "acmeLogger");
    assert_eq!(
        file.virtual_types[0].target,
        "Magento\\Framework\\Logger\\Monolog"
    );
}

#[test]
fn a_module_sequence_is_the_modules_its_sequence_names() {
    let xml = r#"<config><module name="Acme_Shop">
        <sequence><module name="Magento_Catalog"/><module name="Magento_Quote"/></sequence>
    </module></config>"#;
    assert_eq!(
        module_sequence(xml),
        vec!["Magento_Catalog".to_string(), "Magento_Quote".to_string()]
    );
    assert!(module_sequence("<config><module name=\"Acme_Shop\"/></config>").is_empty());
}

#[test]
fn modules_load_by_name_magento_first_and_after_their_sequence() {
    let modules = [
        module("Acme_Shop"),
        module("Aaa_First"),
        module("Magento_Quote"),
        module("Magento_Catalog"),
    ];
    let order: Vec<&str> = load_order(&modules, |module| match module.name.as_str() {
        "Aaa_First" => vec!["Acme_Shop".to_string()],
        "Magento_Catalog" => vec!["Magento_Quote".to_string()],
        _ => Vec::new(),
    })
    .into_iter()
    .map(|module| module.name.as_str())
    .collect();

    assert_eq!(
        order,
        vec!["Magento_Quote", "Magento_Catalog", "Acme_Shop", "Aaa_First"]
    );
}

#[test]
fn a_sequence_cycle_does_not_hang() {
    let modules = [module("A_One"), module("A_Two")];
    let order = load_order(&modules, |module| match module.name.as_str() {
        "A_One" => vec!["A_Two".to_string()],
        _ => vec!["A_One".to_string()],
    });
    assert_eq!(order.len(), 2);
}

#[test]
fn the_area_own_preference_wins_over_the_global_and_the_last_wins_among_equals() {
    let config = DiConfig::new(vec![
        source(
            None,
            r#"<config><preference for="I" type="Primary"/></config>"#,
        ),
        source(
            None,
            r#"<config><preference for="I" type="Global"/></config>"#,
        ),
        source(
            Some(Area::Adminhtml),
            r#"<config><preference for="I" type="Admin"/></config>"#,
        ),
        source(
            Some(Area::Frontend),
            r#"<config><preference for="I" type="Global"/></config>"#,
        ),
    ]);

    let effective =
        |area| DiConfig::effective(config.preferences("I"), area).map(|d| d.entry.target.clone());
    assert_eq!(effective(None).as_deref(), Some("Global"));
    assert_eq!(effective(Some(Area::Adminhtml)).as_deref(), Some("Admin"));
    assert_eq!(effective(Some(Area::Crontab)).as_deref(), Some("Global"));

    // The frontend's own is the global one again, so it adds nothing.
    let listed: Vec<(Option<Area>, &str)> = config
        .effective_preferences("\\I")
        .iter()
        .map(|d| (d.area, d.entry.target.as_str()))
        .collect();
    assert_eq!(
        listed,
        vec![(None, "Global"), (Some(Area::Adminhtml), "Admin")]
    );
}

#[test]
fn a_virtual_type_is_the_class_at_the_end_of_its_chain() {
    let config = DiConfig::new(vec![
        source(
            None,
            r#"<config>
                <virtualType name="Acme\Logger" type="Acme\BaseLogger"/>
                <virtualType name="Acme\BaseLogger" type="\Monolog\Logger"/>
                <virtualType name="loopA" type="loopB"/>
                <virtualType name="loopB" type="loopA"/>
            </config>"#,
        ),
        source(
            Some(Area::Adminhtml),
            r#"<config><virtualType name="adminOnly" type="Acme\Admin"/></config>"#,
        ),
    ]);

    assert_eq!(
        config.virtual_type_class("\\Acme\\Logger", None).as_deref(),
        Some("Monolog\\Logger")
    );
    assert_eq!(
        config.virtual_type_class("adminOnly", None).as_deref(),
        Some("Acme\\Admin")
    );
    assert_eq!(config.virtual_type_class("loopA", None), None);
    assert_eq!(config.virtual_type_class("Monolog\\Logger", None), None);
    assert!(config.is_virtual_type("Acme\\BaseLogger"));
    assert!(!config.is_virtual_type("Monolog\\Logger"));
}

#[test]
fn plugins_merge_by_name_and_each_area_over_the_global_ones() {
    let config = DiConfig::new(vec![
        source(
            None,
            r#"<config>
                <type name="Acme\Cart">
                    <plugin name="limit" type="Acme\Plugin\Limit"/>
                    <plugin name="audit" type="Acme\Plugin\Audit"/>
                    <plugin name="off" type="Acme\Plugin\Off" disabled="true"/>
                </type>
                <virtualType name="acmeLimit" type="Acme\Plugin\Limit"/>
                <type name="Acme\Order"><plugin name="limit" type="acmeLimit"/></type>
            </config>"#,
        ),
        source(
            None,
            r#"<config><type name="Acme\Cart"><plugin name="audit" disabled="true"/></type></config>"#,
        ),
        source(
            Some(Area::Adminhtml),
            r#"<config><type name="Acme\Cart">
                <plugin name="audit" disabled="false"/>
                <plugin name="limit" type="Acme\Plugin\AdminLimit"/>
            </type></config>"#,
        ),
    ]);

    let on_cart: Vec<(&str, &str)> = config
        .plugins_on("Acme\\Cart")
        .map(|plugin| (plugin.name.as_str(), plugin.class.as_str()))
        .collect();
    assert_eq!(
        on_cart,
        vec![
            ("limit", "Acme\\Plugin\\Limit"),
            ("audit", "Acme\\Plugin\\Audit"),
            ("limit", "Acme\\Plugin\\AdminLimit"),
        ]
    );
    let subjects: Vec<&str> = config
        .plugins_of_class("Acme\\Plugin\\Limit")
        .map(|plugin| plugin.subject.as_str())
        .collect();
    assert_eq!(subjects, vec!["Acme\\Cart", "Acme\\Order"]);
    assert_eq!(config.plugins_of_class("Acme\\Plugin\\Off").count(), 0);
}
