use super::*;
use crate::magento::layout::read_layout_file;

const LAYOUT: &str = r#"<page>
    <update handle="acme_cart_compact"/>
    <body>
        <referenceContainer name="content">
            <block class="Acme\Shop\Block\Cart" name="acme.cart" as="cart" before="-">
                <block name="acme.cart.totals" after="acme.cart.items"/>
            </block>
            <container name="acme.extra"/>
        </referenceContainer>
        <referenceBlock name="page.title" remove="true"/>
        <move element="acme.cart.totals" destination="sidebar" as="totals" after="*"/>
    </body>
</page>"#;

/// The names `xml` writes: kind, name, whether declared, the element of an
/// alias, and whether it is implicit.
fn names(xml: &str) -> Vec<(LayoutNameKind, String, bool, Option<String>, bool)> {
    read_layout_file(xml)
        .names
        .into_iter()
        .map(|name| {
            assert_eq!(
                &xml[name.start as usize..name.end as usize],
                name.name,
                "the range spells the name"
            );
            (
                name.kind,
                name.name,
                name.declares,
                name.element,
                name.implicit,
            )
        })
        .collect()
}

#[test]
fn reads_the_names_a_layout_writes() {
    use LayoutNameKind::{Alias, Block, Handle};
    let some = |name: &str| Some(name.to_string());
    assert_eq!(
        names(LAYOUT),
        vec![
            (Handle, "acme_cart_compact".into(), false, None, false),
            (Block, "content".into(), false, None, false),
            (Block, "acme.cart".into(), true, None, false),
            (Alias, "cart".into(), true, some("acme.cart"), false),
            (Block, "acme.cart.totals".into(), true, None, false),
            (
                Alias,
                "acme.cart.totals".into(),
                true,
                some("acme.cart.totals"),
                true
            ),
            (Block, "acme.cart.items".into(), false, None, false),
            (Block, "acme.extra".into(), true, None, false),
            (Alias, "acme.extra".into(), true, some("acme.extra"), true),
            (Block, "page.title".into(), false, None, false),
            (Block, "acme.cart.totals".into(), false, None, false),
            (Block, "sidebar".into(), false, None, false),
            (
                Alias,
                "totals".into(),
                true,
                some("acme.cart.totals"),
                false
            ),
        ]
    );
}

#[test]
fn spans_leave_out_an_implicit_alias() {
    let spans = layout_name_spans(LAYOUT);
    assert_eq!(spans.len(), 11);
    assert!(spans.iter().any(|span| matches!(
        &span.kind,
        SymbolKind::StringKey { kind: StringKeyKind::MagentoBlock, key, is_write: true, .. }
            if key == "acme.cart"
    )));
}

#[test]
fn finds_the_attribute_being_typed() {
    let at = |xml: &str| layout_name_start(xml, xml.len());
    let typed = |xml: &str, kind| Some((kind, xml.len()));
    for xml in [
        "<referenceBlock name=\"",
        "<move element=\"a\" destination='",
        "<block class=\"X\" after=\"",
    ] {
        assert_eq!(at(xml), typed(xml, LayoutNameKind::Block), "{xml}");
    }
    assert_eq!(
        at("<referenceBlock name=\"page."),
        Some((LayoutNameKind::Block, "<referenceBlock name=\"".len()))
    );
    let xml = "<update handle=\"";
    assert_eq!(at(xml), typed(xml, LayoutNameKind::Handle));
    // A block's own name is a new one.
    assert_eq!(at("<block name=\""), None);
    assert_eq!(at("<referenceBlock name=\"a\" "), None);
}

#[test]
fn block_names_follow_the_schema() {
    assert!(is_valid_block_name("acme.cart-totals_2"));
    assert!(is_valid_block_name("2columns"));
    assert!(!is_valid_block_name(""));
    assert!(!is_valid_block_name(".cart"));
    assert!(!is_valid_block_name("acme cart"));
}
