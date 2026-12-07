use super::*;

#[test]
fn a_path_is_keyed_with_its_parts_filled_in() {
    assert_eq!(
        url_path_key("acme/cart/add").as_deref(),
        Some("acme/cart/add")
    );
    assert_eq!(
        url_path_key("acme/cart").as_deref(),
        Some("acme/cart/index")
    );
    assert_eq!(url_path_key("acme").as_deref(), Some("acme/index/index"));
    assert_eq!(
        url_path_key("acme/cart/").as_deref(),
        Some("acme/cart/index")
    );
    assert_eq!(
        url_path_key("acme/Product_View/Add/id/5").as_deref(),
        Some("acme/product_view/add")
    );
}

#[test]
fn a_path_naming_the_current_request_or_no_class_is_no_key() {
    assert_eq!(url_path_key("*/*/save"), None);
    assert_eq!(url_path_key("acme/*/save"), None);
    assert_eq!(url_path_key("acme/cart/*"), None);
    assert_eq!(url_path_key(""), None);
    assert_eq!(url_path_key("https://example.com/"), None);
    assert_eq!(url_path_key("acme/cart.html"), None);
}

#[test]
fn routes_are_read_with_their_modules() {
    let xml = r#"<?xml version="1.0"?>
<config>
    <router id="standard">
        <route id="acme" frontName="shop">
            <module name="Acme_Shop"/>
            <module name="Acme_Extra" before="Acme_Shop"/>
        </route>
        <route id="bare"/>
    </router>
</config>
"#;
    assert_eq!(
        read_routes(xml, Area::Frontend),
        vec![
            Route {
                area: Area::Frontend,
                id: "acme".to_string(),
                front_name: "shop".to_string(),
                modules: vec!["Acme_Shop".to_string(), "Acme_Extra".to_string()],
            },
            Route {
                area: Area::Frontend,
                id: "bare".to_string(),
                front_name: "bare".to_string(),
                modules: Vec::new(),
            },
        ]
    );
}

#[test]
fn only_a_class_that_is_not_abstract_is_an_action() {
    assert!(declares_action(
        "<?php\nnamespace A;\n/** This class is abstract in spirit. */\nclass Add extends Action {}\n"
    ));
    assert!(declares_action("<?php\nfinal class Add {}\n"));
    assert!(!declares_action(
        "<?php\n/** An abstract class. */\nabstract class Base {}\n"
    ));
    assert!(!declares_action("<?php\ninterface Thing {}\n"));
    assert!(!declares_action("<?php\ntrait Helper {}\n"));
}

/// Routes for `Acme_Shop` in both areas, and its actions.
fn routes() -> Routes {
    let mut routes = Routes {
        routes: vec![
            Route {
                area: Area::Frontend,
                id: "acme".to_string(),
                front_name: "shop".to_string(),
                modules: vec!["Acme_Shop".to_string()],
            },
            Route {
                area: Area::Adminhtml,
                id: "acme_admin".to_string(),
                front_name: "acme_admin".to_string(),
                modules: vec!["Acme_Shop".to_string()],
            },
        ],
        ..Routes::default()
    };
    for fqn in [
        "Acme\\Shop\\Controller\\Cart\\Index",
        "Acme\\Shop\\Controller\\Cart\\Add",
        "Acme\\Shop\\Controller\\Product\\View\\Gallery",
        "Acme\\Shop\\Controller\\Cart\\NewAction",
        "Acme\\Shop\\Controller\\Adminhtml\\Cart\\Edit",
    ] {
        let lower = fqn.to_ascii_lowercase();
        routes
            .module_actions
            .entry("Acme_Shop".to_string())
            .or_default()
            .push(lower.clone());
        routes.actions.insert(lower, fqn.to_string());
    }
    routes
}

#[test]
fn a_path_reaches_the_action_its_route_and_parts_name() {
    let routes = routes();
    assert_eq!(
        routes.actions_for("acme/cart/add"),
        vec!["Acme\\Shop\\Controller\\Cart\\Add"]
    );
    assert_eq!(
        routes.actions_for("acme/cart/index"),
        vec!["Acme\\Shop\\Controller\\Cart\\Index"]
    );
    // An underscore is a namespace separator, in the controller and the
    // action alike.
    assert_eq!(
        routes.actions_for("acme/product_view/gallery"),
        vec!["Acme\\Shop\\Controller\\Product\\View\\Gallery"]
    );
    assert_eq!(
        routes.actions_for("acme/product/view_gallery"),
        vec!["Acme\\Shop\\Controller\\Product\\View\\Gallery"]
    );
    // A keyword takes a suffix.
    assert_eq!(
        routes.actions_for("acme/cart/new"),
        vec!["Acme\\Shop\\Controller\\Cart\\NewAction"]
    );
    // The front name stands in for the ID no route has.
    assert_eq!(
        routes.actions_for("shop/cart/add"),
        vec!["Acme\\Shop\\Controller\\Cart\\Add"]
    );
    // An admin path reaches the admin's actions only.
    assert_eq!(
        routes.actions_for("acme_admin/cart/edit"),
        vec!["Acme\\Shop\\Controller\\Adminhtml\\Cart\\Edit"]
    );
    assert!(routes.actions_for("acme/adminhtml_cart/edit").is_empty());
    assert!(routes.actions_for("acme/cart/missing").is_empty());
}

