use super::*;

#[test]
fn a_components_file_is_named_by_its_file_name() {
    let uri = "file:///store/app/code/Acme/Shop/view/adminhtml/ui_component/acme_cart_listing.xml";
    assert!(is_ui_component_uri(uri));
    assert_eq!(component_name(uri), Some("acme_cart_listing"));
    assert!(!is_ui_component_uri(
        "file:///store/app/code/Acme/Shop/view/adminhtml/layout/acme_cart_index.xml"
    ));
}

#[test]
fn a_page_loads_the_files_of_its_area_and_of_base() {
    let file = |path: &str, area| UiComponentFile {
        path: PathBuf::from(path),
        area,
    };
    let mut components = UiComponents::default();
    components.files.insert(
        "acme_cart_listing".to_string(),
        vec![
            file("adminhtml.xml", Area::Adminhtml),
            file("base.xml", Area::Base),
        ],
    );
    let paths = |area| -> Vec<String> {
        components
            .files_for("acme_cart_listing", area)
            .into_iter()
            .map(|file| file.path.to_string_lossy().into_owned())
            .collect()
    };
    assert_eq!(
        paths(Some(Area::Adminhtml)),
        vec!["adminhtml.xml", "base.xml"]
    );
    assert_eq!(paths(Some(Area::Frontend)), vec!["base.xml"]);
    assert_eq!(paths(None), vec!["adminhtml.xml", "base.xml"]);

    components.files.insert(
        "acme_admin_only".to_string(),
        vec![file("adminhtml.xml", Area::Adminhtml)],
    );
    // A page of an area no file serves still leads to the files there are.
    assert_eq!(
        components
            .files_for("acme_admin_only", Some(Area::Frontend))
            .len(),
        1
    );
}
