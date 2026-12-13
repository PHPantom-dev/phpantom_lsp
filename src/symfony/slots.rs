//! The places in Symfony's YAML and XML configuration that hold a name.

use crate::symbol_map::{StringKeyKind, SymbolKind, SymbolSpan};

/// The two formats Symfony's configuration is read from as text.
pub(crate) enum ConfigFormat {
    Yaml,
    Xml,
}

/// The format of the configuration file at `uri`, by its extension.
pub(crate) fn config_format(uri: &str) -> Option<ConfigFormat> {
    let path = uri
        .split(['?', '#'])
        .next()
        .unwrap_or(uri)
        .to_ascii_lowercase();
    let path = path.strip_suffix(".dist").unwrap_or(&path);
    if path.ends_with(".yaml") || path.ends_with(".yml") {
        Some(ConfigFormat::Yaml)
    } else if path.ends_with(".xml") {
        Some(ConfigFormat::Xml)
    } else {
        None
    }
}

/// A place in a configuration file that holds a name: the content range of
/// the value, which is empty while the name is still being typed, so that
/// completion and the symbol map read the file the same way.
pub(crate) struct NameSlot {
    pub kind: StringKeyKind,
    pub start: usize,
    pub end: usize,
    pub is_write: bool,
}

/// The spans the `slots` of `content` that hold a name make.
pub(crate) fn slot_spans(content: &str, slots: Vec<NameSlot>) -> Vec<SymbolSpan> {
    slots
        .into_iter()
        .filter(|slot| slot.start < slot.end)
        .filter_map(|slot| {
            Some(SymbolSpan {
                start: slot.start as u32,
                end: slot.end as u32,
                kind: SymbolKind::StringKey {
                    kind: slot.kind,
                    key: content.get(slot.start..slot.end)?.to_string(),
                    is_write: slot.is_write,
                    is_optional: false,
                },
            })
        })
        .collect()
}
