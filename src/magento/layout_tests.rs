use super::*;
use crate::magento::{Module, Theme};

const CART: &str = "Acme\\Shop\\Block\\Cart";
const SUMMARY: &str = "Acme\\Shop\\Block\\Summary";

fn components() -> MagentoComponents {
    let theme = |name: &str, parent: Option<&str>| Theme {
        name: name.to_string(),
        area: Area::Frontend,
        dir: PathBuf::from(format!("/t/{name}")),
        parent: parent.map(str::to_string),
    };
    MagentoComponents {
        modules: vec![Module {
            name: "Acme_Shop".to_string(),
            dir: PathBuf::from("/m/Acme_Shop"),
        }],
        themes: vec![
            theme("frontend/Acme/blue", Some("frontend/Acme/plain")),
            theme("frontend/Acme/plain", None),
            theme("frontend/Acme/red", None),
        ],
    }
}

fn source(area: Area, theme: Option<&str>, xml: &str) -> LayoutSource {
    LayoutSource {
        area,
        theme: theme.map(str::to_string),
        file: Arc::new(read_layout_file(xml)),
        uri: String::new(),
        handle: None,
        replaced_in: Vec::new(),
    }
}

fn template(area: Area, path: &str) -> TemplateFile {
    TemplateFile {
        module: "Acme_Shop".to_string(),
        path: path.to_string(),
        area,
        theme: None,
    }
}

fn classes(
    template: &TemplateFile,
    sources: &[LayoutSource],
    php: &[(String, String)],
) -> Vec<String> {
    rendering_classes(template, &components(), sources, php, |_, _| None)
}

#[test]
fn blocks_references_actions_and_arguments_are_read() {
    let xml = r#"<page>
    <body>
        <referenceContainer name="content">
            <block class="\Acme\Shop\Block\Cart" name="acme.cart" template="Acme_Shop::cart.phtml">
                <arguments>
                    <argument name="template" xsi:type="string">Acme_Shop::cart/argument.phtml</argument>
                    <argument name="items" xsi:type="array">
                        <item name="template" xsi:type="string">Acme_Shop::not-a-template.phtml</item>
                    </argument>
                </arguments>
                <block name="acme.cart.items"/>
            </block>
        </referenceContainer>
        <referenceBlock name="acme.cart.items">
            <action method="setTemplate">
                <argument name="template" xsi:type="string"> items.phtml </argument>
            </action>
            <action method="setTitle"><argument name="title" xsi:type="string">x.phtml</argument></action>
        </referenceBlock>
    </body>
</page>"#;
    let file = read_layout_file(xml);
    type Read<'a> = (Option<&'a str>, Option<&'a str>, Vec<&'a str>, bool);
    let blocks: Vec<Read<'_>> = file
        .blocks
        .iter()
        .map(|block| {
            (
                block.name.as_deref(),
                block.class.as_deref(),
                block
                    .templates
                    .iter()
                    .map(|template| template.name.as_str())
                    .collect(),
                block.reference,
            )
        })
        .collect();
    assert_eq!(
        blocks,
        vec![
            (
                Some("acme.cart"),
                Some(CART),
                vec!["Acme_Shop::cart.phtml", "Acme_Shop::cart/argument.phtml"],
                false,
            ),
            (Some("acme.cart.items"), None, vec![], false),
            (Some("acme.cart.items"), None, vec!["items.phtml"], true),
        ]
    );
    // Each template is kept with where its name is written.
    let argument = &file.blocks[0].templates[1];
    assert_eq!(
        &xml[argument.start as usize..argument.end as usize],
        "Acme_Shop::cart/argument.phtml"
    );
    let action = &file.blocks[2].templates[0];
    assert_eq!(
        &xml[action.start as usize..action.end as usize],
        "items.phtml"
    );
}

