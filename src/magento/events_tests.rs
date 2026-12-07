use super::*;

#[test]
fn events_and_their_observers_are_read_as_the_converter_reads_them() {
    let xml = r#"<?xml version="1.0"?>
<config>
    <event name="acme_saved">
        <observer name="acme_one" instance="\Acme\Shop\Observer\One"/>
        <observer name="acme_two" instance=" Acme\Shop\Observer\Two " disabled="true"/>
        <observer name="acme_three" disabled="1"/>
        <observer instance="Acme\Shop\Observer\Nameless"/>
        <wrapper><observer name="acme_nested" instance="Acme\Nested"/></wrapper>
    </event>
    <event name="acme_empty"/>
    <event name="">
        <observer name="acme_unnamed_event" instance="Acme\Unnamed"/>
    </event>
</config>
"#;
    let events = read_events(xml);
    let names: Vec<&str> = events.iter().map(|event| event.name.as_str()).collect();
    assert_eq!(names, ["acme_saved", "acme_empty"]);
    assert_eq!(&xml[events[0].start..events[0].end], "acme_saved");

    let observers: Vec<(&str, Option<&str>, bool)> = events[0]
        .observers
        .iter()
        .map(|observer| {
            (
                observer.name.as_str(),
                observer
                    .instance
                    .as_ref()
                    .map(|instance| &xml[instance.start..instance.end]),
                observer.disabled,
            )
        })
        .collect();
    assert_eq!(
        observers,
        [
            ("acme_one", Some("Acme\\Shop\\Observer\\One"), false),
            ("acme_two", Some("Acme\\Shop\\Observer\\Two"), true),
            // Magento only takes `true` as disabling.
            ("acme_three", None, false),
        ]
    );
}

#[test]
fn every_event_declares_its_name_and_its_observers_theirs() {
    let xml = r#"<config><event name="a_b"><observer name="o" instance="X\Y"/></event><event name="c"/></config>"#;
    let found = event_spans(xml);
    let spans: Vec<(&str, StringKeyKind, &str, bool)> = found
        .iter()
        .map(|span| {
            let SymbolKind::StringKey {
                kind,
                key,
                is_write,
                ..
            } = &span.kind
            else {
                unreachable!()
            };
            (
                &xml[span.start as usize..span.end as usize],
                *kind,
                key.as_str(),
                *is_write,
            )
        })
        .collect();
    assert_eq!(
        spans,
        [
            ("a_b", StringKeyKind::MagentoEvent, "a_b", true),
            ("c", StringKeyKind::MagentoEvent, "c", true),
            ("o", StringKeyKind::MagentoObserver, "a_b::o", true),
        ]
    );
}

#[test]
fn an_event_name_is_typed_inside_the_name_of_an_event_tag() {
    fn start(xml: &str) -> Option<&str> {
        event_name_start(xml, xml.len()).map(|at| &xml[at..])
    }
    assert_eq!(start(r#"<config><event name="acme_"#), Some("acme_"));
    assert_eq!(start("<event\n    name='"), Some(""));
    assert_eq!(start(r#"<event name="done" "#), None);
    assert_eq!(start(r#"<observer name="acme"#), None);
    assert_eq!(start(r#"<events name="acme"#), None);
    assert_eq!(start(r#"<event name="a"><observer name="b"#), None);
    assert_eq!(start(r#"<event instance="a" rename="b"#), None);
}
