use super::*;

const MODEL: &str =
    "<?php\nnamespace Magento\\Catalog\\Model;\nclass Product { public function getSku() {} }\n";
const DATA: &str = "<?php\nnamespace Magento\\Catalog\\Api\\Data;\ninterface ProductInterface { public function getSku(); }\n";

fn magento() -> Backend {
    let backend = Backend::new_test();
    backend.update_ast("file:///Product.php", MODEL);
    backend.update_ast("file:///ProductInterface.php", DATA);
    backend.mark_magento_project();
    backend
}

#[test]
fn names_follow_magentos_suffixes() {
    let kind = |fqn: &str| generated_kind(fqn);
    assert_eq!(
        kind("A\\ProductFactory"),
        Some((Generated::Factory, "A\\Product".to_string()))
    );
    assert_eq!(
        kind("\\A\\Product\\Proxy"),
        Some((Generated::Proxy, "A\\Product".to_string()))
    );
    assert_eq!(
        kind("A\\Product\\Interceptor"),
        Some((Generated::Interceptor, "A\\Product".to_string()))
    );
    assert_eq!(
        kind("A\\ProductSearchResults"),
        Some((Generated::SearchResults, "A\\Product".to_string()))
    );
    assert_eq!(
        kind("A\\ProductExtensionInterface"),
        Some((
            Generated::ExtensionInterface,
            "A\\ProductInterface".to_string()
        ))
    );
    assert_eq!(
        kind("A\\ProductExtension"),
        Some((Generated::Extension, "A\\ProductInterface".to_string()))
    );
    assert_eq!(
        kind("A\\Product\\ProxyDeferred"),
        Some((Generated::ProxyDeferred, "A\\Product".to_string()))
    );
    // The first suffix decides: a factory of a generated class.
    assert_eq!(
        kind("A\\ProductExtensionInterfaceFactory"),
        Some((
            Generated::Factory,
            "A\\ProductExtensionInterface".to_string()
        ))
    );
    // Magento's generators reject these.
    assert_eq!(kind("A\\ProductProxy"), None);
    assert_eq!(kind("A\\ProductInterceptor"), None);
    assert_eq!(kind("Factory"), None);
    assert_eq!(kind("A\\Factory"), None);
    assert_eq!(kind("A\\Product"), None);
}

#[test]
fn generated_classes_are_built_from_their_source() {
    let backend = magento();
    let class = |fqn: &str| {
        backend
            .find_or_load_class(fqn)
            .unwrap_or_else(|| panic!("{fqn} is not generated"))
    };

    let factory = class("Magento\\Catalog\\Model\\ProductFactory");
    assert_eq!(
        factory.fqn().as_str(),
        "Magento\\Catalog\\Model\\ProductFactory"
    );
    let create = factory.get_method("create").expect("create()");
    assert_eq!(
        create
            .return_type
            .as_ref()
            .map(ToString::to_string)
            .as_deref(),
        Some("Magento\\Catalog\\Model\\Product")
    );
    assert_eq!(create.parameters.len(), 1);

    let interface_factory = class("Magento\\Catalog\\Api\\Data\\ProductInterfaceFactory");
    assert_eq!(
        interface_factory
            .get_method("create")
            .and_then(|create| create.return_type.as_ref().map(ToString::to_string))
            .as_deref(),
        Some("Magento\\Catalog\\Api\\Data\\ProductInterface")
    );

    let proxy = class("Magento\\Catalog\\Model\\Product\\Proxy");
    assert_eq!(proxy.kind, ClassLikeKind::Class);
    assert_eq!(
        proxy.parent_class.as_deref(),
        Some("Magento\\Catalog\\Model\\Product")
    );
    assert_eq!(proxy.interfaces, vec![crate::atom::atom(NONINTERCEPTABLE)]);

    let interface_proxy = class("Magento\\Catalog\\Api\\Data\\ProductInterface\\Proxy");
    assert_eq!(interface_proxy.parent_class, None);
    assert_eq!(
        interface_proxy.interfaces,
        vec![
            crate::atom::atom("Magento\\Catalog\\Api\\Data\\ProductInterface"),
            crate::atom::atom(NONINTERCEPTABLE),
        ]
    );

    let deferred = class("Magento\\Catalog\\Model\\Product\\ProxyDeferred");
    assert_eq!(
        deferred.parent_class.as_deref(),
        Some("Magento\\Catalog\\Model\\Product")
    );
    assert_eq!(
        deferred
            .get_method("__construct")
            .map(|construct| construct.parameters.len()),
        Some(1)
    );

    let interceptor = class("Magento\\Catalog\\Model\\Product\\Interceptor");
    assert_eq!(
        interceptor.parent_class.as_deref(),
        Some("Magento\\Catalog\\Model\\Product")
    );
    assert_eq!(
        interceptor.interfaces,
        vec![crate::atom::atom(INTERCEPTOR_INTERFACE)]
    );
    assert_eq!(
        interceptor.used_traits,
        vec![crate::atom::atom(INTERCEPTOR_TRAIT)]
    );

    let results = class("Magento\\Catalog\\Model\\ProductSearchResults");
    assert_eq!(results.parent_class.as_deref(), Some(SEARCH_RESULTS));
    assert_eq!(
        results
            .get_method("getItems")
            .and_then(|items| items.return_type.as_ref().map(ToString::to_string))
            .as_deref(),
        Some("array<Magento\\Catalog\\Model\\Product>")
    );

    let extension_interface = class("Magento\\Catalog\\Api\\Data\\ProductExtensionInterface");
    assert_eq!(extension_interface.kind, ClassLikeKind::Interface);
    assert_eq!(
        extension_interface.interfaces,
        vec![crate::atom::atom(EXTENSION_ATTRIBUTES)]
    );

    let extension = class("Magento\\Catalog\\Api\\Data\\ProductExtension");
    assert_eq!(
        extension.parent_class.as_deref(),
        Some(ABSTRACT_SIMPLE_OBJECT)
    );
    assert_eq!(
        extension.interfaces,
        vec![crate::atom::atom(
            "Magento\\Catalog\\Api\\Data\\ProductExtensionInterface"
        )]
    );

    // Built from a generated class in turn.
    let extension_factory = class("Magento\\Catalog\\Api\\Data\\ProductExtensionInterfaceFactory");
    assert_eq!(
        extension_factory
            .get_method("create")
            .and_then(|create| create.return_type.as_ref().map(ToString::to_string))
            .as_deref(),
        Some("Magento\\Catalog\\Api\\Data\\ProductExtensionInterface")
    );

    // Asked again, the same class comes back.
    assert!(Arc::ptr_eq(
        &factory,
        &class("Magento\\Catalog\\Model\\ProductFactory")
    ));
}