#[test]
fn a_blocks_php_names_its_templates() {
    let php = r#"<?php
namespace Acme\Shop\Block;

class Cart extends \Magento\Framework\View\Element\Template
{
    protected $_template = 'Acme_Shop::cart.phtml';

    protected function _prepareLayout()
    {
        if ($this->_template == 'x.phtml') {
            $this->setTemplate('cart/empty.phtml');
        }
        $this->setTemplate($this->getData('template'));
        $other->setTemplate('other.phtml');
    }
}
"#;
    assert_eq!(
        block_templates(php),
        vec![
            (CART.to_string(), "Acme_Shop::cart.phtml".to_string()),
            (CART.to_string(), "cart/empty.phtml".to_string()),
        ]
    );
    assert!(block_templates("<?php\nclass Plain {}\n").is_empty());
}

#[test]
fn a_template_written_without_its_module_is_the_block_classes() {
    assert_eq!(block_module(CART).as_deref(), Some("Acme_Shop"));
    assert_eq!(block_module(TEMPLATE_BLOCK), None);
    let cart = template(Area::Frontend, "cart.phtml");
    assert!(cart.is_named_by("Acme_Shop::cart.phtml", TEMPLATE_BLOCK));
    assert!(cart.is_named_by("cart.phtml", CART));
    assert!(!cart.is_named_by("cart.phtml", TEMPLATE_BLOCK));
    assert!(!cart.is_named_by("cart.phtml", "Acme\\Other\\Block\\Cart"));
    assert!(!cart.is_named_by("Acme_Other::cart.phtml", CART));
}

#[test]
fn the_layouts_of_the_areas_a_template_serves_type_its_block() {
    let frontend = source(
        Area::Frontend,
        None,
        r#"<page><body>
            <block class="Acme\Shop\Block\Cart" name="acme.cart" template="cart.phtml"/>
            <block name="acme.plain" template="Acme_Shop::plain.phtml"/>
        </body></page>"#,
    );
    let admin = source(
        Area::Adminhtml,
        None,
        r#"<page><body><block class="Acme\Shop\Block\Summary" name="acme.summary" template="Acme_Shop::cart.phtml"/></body></page>"#,
    );
    let sources = [frontend, admin];

    assert_eq!(
        classes(&template(Area::Frontend, "cart.phtml"), &sources, &[]),
        vec![CART]
    );
    assert_eq!(
        classes(&template(Area::Adminhtml, "cart.phtml"), &sources, &[]),
        vec![SUMMARY]
    );
    // A template of `view/base` is rendered in every area.
    assert_eq!(
        classes(&template(Area::Base, "cart.phtml"), &sources, &[]),
        vec![CART, SUMMARY]
    );
    // A block that names no class is a `Template`.
    assert_eq!(
        classes(&template(Area::Frontend, "plain.phtml"), &sources, &[]),
        vec![TEMPLATE_BLOCK]
    );
    assert!(classes(&template(Area::Frontend, "none.phtml"), &sources, &[]).is_empty());
}

#[test]
fn a_reference_changes_the_template_or_class_of_the_block_it_names() {
    let sources = [
        source(
            Area::Frontend,
            None,
            r#"<page><body><block class="Acme\Shop\Block\Cart" name="acme.cart" template="Acme_Shop::cart.phtml"/></body></page>"#,
        ),
        source(
            Area::Frontend,
            None,
            r#"<page><body>
                <referenceBlock name="acme.cart" template="Acme_Shop::cart/compact.phtml"/>
                <referenceBlock name="acme.cart" class="Acme\Shop\Block\Summary"/>
                <referenceBlock name="acme.missing" class="Acme\Shop\Block\Summary" template="Acme_Shop::missing.phtml"/>
            </body></page>"#,
        ),
    ];
    assert_eq!(
        classes(
            &template(Area::Frontend, "cart/compact.phtml"),
            &sources,
            &[]
        ),
        vec![CART, SUMMARY]
    );
    assert_eq!(
        classes(&template(Area::Frontend, "cart.phtml"), &sources, &[]),
        vec![CART, SUMMARY]
    );
    // A block nothing declares is never made.
    assert!(classes(&template(Area::Frontend, "missing.phtml"), &sources, &[]).is_empty());
}

