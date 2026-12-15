//! Conversion of HTML `<table>` markup in docblock text to Markdown tables.
//!
//! The PHP manual stubs describe flag sets and option lists as HTML tables,
//! so hover shows them as Markdown tables instead of a line of raw tags.

use std::borrow::Cow;

/// Replace every `<table>` element in `text` with a Markdown table.
///
/// The first row becomes the header row, cell content is reflowed onto one
/// line, and any text between `<table>` and the first row (a caption, with
/// or without `<caption>`) is kept as a line above the table.  Inline tags
/// inside cells are left for the caller's own HTML pass.  A table without
/// a closing `</table>` or without rows is left as it was.  Tag matching is
/// case-insensitive.
pub(crate) fn html_tables_to_markdown(text: &str) -> Cow<'_, str> {
    // Runs on every parameter and return description, so skip the
    // lowercased copy unless a table can be present.
    let has_table = text.match_indices('<').any(|(at, _)| {
        text.as_bytes()
            .get(at + 1..at + 6)
            .is_some_and(|name| name.eq_ignore_ascii_case(b"table"))
    });
    if !has_table {
        return Cow::Borrowed(text);
    }
    // ASCII lowercasing keeps byte offsets, so positions found in `lower`
    // index `text` directly.
    let lower = text.to_ascii_lowercase();
    let mut out = String::new();
    let mut copied = 0;
    let mut next_open = find_open_tag(&lower, 0, "table");
    while let Some(open) = next_open {
        let Some(close) = lower[open.end..].find("</table>").map(|at| open.end + at) else {
            break;
        };
        let after = close + "</table>".len();
        if let Some(table) = render_table(text, &lower, open.end, close) {
            out.push_str(text[copied..open.start].trim_end_matches([' ', '\t']));
            out.push_str("\n\n");
            out.push_str(&table);
            out.push_str("\n\n");
            copied = after;
        }
        next_open = find_open_tag(&lower, after, "table");
    }
    if copied == 0 {
        return Cow::Borrowed(text);
    }
    out.push_str(text[copied..].trim_start_matches([' ', '\t']));
    Cow::Owned(out)
}

/// Byte range of an opening tag: `start` at its `<`, `end` past its `>`.
#[derive(Clone, Copy)]
struct OpenTag {
    start: usize,
    end: usize,
}

/// Find the next opening tag named `name` (`<name>` or `<name attr…>`) in
/// `lower` at or after `from`, without matching longer names (`<th` must
/// not match `<thead>`).
fn find_open_tag(lower: &str, from: usize, name: &str) -> Option<OpenTag> {
    let bytes = lower.as_bytes();
    let mut search = from;
    while let Some(at) = lower[search..].find('<').map(|at| search + at) {
        let name_end = at + 1 + name.len();
        if lower[at + 1..].starts_with(name)
            && bytes
                .get(name_end)
                .is_some_and(|b| *b == b'>' || b.is_ascii_whitespace())
            && let Some(gt) = lower[name_end..].find('>')
        {
            return Some(OpenTag {
                start: at,
                end: name_end + gt + 1,
            });
        }
        search = at + 1;
    }
    None
}

/// Render the body of one table (`text[body_start..body_end]`, between its
/// opening and closing tags) as Markdown, or `None` when it has no rows.
fn render_table(text: &str, lower: &str, body_start: usize, body_end: usize) -> Option<String> {
    let first_row = find_open_tag(lower, body_start, "tr").filter(|tr| tr.start < body_end)?;

    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row = Some(first_row);
    while let Some(tr) = row {
        let next_row = find_open_tag(lower, tr.end, "tr").filter(|next| next.start < body_end);
        let row_end = next_row.as_ref().map_or(body_end, |next| next.start);
        let row_end = lower[tr.end..row_end]
            .find("</tr>")
            .map_or(row_end, |at| tr.end + at);
        let cells = row_cells(text, lower, tr.end, row_end);
        if !cells.is_empty() {
            rows.push(cells);
        }
        row = next_row;
    }
    let columns = rows.iter().map(Vec::len).max()?;

    let mut out = String::new();
    let caption = cell_text(&text[body_start..first_row.start]);
    if !caption.is_empty() {
        out.push_str(&caption);
        out.push_str("\n\n");
    }
    for (index, cells) in rows.iter().enumerate() {
        out.push('|');
        for column in 0..columns {
            out.push(' ');
            out.push_str(cells.get(column).map_or("", String::as_str));
            out.push_str(" |");
        }
        out.push('\n');
        if index == 0 {
            out.push('|');
            for _ in 0..columns {
                out.push_str(" --- |");
            }
            out.push('\n');
        }
    }
    out.pop();
    Some(out)
}