#[test]
fn an_action_is_reached_by_each_spelling_of_its_path() {
    let routes = routes();
    assert_eq!(
        routes.keys_for("Acme\\Shop\\Controller\\Cart\\Add"),
        vec!["acme/cart/add", "shop/cart/add"]
    );
    assert_eq!(
        routes.keys_for("Acme\\Shop\\Controller\\Product\\View\\Gallery"),
        vec![
            "acme/product_view/gallery",
            "shop/product_view/gallery",
            "acme/product/view_gallery",
            "shop/product/view_gallery",
        ]
    );
    assert_eq!(
        routes.keys_for("Acme\\Shop\\Controller\\Cart\\NewAction"),
        vec![
            "acme/cart/new",
            "shop/cart/new",
            "acme/cart/newaction",
            "shop/cart/newaction",
        ]
    );
    assert_eq!(
        routes.keys_for("Acme\\Shop\\Controller\\Adminhtml\\Cart\\Edit"),
        vec!["acme_admin/cart/edit"]
    );
    assert!(routes.keys_for("Acme\\Shop\\Model\\Cart").is_empty());
}

#[test]
fn completion_offers_each_action_once_by_its_route() {
    assert_eq!(
        routes().paths(None),
        vec![
            "acme/cart/add",
            "acme/cart/index",
            "acme/cart/new",
            "acme/product_view/gallery",
            "acme_admin/cart/edit",
        ]
    );
}

#[test]
fn a_path_written_where_an_area_builds_the_url_is_limited_to_it() {
    assert_eq!(
        area_url_path_key("acme/cart", Some(Area::Adminhtml)).as_deref(),
        Some("adminhtml:acme/cart/index")
    );
    // `view/base` and the areas without a router build no URL of their own.
    assert_eq!(
        area_url_path_key("acme/cart", Some(Area::Base)).as_deref(),
        Some("acme/cart/index")
    );
    assert_eq!(
        split_area("frontend:acme/cart/index"),
        (Some(Area::Frontend), "acme/cart/index")
    );
    assert_eq!(split_area("acme/cart/index"), (None, "acme/cart/index"));

    let routes = routes();
    assert_eq!(
        routes.actions_for("adminhtml:acme_admin/cart/edit"),
        vec!["Acme\\Shop\\Controller\\Adminhtml\\Cart\\Edit"]
    );
    assert!(
        routes
            .actions_for("frontend:acme_admin/cart/edit")
            .is_empty()
    );
    assert_eq!(
        routes.keys_with_areas_for("Acme\\Shop\\Controller\\Adminhtml\\Cart\\Edit"),
        vec!["acme_admin/cart/edit", "adminhtml:acme_admin/cart/edit"]
    );
}

#[test]
fn menu_items_and_url_arguments_name_paths() {
    let keys = |content: &str, area: Option<Area>, menu: bool| -> Vec<(String, String)> {
        url_path_spans(content, area, menu)
            .into_iter()
            .map(|span| {
                let crate::symbol_map::SymbolKind::StringKey { key, .. } = span.kind else {
                    panic!("{span:?}");
                };
                (
                    content[span.start as usize..span.end as usize].to_string(),
                    key,
                )
            })
            .collect()
    };
    let menu = r#"<menu>
        <add id="Acme_Shop::carts" action="acme/cart/" resource="Acme_Shop::carts"/>
        <update id="Acme_Shop::orders" action=" acme/order "/>
        <remove id="Acme_Shop::old" action="acme/old"/>
    </menu>"#;
    assert_eq!(
        keys(menu, Some(Area::Adminhtml), true),
        vec![
            ("acme/cart/".into(), "adminhtml:acme/cart/index".into()),
            ("acme/order".into(), "adminhtml:acme/order/index".into()),
        ]
    );
    let layout = r#"<block>
        <arguments>
            <argument name="save" xsi:type="url" path="acme/cart/save"/>
            <argument name="here" xsi:type="url" path="*/*/save"/>
            <argument name="text" xsi:type="string" path="acme/cart/save">acme/cart/save</argument>
            <argument name="links" xsi:type="array">
                <item name="edit" xsi:type="url" path="acme/cart/edit">
                    <param name="id">5</param>
                </item>
            </argument>
        </arguments>
    </block>"#;
    assert_eq!(
        keys(layout, None, false),
        vec![
            ("acme/cart/save".into(), "acme/cart/save".into()),
            ("acme/cart/edit".into(), "acme/cart/edit".into()),
        ]
    );
}