#[test]
fn a_themes_layouts_apply_to_the_themes_that_inherit_it() {
    let sources = [
        source(
            Area::Frontend,
            Some("frontend/Acme/plain"),
            r#"<page><body><block class="Acme\Shop\Block\Cart" name="a" template="Acme_Shop::cart.phtml"/></body></page>"#,
        ),
        source(
            Area::Frontend,
            Some("frontend/Acme/red"),
            r#"<page><body><block class="Acme\Shop\Block\Summary" name="b" template="Acme_Shop::cart.phtml"/></body></page>"#,
        ),
    ];
    let in_theme = |theme: &str| TemplateFile {
        theme: Some(theme.to_string()),
        ..template(Area::Frontend, "cart.phtml")
    };
    // `blue` inherits `plain`, so `plain`'s layout is loaded where `blue`'s
    // version renders; `red` is unrelated.
    assert_eq!(
        classes(&in_theme("frontend/Acme/blue"), &sources, &[]),
        vec![CART]
    );
    assert_eq!(
        classes(&in_theme("frontend/Acme/red"), &sources, &[]),
        vec![SUMMARY]
    );
    // The module's version renders under every theme.
    assert_eq!(
        classes(&template(Area::Frontend, "cart.phtml"), &sources, &[]),
        vec![CART, SUMMARY]
    );
}

#[test]
fn an_override_replaces_the_file_in_its_theme_and_the_themes_inheriting_it() {
    let replaced = |theme: &str| LayoutSource {
        replaced_in: vec![theme.to_string()],
        ..source(
            Area::Frontend,
            None,
            r#"<page><body><block class="Acme\Shop\Block\Cart" name="a" template="Acme_Shop::cart.phtml"/></body></page>"#,
        )
    };
    let in_theme = |theme: &str| TemplateFile {
        theme: Some(theme.to_string()),
        ..template(Area::Frontend, "cart.phtml")
    };
    // `plain` and `blue`, which inherits it, load `plain`'s override instead
    // of the module's file.
    let sources = [replaced("frontend/Acme/plain")];
    assert!(classes(&in_theme("frontend/Acme/plain"), &sources, &[]).is_empty());
    assert!(classes(&in_theme("frontend/Acme/blue"), &sources, &[]).is_empty());
    // `red` still loads it, so the module's version is still rendered by it.
    assert_eq!(
        classes(&template(Area::Frontend, "cart.phtml"), &sources, &[]),
        vec![CART]
    );
    // An override in `blue` leaves `plain` loading the module's file.
    let sources = [replaced("frontend/Acme/blue")];
    assert_eq!(
        classes(&in_theme("frontend/Acme/plain"), &sources, &[]),
        vec![CART]
    );
    assert!(classes(&in_theme("frontend/Acme/blue"), &sources, &[]).is_empty());
}

#[test]
fn the_php_of_a_block_names_its_template_and_virtual_types_are_their_class() {
    let php = [(SUMMARY.to_string(), "summary.phtml".to_string())];
    let sources = [source(
        Area::Frontend,
        None,
        r#"<page><body><block class="acmeCartBlock" name="a" template="Acme_Shop::summary.phtml"/></body></page>"#,
    )];
    let resolved = rendering_classes(
        &template(Area::Frontend, "summary.phtml"),
        &components(),
        &sources,
        &php,
        |name, area| {
            assert_eq!(area, Some(Area::Frontend));
            (name == "acmeCartBlock").then(|| CART.to_string())
        },
    );
    assert_eq!(resolved, vec![CART, SUMMARY]);
}

