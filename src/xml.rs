//! Reading XML files.
//!
//! The framework integrations read names out of XML (service definitions,
//! routes, Doctrine, validation and serializer mappings, XLIFF catalogues,
//! Magento's module files) and need to know where in the source each name
//! is written. [`read`] walks a document's elements and text in order, each
//! with its byte range in the source, on `quick-xml`'s event reader.
//!
//! A value is given both ways: decoded (`Terms &amp; conditions` reads as
//! `Terms & conditions`) and by the range of its source text, which is what
//! a span covers. Element names are read without their namespace prefix.
//!
//! The reader stops at the first error, so a document being edited is read
//! up to where it stops being well-formed. A closing tag that does not match
//! the element it closes is not an error.

use std::borrow::Cow;

use quick_xml::events::attributes::Attributes;
use quick_xml::events::{BytesRef, Event};
use quick_xml::{Reader, XmlVersion};

/// Walk the elements and text of an XML document.
pub(crate) fn read(source: &str) -> XmlReader<'_> {
    let mut reader = Reader::from_str(source);
    let config = reader.config_mut();
    config.check_end_names = false;
    config.allow_unmatched_ends = true;
    config.allow_dangling_amp = true;
    XmlReader {
        source,
        reader,
        pending: None,
        done: false,
    }
}

/// The events of an XML document, in source order.  Comments, processing
/// instructions, the XML declaration, and the document type are skipped.
pub(crate) struct XmlReader<'a> {
    source: &'a str,
    reader: Reader<&'a [u8]>,
    /// The event read past the end of a run of text, returned next.
    pending: Option<(Event<'a>, usize, usize)>,
    done: bool,
}

pub(crate) enum XmlEvent<'a> {
    /// An opening tag, or an empty element (`<tag/>`), which has no
    /// [`XmlEvent::End`].
    Start(Element<'a>),
    /// A closing tag, by its name without a prefix.
    End(
        #[cfg_attr(
            not(any(feature = "doctrine", feature = "magento", feature = "symfony")),
            allow(
                dead_code,
                reason = "only Doctrine, Magento and Symfony support read it"
            )
        )]
        &'a str,
    ),
    /// The text between two tags, with its character and entity references
    /// decoded and its CDATA sections read as text.
    Text(
        #[cfg_attr(
            not(any(feature = "magento", feature = "symfony")),
            allow(dead_code, reason = "only Magento and Symfony support read it")
        )]
        XmlValue<'a>,
    ),
}

/// An opening tag.
pub(crate) struct Element<'a> {
    /// The tag's name and attributes, between `<` and `>` (or `/>`).
    tag: &'a str,
    /// Where `tag` starts in the source.
    tag_start: usize,
    name_len: usize,
    /// Whether the element is empty (`<tag/>`), so has no closing tag.
    #[cfg_attr(
        not(any(feature = "doctrine", feature = "magento", feature = "symfony")),
        allow(
            dead_code,
            reason = "only Doctrine, Magento and Symfony support read it"
        )
    )]
    pub(crate) is_empty: bool,
}

/// A decoded value, and the range of the source text it is read from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct XmlValue<'a> {
    pub(crate) value: Cow<'a, str>,
    pub(crate) start: usize,
    pub(crate) end: usize,
}

