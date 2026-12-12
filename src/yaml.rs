//! Reading YAML files line by line.
//!
//! The framework integrations read names out of YAML configuration
//! (services, routes, translations, Drupal's module files) without parsing
//! it into a tree, so each name keeps its byte offset in the source.

/// `line` without a trailing `# comment`, leaving a `#` inside quotes.
pub(crate) fn content_before_comment(line: &str) -> &str {
    let mut quote = None;
    for (index, byte) in line.bytes().enumerate() {
        match (quote, byte) {
            (None, b'\'' | b'"') => quote = Some(byte),
            (Some(open), _) if byte == open => quote = None,
            (None, b'#') if index == 0 || line.as_bytes()[index - 1].is_ascii_whitespace() => {
                return &line[..index];
            }
            _ => {}
        }
    }
    line
}
