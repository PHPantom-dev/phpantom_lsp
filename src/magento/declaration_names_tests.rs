use super::*;

fn declaration<'a>(
    area: Option<Area>,
    owner: &'a str,
    name: &'a str,
    class: Option<&'a str>,
) -> NameDeclaration<'a> {
    NameDeclaration {
        uri: "file:///etc/events.xml",
        area,
        owner,
        name,
        class,
        disabled: false,
        range: Range::default(),
    }
}

#[test]
fn keys_hold_the_owner_and_the_name() {
    let key = name_key("Magento\\Catalog\\Model\\Product", "stock");
    assert_eq!(
        split_name_key(&key),
        Some(("Magento\\Catalog\\Model\\Product", "stock"))
    );
}

#[test]
fn a_declaration_is_merged_over_its_own_configuration_and_the_global_one() {
    let global = declaration(None, "acme_saved", "notify", Some("Acme\\A"));
    let frontend = declaration(
        Some(Area::Frontend),
        "acme_saved",
        "notify",
        Some("Acme\\B"),
    );
    let admin = declaration(
        Some(Area::Adminhtml),
        "acme_saved",
        "notify",
        Some("Acme\\C"),
    );
    let other_event = declaration(None, "acme_deleted", "notify", Some("Acme\\A"));
    let other_name = declaration(None, "acme_saved", "notify_more", Some("Acme\\A"));

    assert!(frontend.is_merged_over(&global));
    assert!(global.is_merged_over(&global));
    assert!(!admin.is_merged_over(&frontend));
    assert!(!global.is_merged_over(&frontend));
    assert!(!global.is_merged_over(&other_event));
    assert!(!global.is_merged_over(&other_name));
}

#[test]
fn classes_are_compared_as_magento_reads_them() {
    assert!(same_class("\\Acme\\Shop\\Sync", "acme\\shop\\sync"));
    assert!(!same_class("Acme\\Shop\\Sync", "Acme\\Shop\\Other"));
}