impl<'a> Element<'a> {
    /// The element's name, without its namespace prefix.
    pub(crate) fn name(&self) -> &'a str {
        let name = &self.tag[..self.name_len];
        name.rsplit_once(':').map_or(name, |(_, local)| local)
    }

    /// Where the element's name is written in the source, without its
    /// namespace prefix.
    #[cfg(feature = "magento")]
    pub(crate) fn name_range(&self) -> (usize, usize) {
        let end = self.tag_start + self.name_len;
        (end - self.name().len(), end)
    }

    /// Where the tag starts in the source: its `<`.
    #[cfg(feature = "magento")]
    pub(crate) fn start(&self) -> usize {
        self.tag_start - 1
    }

    /// Where the tag ends in the source: just past its `>` (or `/>`).
    #[cfg(feature = "magento")]
    pub(crate) fn end(&self) -> usize {
        self.tag_start + self.tag.len() + if self.is_empty { 2 } else { 1 }
    }

    /// The value of the first attribute called any of `names`, compared
    /// without regard to case.
    pub(crate) fn attribute(&self, names: &[&str]) -> Option<XmlValue<'a>> {
        self.attributes()
            .find(|(name, _)| names.iter().any(|want| want.eq_ignore_ascii_case(name)))
            .map(|(_, value)| value)
    }

    /// The element's attributes, in source order, up to the first one that
    /// is not well-formed.
    pub(crate) fn attributes(&self) -> impl Iterator<Item = (&'a str, XmlValue<'a>)> + 'a {
        let tag = self.tag;
        let tag_start = self.tag_start;
        let mut attributes = Attributes::new(tag, self.name_len);
        attributes.with_checks(false);
        attributes.map_while(move |attribute| {
            let attribute = attribute.ok()?;
            let Cow::Borrowed(raw) = attribute.value else {
                return None;
            };
            let start = tag_start + (raw.as_ptr() as usize - tag.as_ptr() as usize);
            let value = attribute
                .normalized_value(XmlVersion::Implicit1_0)
                .unwrap_or(Cow::Borrowed(raw));
            let name = attribute.key.0;
            Some((
                name,
                XmlValue {
                    value,
                    start,
                    end: start + raw.len(),
                },
            ))
        })
    }
}

impl<'a> XmlValue<'a> {
    #[cfg(any(feature = "magento", feature = "symfony"))]
    /// The value without the whitespace around it, unless nothing is left.
    pub(crate) fn trimmed(self, source: &str) -> Option<XmlValue<'a>> {
        let raw = &source[self.start..self.end];
        let start = self.start + (raw.len() - raw.trim_start().len());
        let end = self.start + raw.trim_end().len();
        let value = match self.value {
            Cow::Borrowed(value) => Cow::Borrowed(value.trim()),
            Cow::Owned(value) if value.trim().len() == value.len() => Cow::Owned(value),
            Cow::Owned(value) => Cow::Owned(value.trim().to_string()),
        };
        (!value.is_empty() && start < end).then_some(XmlValue { value, start, end })
    }
}

impl<'a> XmlReader<'a> {
    fn read_event(&mut self) -> Option<(Event<'a>, usize, usize)> {
        if let Some(pending) = self.pending.take() {
            return Some(pending);
        }
        if self.done {
            return None;
        }
        let start = self.reader.buffer_position() as usize;
        match self.reader.read_event() {
            Ok(Event::Eof) | Err(_) => {
                self.done = true;
                None
            }
            Ok(event) => Some((event, start, self.reader.buffer_position() as usize)),
        }
    }

    fn element(&self, tag: &str, start: usize, name_len: usize, is_empty: bool) -> Element<'a> {
        let tag_start = start + 1;
        Element {
            tag: &self.source[tag_start..tag_start + tag.len()],
            tag_start,
            name_len,
            is_empty,
        }
    }
}

impl<'a> Iterator for XmlReader<'a> {
    type Item = XmlEvent<'a>;

    fn next(&mut self) -> Option<XmlEvent<'a>> {
        let mut text: Option<XmlValue<'a>> = None;
        while let Some((event, start, end)) = self.read_event() {
            let piece = match &event {
                Event::Text(_) => Some(Cow::Borrowed(&self.source[start..end])),
                Event::CData(_) => self
                    .source
                    .get(start + "<![CDATA[".len()..end.saturating_sub("]]>".len()))
                    .map(Cow::Borrowed),
                Event::GeneralRef(reference) => {
                    Some(resolve_reference(reference, &self.source[start..end]))
                }
                _ => None,
            };
            if let Some(piece) = piece {
                match &mut text {
                    Some(text) => {
                        text.value.to_mut().push_str(&piece);
                        text.end = end;
                    }
                    None => {
                        text = Some(XmlValue {
                            value: piece,
                            start,
                            end,
                        });
                    }
                }
                continue;
            }
            if let Some(text) = text.take() {
                self.pending = Some((event, start, end));
                return Some(XmlEvent::Text(text));
            }
            match event {
                Event::Start(ref tag) | Event::Empty(ref tag) => {
                    let is_empty = matches!(event, Event::Empty(_));
                    let name_len = tag.name().as_ref().len();
                    return Some(XmlEvent::Start(
                        self.element(tag, start, name_len, is_empty),
                    ));
                }
                Event::End(_) => {
                    let tag = &self.source[start..end];
                    let name = tag
                        .trim_start_matches("</")
                        .trim_end_matches('>')
                        .trim_end();
                    let name = name.rsplit_once(':').map_or(name, |(_, local)| local);
                    return Some(XmlEvent::End(name));
                }
                _ => {}
            }
        }
        text.map(XmlEvent::Text)
    }
}