/// The cells of one row (`text[start..end]`), each reflowed onto one line.
/// A cell runs to its closing tag, or to the next cell when the closing
/// tag is omitted.
fn row_cells(text: &str, lower: &str, start: usize, end: usize) -> Vec<String> {
    let next_cell = |from: usize| {
        [
            find_open_tag(lower, from, "td"),
            find_open_tag(lower, from, "th"),
        ]
        .into_iter()
        .flatten()
        .filter(|cell| cell.start < end)
        .min_by_key(|cell| cell.start)
    };

    let mut cells = Vec::new();
    let mut cell = next_cell(start);
    while let Some(open) = cell {
        let next = next_cell(open.end);
        let mut content_end = next.as_ref().map_or(end, |next| next.start);
        for close in ["</td>", "</th>"] {
            if let Some(at) = lower[open.end..content_end].find(close) {
                content_end = content_end.min(open.end + at);
            }
        }
        cells.push(cell_text(&text[open.end..content_end]));
        cell = next;
    }
    cells
}

/// Reflow cell or caption content onto one line: block-level and table
/// structure tags and whitespace runs become single spaces, `<caption>` is unwrapped, and `|`
/// is escaped so it cannot end the cell.
fn cell_text(html: &str) -> String {
    let mut flat = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(lt) = rest.find('<') {
        flat.push_str(&rest[..lt]);
        let tag_end = rest[lt..].find('>').map(|gt| lt + gt + 1);
        let block = tag_end.is_some_and(|tag_end| is_block_tag(&rest[lt..tag_end]));
        match tag_end {
            Some(tag_end) if block => {
                flat.push(' ');
                rest = &rest[tag_end..];
            }
            _ => {
                flat.push('<');
                rest = &rest[lt + 1..];
            }
        }
    }
    flat.push_str(rest);

    let mut out = String::with_capacity(flat.len());
    for word in flat.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&word.replace('|', "\\|"));
    }
    out
}

/// Whether `tag` (a whole `<…>` tag) is a block-level tag that would break
/// a Markdown table row if left for the line-breaking HTML pass, or a table
/// structure tag the Markdown table replaces.
fn is_block_tag(tag: &str) -> bool {
    let name = tag[1..tag.len() - 1]
        .trim_start_matches('/')
        .split(|c: char| c.is_ascii_whitespace() || c == '/')
        .next()
        .unwrap_or("");
    [
        "p", "br", "div", "ul", "ol", "li", "dl", "dt", "dd", "caption", "thead", "tbody", "tfoot",
        "tr", "colgroup", "col",
    ]
    .iter()
    .any(|block| name.eq_ignore_ascii_case(block))
}

#[cfg(test)]
mod tests {
    use super::html_tables_to_markdown;

    #[test]
    fn manual_flag_table_becomes_markdown() {
        let input = "Flags:\n<table>\nAvailable flags\n<tr valign=\"top\">\n<td>Flag</td>\n<td>Description</td>\n</tr>\n<tr valign=\"top\">\n<td>\nFILE_APPEND\n</td>\n<td>\nAppend the data\nto the file.\n</td>\n</tr>\n</table>\nDone.";
        assert_eq!(
            html_tables_to_markdown(input),
            "Flags:\n\n\nAvailable flags\n\n| Flag | Description |\n| --- | --- |\n| FILE_APPEND | Append the data to the file. |\n\n\nDone."
        );
    }

    #[test]
    fn header_cells_unclosed_cells_and_pipes() {
        let input = "<TABLE><thead><TR><th>A</th><th>B</th></TR></thead><tbody><tr><td>x | y<td><p>z</p></tbody></table>";
        assert_eq!(
            html_tables_to_markdown(input),
            "\n\n| A | B |\n| --- | --- |\n| x \\| y | z |\n\n"
        );
    }

    #[test]
    fn short_rows_are_padded() {
        assert_eq!(
            html_tables_to_markdown(
                "<table><tr><td>a</td><td>b</td></tr><tr><td>c</td></tr></table>"
            ),
            "\n\n| a | b |\n| --- | --- |\n| c |  |\n\n"
        );
    }

    #[test]
    fn caption_element_is_unwrapped() {
        assert_eq!(
            html_tables_to_markdown("<table><caption>Modes</caption><tr><td>r</td></tr></table>"),
            "\n\nModes\n\n| r |\n| --- |\n\n"
        );
    }

    #[test]
    fn text_without_a_complete_table_is_untouched() {
        for input in [
            "no tables here",
            "<table><tr><td>unclosed</td></tr>",
            "<table>no rows</table>",
            "<tablet>not a table</tablet>",
        ] {
            assert_eq!(html_tables_to_markdown(input), input);
        }
    }
}