#[test]
fn a_template_too_many_blocks_render_stays_a_template() {
    let blocks: String = (0..=MAX_BLOCK_CLASSES)
        .map(|at| {
            format!(r#"<block class="Acme\Shop\Block\B{at}" name="b{at}" template="Acme_Shop::generic.phtml"/>"#)
        })
        .collect();
    let sources = [source(
        Area::Frontend,
        None,
        &format!("<page><body>{blocks}</body></page>"),
    )];
    assert_eq!(
        classes(&template(Area::Frontend, "generic.phtml"), &sources, &[]),
        vec![TEMPLATE_BLOCK]
    );
}

fn arguments(template: &TemplateFile, sources: &[LayoutSource]) -> Vec<(String, String)> {
    rendering(template, &components(), sources, &[], |name, _| {
        (name == "acmeCartModel").then(|| "Acme\\Shop\\ViewModel\\Cart".to_string())
    })
    .arguments
    .into_iter()
    .map(|(name, ty)| (name, ty.to_string()))
    .collect()
}

#[test]
fn a_blocks_arguments_are_read_with_their_type() {
    let file = read_layout_file(
        r#"<page><body><block name="a" template="Acme_Shop::cart.phtml">
            <arguments>
                <argument name="view_model" xsi:type="object"> \Acme\Shop\ViewModel\Cart </argument>
                <argument name="label" xsi:type="string">Cart</argument>
                <argument name="link" xsi:type="url" path="checkout"/>
                <argument name="visible" xsi:type="boolean">true</argument>
                <argument name="limit" xsi:type="number">5</argument>
                <argument name="nothing" xsi:type="null"/>
                <argument name="items" xsi:type="array">
                    <item name="a" xsi:type="object">Acme\Shop\Other</item>
                </argument>
                <argument name="helped" xsi:type="helper" helper="Acme\Shop\Helper::get"/>
                <argument xsi:type="string">no name</argument>
            </arguments>
        </block></body></page>"#,
    );
    let read: Vec<(&str, &ArgumentValue)> = file.blocks[0]
        .arguments
        .iter()
        .map(|argument| (argument.name.as_str(), &argument.value))
        .collect();
    assert_eq!(
        read,
        vec![
            (
                "view_model",
                &ArgumentValue::Object("Acme\\Shop\\ViewModel\\Cart".to_string())
            ),
            ("label", &ArgumentValue::String),
            ("link", &ArgumentValue::String),
            ("visible", &ArgumentValue::Boolean),
            ("limit", &ArgumentValue::Number),
            ("nothing", &ArgumentValue::Null),
            ("items", &ArgumentValue::Array),
            ("helped", &ArgumentValue::Other),
        ]
    );
}

#[test]
fn the_arguments_of_the_blocks_that_render_a_template_type_its_data() {
    let sources = [
        source(
            Area::Frontend,
            None,
            r#"<page><body>
                <block class="Acme\Shop\Block\Cart" name="acme.cart" template="Acme_Shop::cart.phtml">
                    <arguments>
                        <argument name="view_model" xsi:type="object">acmeCartModel</argument>
                        <argument name="label" xsi:type="string">Cart</argument>
                    </arguments>
                </block>
                <block class="Acme\Shop\Block\Summary" name="acme.summary" template="Acme_Shop::summary.phtml">
                    <arguments>
                        <argument name="unrelated" xsi:type="string">x</argument>
                    </arguments>
                </block>
            </body></page>"#,
        ),
        source(
            Area::Frontend,
            None,
            r#"<page><body>
                <referenceBlock name="acme.cart">
                    <arguments><argument name="label" xsi:type="boolean">false</argument></arguments>
                </referenceBlock>
                <block name="acme.cart.compact" template="Acme_Shop::cart.phtml">
                    <arguments><argument name="label" xsi:type="string">Compact</argument></arguments>
                </block>
            </body></page>"#,
        ),
    ];
    assert_eq!(
        arguments(&template(Area::Frontend, "cart.phtml"), &sources),
        vec![
            // Given only to `acme.cart`, so `null` on `acme.cart.compact`.
            (
                "view_model".to_string(),
                "Acme\\Shop\\ViewModel\\Cart|null".to_string()
            ),
            // A reference to `acme.cart` gives it another value.
            ("label".to_string(), "string|bool".to_string()),
        ]
    );
}

#[test]
fn a_block_whose_class_names_the_template_gives_it_its_arguments() {
    let php = [(SUMMARY.to_string(), "summary.phtml".to_string())];
    let sources = [source(
        Area::Frontend,
        None,
        r#"<page><body>
            <block class="Acme\Shop\Block\Summary" name="acme.summary">
                <arguments><argument name="limit" xsi:type="number">3</argument></arguments>
            </block>
            <block class="Acme\Shop\Block\Summary" name="acme.summary.other" template="Acme_Shop::other.phtml">
                <arguments><argument name="other" xsi:type="number">3</argument></arguments>
            </block>
        </body></page>"#,
    )];
    let rendered = rendering(
        &template(Area::Frontend, "summary.phtml"),
        &components(),
        &sources,
        &php,
        |_, _| None,
    );
    assert_eq!(rendered.classes, vec![SUMMARY]);
    assert_eq!(
        rendered.arguments,
        vec![("limit".to_string(), PhpType::numeric_string())]
    );
}

/// A template's rendering is kept without holding on to the configuration
/// it was worked out from, and is forgotten when the template changes.
#[tokio::test]
async fn a_kept_rendering_holds_neither_the_configuration_nor_a_changed_template() {
    use crate::test_fixtures::write_file_at;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write_file_at(
        root,
        "composer.json",
        r#"{"require": {"magento/framework": "*"}}"#,
    );
    write_file_at(root, "app/etc/di.xml", "<config/>\n");
    write_file_at(
        root,
        "app/code/Acme/Shop/registration.php",
        "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::MODULE, 'Acme_Shop', __DIR__);\n",
    );
    write_file_at(
        root,
        "app/code/Acme/Shop/view/frontend/layout/default.xml",
        r#"<page><body><block class="Acme\Shop\Block\Cart" name="acme.cart" template="Acme_Shop::cart.phtml"/></body></page>"#,
    );
    let template = write_file_at(
        root,
        "app/code/Acme/Shop/view/frontend/templates/cart.phtml",
        "<?php\n",
    );
    let backend = Backend::new_test();
    *backend.workspace.workspace_root.write() = Some(root.to_path_buf());
    let package = crate::composer::read_composer_package(root);
    backend
        .discover_workspace_symbols(root, Default::default(), package, None)
        .await;
    assert!(backend.is_magento_project());

    assert_eq!(
        backend.magento_template_block_classes(&template).as_deref(),
        Some(&[CART.to_string()][..])
    );
    let di = Arc::downgrade(&backend.magento_di());
    let index = Arc::downgrade(&backend.magento_layout_index());

    let di_xml = crate::util::path_to_uri(&root.join("app/etc/di.xml"));
    let layout =
        crate::util::path_to_uri(&root.join("app/code/Acme/Shop/view/frontend/layout/default.xml"));
    backend.note_magento_component_changes([di_xml.as_str(), layout.as_str()]);
    assert!(di.upgrade().is_none(), "a rendering pins the old di.xml");
    assert!(index.upgrade().is_none(), "a rendering pins the old index");
    assert!(
        backend
            .magento
            .layout
            .renderings
            .lock()
            .contains_key(&template)
    );

    std::fs::remove_file(&template).unwrap();
    let uri = crate::util::path_to_uri(&template);
    backend.note_magento_component_changes([uri.as_str()]);
    assert!(backend.magento.layout.renderings.lock().is_empty());
}

#[test]
fn a_themes_overrides_name_the_files_they_replace() {
    let dir = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(dir.path()).unwrap();
    let files = [
        "module/view/frontend/layout/acme_cart_index.xml",
        "module/view/frontend/layout/unread/acme_cart_index.xml",
        "plain/Acme_Shop/layout/acme_cart_index.xml",
        "blue/Acme_Shop/layout/override/base/acme_cart_index.xml",
        "blue/Acme_Shop/layout/override/theme/Acme/plain/acme_cart_index.xml",
    ];
    for file in files {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "<page/>\n").unwrap();
    }
    let theme = |name: &str, dir: &str, parent: Option<&str>| Theme {
        name: name.to_string(),
        area: Area::Frontend,
        dir: root.join(dir),
        parent: parent.map(str::to_string),
    };
    let components = MagentoComponents {
        modules: vec![Module {
            name: "Acme_Shop".to_string(),
            dir: root.join("module"),
        }],
        themes: vec![
            theme("frontend/Acme/blue", "blue", Some("frontend/Acme/plain")),
            theme("frontend/Acme/plain", "plain", None),
        ],
    };
    let relative = |path: &Path| {
        path.strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/")
    };
    let mut read: Vec<(String, Option<String>, Option<String>)> = layout_paths(&components)
        .into_iter()
        .map(|layout| {
            (
                relative(&layout.path),
                layout.theme,
                layout.replaces.as_deref().map(relative),
            )
        })
        .collect();
    read.sort();
    let blue = Some("frontend/Acme/blue".to_string());
    assert_eq!(
        read,
        vec![
            (
                files[3].to_string(),
                blue.clone(),
                Some(files[0].to_string())
            ),
            (files[4].to_string(), blue, Some(files[2].to_string())),
            (files[0].to_string(), None, None),
            (
                files[2].to_string(),
                Some("frontend/Acme/plain".to_string()),
                None
            ),
        ]
    );
}