/// Where a value being typed at a cursor sits in a document that may not
/// be well-formed yet.
#[derive(Debug, PartialEq, Eq)]
#[cfg(feature = "magento")]
pub(crate) enum TypingSite<'a> {
    /// Inside the quotes of an attribute of an opening tag.
    Attribute {
        element: &'a str,
        attribute: &'a str,
        /// Where the value starts: just past its opening quote.
        start: usize,
    },
    /// In the text after an opening tag, before any other tag.
    Text {
        element: &'a str,
        /// The opening tag, between `<` and `>`.
        tag: &'a str,
        /// Where the text starts, past the whitespace before it.
        start: usize,
    },
}

/// Where the cursor at byte `cursor` of `content` is typing a value: in an
/// attribute's quotes or in an element's text.  Element and attribute
/// names are read as written, with their prefixes.
#[cfg(feature = "magento")]
pub(crate) fn typing_site(content: &str, cursor: usize) -> Option<TypingSite<'_>> {
    let before = content.get(..cursor)?;
    let tag_at = before.rfind('<')?;
    let inside = &before[tag_at + 1..];
    // The quote that opens the value the cursor is in, if any.  A `>` in a
    // quoted value does not end the tag.
    let mut open: Option<(char, usize)> = None;
    let mut tag_end = None;
    for (at, c) in inside.char_indices() {
        match open {
            Some((quote, _)) if c == quote => open = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => open = Some((c, at)),
            None if c == '>' => {
                tag_end = Some(at);
                break;
            }
            None => {}
        }
    }
    if let Some(tag_end) = tag_end {
        let tag = &inside[..tag_end];
        if tag.starts_with(['/', '!', '?']) || tag.ends_with('/') {
            return None;
        }
        let typed = &inside[tag_end + 1..];
        return Some(TypingSite::Text {
            element: tag.split_whitespace().next()?,
            tag,
            start: cursor - typed.trim_start().len(),
        });
    }
    let element = inside.split_whitespace().next()?;
    let (_, quote_at) = open?;
    let attribute = inside[..quote_at].trim_end().strip_suffix('=')?.trim_end();
    let attribute = attribute.rsplit(char::is_whitespace).next()?;
    Some(TypingSite::Attribute {
        element,
        attribute,
        start: tag_at + 1 + quote_at + 1,
    })
}