#[test]
fn a_generated_class_needs_its_source() {
    let backend = magento();
    for fqn in [
        "Magento\\Catalog\\Model\\MissingFactory",
        "Magento\\Catalog\\Model\\Missing\\Proxy",
        // An interface is never intercepted.
        "Magento\\Catalog\\Api\\Data\\ProductInterface\\Interceptor",
        // No `ProductInterface` in `Model`.
        "Magento\\Catalog\\Model\\ProductExtensionInterface",
        "Magento\\Catalog\\Model\\ProductExtension",
        "Magento\\Catalog\\Model\\ProductProxy",
    ] {
        assert!(backend.find_or_load_class(fqn).is_none(), "{fqn} generated");
    }
}

#[test]
fn nothing_is_generated_outside_magento() {
    let backend = Backend::new_test();
    backend.update_ast("file:///Product.php", MODEL);
    assert!(
        backend
            .find_or_load_class("Magento\\Catalog\\Model\\ProductFactory")
            .is_none()
    );
}

#[test]
fn a_declared_class_wins_over_the_generated_one() {
    let backend = magento();
    backend.update_ast(
        "file:///ProductFactory.php",
        "<?php\nnamespace Magento\\Catalog\\Model;\nclass ProductFactory { public function make(): Product {} }\n",
    );
    let factory = backend
        .find_or_load_class("Magento\\Catalog\\Model\\ProductFactory")
        .unwrap();
    assert!(factory.get_method("make").is_some());
    assert!(factory.get_method("create").is_none());
}

#[test]
fn a_generated_class_follows_its_source() {
    let backend = magento();
    let proxy = || {
        backend
            .find_or_load_class("Magento\\Catalog\\Model\\Product\\Proxy")
            .unwrap()
    };
    assert_eq!(
        proxy().parent_class.as_deref(),
        Some("Magento\\Catalog\\Model\\Product")
    );

    // The class becomes an interface: its proxy implements it instead.
    backend.update_ast(
        "file:///Product.php",
        "<?php\nnamespace Magento\\Catalog\\Model;\ninterface Product { public function getSku(); }\n",
    );
    let proxy = proxy();
    assert_eq!(proxy.parent_class, None);
    assert!(
        proxy
            .interfaces
            .contains(&crate::atom::atom("Magento\\Catalog\\Model\\Product"))
    );

    // And without it, there is none.
    backend.update_ast("file:///Product.php", "<?php\n");
    assert!(
        backend
            .find_or_load_class("Magento\\Catalog\\Model\\Product\\Proxy")
            .is_none()
    );
}

#[test]
fn generated_code_is_left_out_of_the_class_index() {
    let root = std::path::Path::new("/store");
    let mut classmap = HashMap::from([
        (
            "Acme\\Shop\\Model\\CartFactory".to_string(),
            root.join("generated/code/Acme/Shop/Model/CartFactory.php"),
        ),
        (
            "Acme\\Shop\\Model\\Cart".to_string(),
            root.join("app/code/Acme/Shop/Model/Cart.php"),
        ),
    ]);
    super::super::drop_generated_code(root, &mut classmap);
    assert_eq!(
        classmap.into_keys().collect::<Vec<_>>(),
        vec!["Acme\\Shop\\Model\\Cart".to_string()]
    );
}