#[test]
fn a_layout_is_offered_to_the_themes_that_load_it() {
    let dir = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(dir.path()).unwrap();
    let files = [
        "module/view/frontend/layout/acme_cart_index.xml",
        "module/view/base/layout/default.xml",
        "plain/Acme_Shop/layout/acme_cart_index.xml",
        "red/Acme_Shop/layout/override/base/acme_cart_index.xml",
    ];
    for file in files {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "<page/>\n").unwrap();
    }
    let theme = |name: &str, area: Area, parent: Option<&str>| Theme {
        name: name.to_string(),
        area,
        dir: root.join(name.rsplit('/').next().unwrap()),
        parent: parent.map(str::to_string),
    };
    let components = MagentoComponents {
        modules: vec![Module {
            name: "Acme_Shop".to_string(),
            dir: root.join("module"),
        }],
        themes: vec![
            theme("adminhtml/Acme/admin", Area::Adminhtml, None),
            theme(
                "frontend/Acme/blue",
                Area::Frontend,
                Some("frontend/Acme/plain"),
            ),
            theme("frontend/Acme/plain", Area::Frontend, None),
            theme("frontend/Acme/red", Area::Frontend, None),
            theme("frontend/Vendor/theirs", Area::Frontend, None),
        ],
    };
    let is_own = |dir: &Path| !dir.ends_with("theirs");
    let relative = |path: &Path| {
        path.strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/")
    };
    let offered = |file: &str| -> Vec<(String, String, Option<String>)> {
        layout_overrides(&root.join(file), &components, is_own)
            .into_iter()
            .map(|offer| {
                (
                    offer.theme,
                    relative(&offer.extended),
                    offer.overridden.as_deref().map(relative),
                )
            })
            .collect()
    };
    // `plain` extends the module's file and `red` overrides it.
    assert_eq!(
        offered(files[0]),
        vec![(
            "frontend/Acme/blue".to_string(),
            "blue/Acme_Shop/layout/acme_cart_index.xml".to_string(),
            Some("blue/Acme_Shop/layout/override/base/acme_cart_index.xml".to_string()),
        )]
    );
    // A `view/base` file is offered to every area, to extend only.
    let themes: Vec<(String, Option<String>)> = offered(files[1])
        .into_iter()
        .map(|(theme, _, overridden)| (theme, overridden))
        .collect();
    assert_eq!(
        themes,
        vec![
            ("adminhtml/Acme/admin".to_string(), None),
            ("frontend/Acme/blue".to_string(), None),
            ("frontend/Acme/plain".to_string(), None),
            ("frontend/Acme/red".to_string(), None),
        ]
    );
    // A theme's file is offered to the themes inheriting from it.
    assert_eq!(
        offered(files[2]),
        vec![(
            "frontend/Acme/blue".to_string(),
            "blue/Acme_Shop/layout/acme_cart_index.xml".to_string(),
            Some("blue/Acme_Shop/layout/override/theme/Acme/plain/acme_cart_index.xml".to_string()),
        )]
    );
    // An override is no file to extend.
    assert!(offered(files[3]).is_empty());
}