/// The text a character or entity reference stands for, or the reference
/// itself when it names an entity the document would have to declare.
fn resolve_reference<'a>(reference: &BytesRef<'_>, raw: &'a str) -> Cow<'a, str> {
    match reference.resolve_char_ref() {
        Ok(Some(character)) => Cow::Owned(character.to_string()),
        Ok(None) => quick_xml::escape::resolve_predefined_entity(reference)
            .map_or(Cow::Borrowed(raw), Cow::Borrowed),
        Err(_) => Cow::Borrowed(raw),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each event, as text: `<name attr=value@start..end>` for an element,
    /// `</name>` for a closing tag, and `"text"@start..end` for text.
    fn events(source: &str) -> Vec<String> {
        read(source)
            .map(|event| match event {
                XmlEvent::Start(element) => {
                    let mut out = format!("<{}", element.name());
                    for (name, value) in element.attributes() {
                        out.push_str(&format!(
                            " {name}={}@{}..{}",
                            value.value, value.start, value.end
                        ));
                    }
                    out.push_str(if element.is_empty { "/>" } else { ">" });
                    out
                }
                XmlEvent::End(name) => format!("</{name}>"),
                XmlEvent::Text(text) => {
                    format!("{:?}@{}..{}", text.value, text.start, text.end)
                }
            })
            .collect()
    }

    #[test]
    fn elements_attributes_and_text_with_their_ranges() {
        let xml = r#"<?xml version="1.0"?>
<!-- <ignored a="b"/> -->
<r><a id="x" n='y'/>t</r>"#;
        let at = |needle: &str| xml.find(needle).unwrap();
        assert_eq!(
            events(xml),
            vec![
                format!("\"\\n\"@{}..{}", at("?>") + 2, at("?>") + 3),
                format!("\"\\n\"@{}..{}", at("-->") + 3, at("-->") + 4),
                "<r>".to_string(),
                format!(
                    "<a id=x@{}..{} n=y@{}..{}/>",
                    at("x\""),
                    at("x\"") + 1,
                    at("y'"),
                    at("y'") + 1
                ),
                format!("\"t\"@{}..{}", at("t<"), at("t<") + 1),
                "</r>".to_string(),
            ]
        );
    }

    #[test]
    fn a_greater_than_sign_in_an_attribute_does_not_end_the_tag() {
        let xml = r#"<route id="search" condition="a > 1" path="/s"/>"#;
        let route = read(xml)
            .find_map(|event| match event {
                XmlEvent::Start(element) => Some(element),
                _ => None,
            })
            .unwrap();
        assert_eq!(route.attribute(&["path"]).unwrap().value, "/s");
    }

    #[test]
    fn references_and_cdata_are_decoded() {
        let xml = "<u resname=\"Terms &amp; conditions\"><s>A &amp; B &#x41;<![CDATA[<c>]]> &nbsp;</s></u>";
        let mut reader = read(xml);
        let Some(XmlEvent::Start(unit)) = reader.next() else {
            panic!("no unit");
        };
        let name = unit.attribute(&["RESNAME"]).unwrap();
        assert_eq!(name.value, "Terms & conditions");
        assert_eq!(&xml[name.start..name.end], "Terms &amp; conditions");
        assert!(matches!(reader.next(), Some(XmlEvent::Start(_))));
        let Some(XmlEvent::Text(text)) = reader.next() else {
            panic!("no text");
        };
        assert_eq!(text.value, "A & B A<c> &nbsp;");
        assert_eq!(
            &xml[text.start..text.end],
            "A &amp; B &#x41;<![CDATA[<c>]]> &nbsp;"
        );
    }

    #[test]
    fn prefixes_are_dropped_from_element_names() {
        assert_eq!(
            events("<framework:messenger><framework:bus name=\"b\"/></framework:messenger>"),
            vec!["<messenger>", "<bus name=b@42..43/>", "</messenger>"]
        );
    }

    #[test]
    fn the_document_is_read_up_to_its_first_error() {
        assert_eq!(
            events("<a><b x=\"1\"/></c><d y=\"2"),
            vec!["<a>", "<b x=1@9..10/>", "</c>"]
        );
    }

    #[cfg(feature = "magento")]
    #[test]
    fn the_value_being_typed_is_found_in_attributes_and_text() {
        fn at_end(xml: &str) -> Option<TypingSite<'_>> {
            typing_site(xml, xml.len())
        }
        assert_eq!(
            at_end(r#"<a><add id="x" resource="Acme_"#),
            Some(TypingSite::Attribute {
                element: "add",
                attribute: "resource",
                start: 25,
            })
        );
        assert_eq!(
            at_end("<a><resource id='x'>  Acme_"),
            Some(TypingSite::Text {
                element: "resource",
                tag: "resource id='x'",
                start: 22,
            })
        );
        assert_eq!(
            at_end(r#"<a b="c > d">e"#),
            Some(TypingSite::Text {
                element: "a",
                tag: r#"a b="c > d""#,
                start: 13,
            })
        );
        // Not in a value.
        assert_eq!(at_end(r#"<add id="x" "#), None);
        assert_eq!(at_end("<a/>x"), None);
        assert_eq!(at_end("<a></a>x"), None);
    }

    #[cfg(any(feature = "magento", feature = "symfony"))]
    #[test]
    fn trimmed_text_keeps_its_source_range() {
        let xml = "<s>  a &amp; b \n</s>";
        let text = read(xml)
            .find_map(|event| match event {
                XmlEvent::Text(text) => Some(text),
                _ => None,
            })
            .unwrap()
            .trimmed(xml)
            .unwrap();
        assert_eq!(text.value, "a & b");
        assert_eq!(&xml[text.start..text.end], "a &amp; b");
    }
}