#[tokio::test]
async fn a_themes_override_replaces_the_blocks_of_the_file_it_overrides() {
    use crate::test_fixtures::write_file_at;

    let registration = |kind: &str, name: &str| {
        format!(
            "<?php\nuse Magento\\Framework\\Component\\ComponentRegistrar;\nComponentRegistrar::register(ComponentRegistrar::{kind}, '{name}', __DIR__);\n"
        )
    };
    let store = |overridden_in: &[&str]| {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write_file_at(
            root,
            "composer.json",
            r#"{"require": {"magento/framework": "*"}}"#,
        );
        write_file_at(
            root,
            "app/code/Acme/Shop/registration.php",
            &registration("MODULE", "Acme_Shop"),
        );
        for theme in ["plain", "red"] {
            write_file_at(
                root,
                &format!("app/design/frontend/Acme/{theme}/registration.php"),
                &registration("THEME", &format!("frontend/Acme/{theme}")),
            );
        }
        for theme in overridden_in {
            write_file_at(
                root,
                &format!(
                    "app/design/frontend/Acme/{theme}/Acme_Shop/layout/override/base/default.xml"
                ),
                "<page><body/></page>",
            );
        }
        write_file_at(
            root,
            "app/code/Acme/Shop/view/frontend/layout/default.xml",
            r#"<page><body><block class="Acme\Shop\Block\Cart" name="acme.cart" template="Acme_Shop::cart.phtml"/></body></page>"#,
        );
        let template = write_file_at(
            root,
            "app/code/Acme/Shop/view/frontend/templates/cart.phtml",
            "<?php\n",
        );
        (dir, template)
    };
    let classes = async |overridden_in: &[&str]| {
        let (dir, template) = store(overridden_in);
        let root = dir.path();
        let backend = Backend::new_test();
        *backend.workspace.workspace_root.write() = Some(root.to_path_buf());
        let package = crate::composer::read_composer_package(root);
        backend
            .discover_workspace_symbols(root, Default::default(), package, None)
            .await;
        let rendering = backend
            .magento_template_block_classes(&template)
            .map(|classes| classes.to_vec());
        let named = backend
            .magento_layout_names()
            .block_classes("acme.cart")
            .map(<[String]>::to_vec);
        (rendering, named)
    };
    // `red` still loads the module's file.
    let cart = Some(vec![CART.to_string()]);
    assert_eq!(classes(&["plain"]).await, (cart.clone(), cart));
    // Neither theme does.
    assert_eq!(classes(&["plain", "red"]).await, (None, None));
}

/// What was read from a file before it changed is not kept after it.
#[test]
fn a_file_that_changes_while_it_is_read_is_read_again() {
    use crate::test_fixtures::write_file_at;

    let dir = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(dir.path()).unwrap();
    let path = write_file_at(&root, "Acme/Shop/Block/Cart.php", "<?php\n");
    let uri = crate::util::path_to_uri(&path);
    let backend = Backend::new_test();
    backend.mark_magento_project();
    let blocks = &backend.magento.layout.blocks;
    let old: BlockTemplates = vec![(CART.to_string(), "old.phtml".to_string())].into();
    let read = |change: &dyn Fn()| {
        backend
            .magento_view_file(blocks, &path, |_| {
                change();
                Arc::clone(&old)
            })
            .unwrap()
    };

    read(&|| backend.note_magento_layout_change(&uri));
    assert!(blocks.read().is_empty());

    // An edit that leaves the block naming no template wins over the read.
    let named = read(&|| backend.note_magento_block_source(&uri, "<?php\n"));
    assert!(named.is_empty());
    assert!(blocks.read().get(&path).unwrap().is_empty());
}
