//! The resolution dump of `analyze --resolutions`.
//!
//! A diagnostic count cannot see a change that sends `$x->save()` to a
//! different class, or one that drops the target of a call that never
//! produced a diagnostic: go-to-definition, hover and references regress
//! while the count stays put. The dump lists every class, function and
//! member reference in the project with the declaration it resolves to, one
//! line per reference in a stable order, so two runs (a branch and `main`)
//! can be diffed with `scripts/resolution-diff.php`.
//!
//! The records come from the semantic export, fed by the same indexed
//! workspace the diagnostic pass runs on.

use std::fmt::Write as _;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::semantic_export::{ExportOccurrence, OccurrenceKind, export_document};

use super::output::progress_bar;
use super::stages::{OpenedProject, index_project, note_workspace_layout, open_project};
use super::{AnalyseOptions, OutputFormat};

/// The occurrence kinds the dump lists, in the order the summary reports
/// them. Variables resolve to no declaration, so they are left out.
const KINDS: [OccurrenceKind; 7] = [
    OccurrenceKind::Method,
    OccurrenceKind::Property,
    OccurrenceKind::Constant,
    OccurrenceKind::Function,
    OccurrenceKind::Class,
    OccurrenceKind::Type,
    OccurrenceKind::Import,
];

/// How many references of each of [`KINDS`] were seen, and how many of
/// those resolved.
#[derive(Default, Clone, Copy)]
struct Tally {
    total: [usize; KINDS.len()],
    resolved: [usize; KINDS.len()],
}

impl Tally {
    fn add(&mut self, other: &Tally) {
        for slot in 0..KINDS.len() {
            self.total[slot] += other.total[slot];
            self.resolved[slot] += other.resolved[slot];
        }
    }
}

/// Index the project like [`super::run`] does and write its resolution dump
/// to `out`, with a coverage summary on stderr.
///
/// Each line is `path:line:column`, the kind of reference, the name as
/// written and the symbol it resolves to, separated by tabs. A member
/// access whose receiver can be several classes lists each declaration it
/// reaches, joined by `|`; one that resolves to nothing shows `-`.
/// Paths are relative to the project root with `/` separators, lines and
/// columns are 1-based and columns count characters. Files are listed in
/// path order and references in source order.
///
/// The severity and code filters do not apply. Returns `0`, or `1` when
/// writing the dump failed.
pub async fn run_resolutions(options: AnalyseOptions, out: &mut impl Write) -> i32 {
    let root = &options.workspace_root;

    note_workspace_layout(root, "analysing as a plain PHP project.");

    let cfg = super::load_config_or_default(root, options.global_config.as_deref());
    let Some(OpenedProject { backend, files }) =
        open_project(root, cfg, &options.path_filters).await
    else {
        return 0;
    };

    let file_count = files.len();
    let debug = options.debug;
    let show_progress =
        options.use_colour && options.output_format == OutputFormat::Table && !debug;
    if show_progress {
        eprint!("\r\x1b[2K {}", progress_bar(0, file_count, ""));
    }
    let indexed = index_project(&backend, root, &files, debug && options.verbosity >= 2);

    let done_count = AtomicUsize::new(0);
    let mut per_file =
        crate::parallel::map_indexed_with_threads("resolution-worker", file_count, None, |_, i| {
            let (uri, content) = indexed.file_data[i].as_ref()?;
            let display = relative_path(root, &files[i]);
            if debug {
                eprintln!(" {display}");
            }
            let _project_guard = backend.enter_project_scope(uri);
            let document = export_document(&backend, uri, content, false);
            let mut tally = Tally::default();
            let lines = dump_lines(&display, content, &document.occurrences, &mut tally);
            let completed = done_count.fetch_add(1, Ordering::Relaxed) + 1;
            if show_progress {
                eprint!("\r\x1b[2K {}", progress_bar(completed, file_count, ""));
            }
            Some((display, lines, tally))
        })
        .into_iter()
        .map(|(_, result)| result)
        .collect::<Vec<_>>();
    if show_progress {
        eprint!("\r\x1b[2K {}\n", progress_bar(file_count, file_count, ""));
    }

    // Sorted by the printed path rather than the discovery order, so the
    // order does not depend on how the platform spells a path.
    per_file.sort_by(|left, right| left.0.cmp(&right.0));

    let mut total = Tally::default();
    for (_, lines, tally) in &per_file {
        if let Err(error) = out.write_all(lines.as_bytes()) {
            eprintln!("Error: could not write the resolution dump: {error}");
            return 1;
        }
        total.add(tally);
    }
    if let Err(error) = out.flush() {
        eprintln!("Error: could not write the resolution dump: {error}");
        return 1;
    }

    eprintln!("{}", summary(&total));
    0
}

/// `path` relative to `root`, with `/` separators.
fn relative_path(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// The dump lines for one file's `occurrences`, which are sorted by range
/// and index `content`, counting each into `tally`.
fn dump_lines(
    display: &str,
    content: &str,
    occurrences: &[ExportOccurrence],
    tally: &mut Tally,
) -> String {
    let mut lines = String::new();
    let mut cursor = LineCursor::default();
    for occurrence in occurrences {
        if occurrence.is_definition {
            continue;
        }
        let Some(slot) = KINDS.iter().position(|kind| *kind == occurrence.kind) else {
            continue;
        };
        tally.total[slot] += 1;
        let (line, column) = cursor.advance(content, occurrence.range.start as usize);
        let _ = write!(
            lines,
            "{display}:{line}:{column}\t{}\t{}\t",
            kind_label(occurrence.kind),
            occurrence.name,
        );
        if let Some(symbol) = &occurrence.resolved_symbol {
            lines.push_str(symbol);
            tally.resolved[slot] += 1;
        } else if !occurrence.candidate_symbols.is_empty() {
            lines.push_str(&occurrence.candidate_symbols.join("|"));
            tally.resolved[slot] += 1;
        } else {
            lines.push('-');
        }
        lines.push('\n');
    }
    lines
}

/// Turns byte offsets into 1-based lines and character columns, scanning
/// forward from the last offset so a file's sorted occurrences are
/// converted in one pass.
#[derive(Default)]
struct LineCursor {
    offset: usize,
    line: usize,
    line_start: usize,
}

impl LineCursor {
    fn advance(&mut self, content: &str, offset: usize) -> (usize, usize) {
        let offset = floor_char_boundary(content, offset.min(content.len()));
        if offset < self.offset {
            *self = Self::default();
        }
        let bytes = content.as_bytes();
        for (index, byte) in bytes[self.offset..offset].iter().enumerate() {
            if *byte == b'\n' {
                self.line += 1;
                self.line_start = self.offset + index + 1;
            }
        }
        self.offset = offset;
        let column = content[self.line_start..offset].chars().count();
        (self.line + 1, column + 1)
    }
}

fn floor_char_boundary(content: &str, mut offset: usize) -> usize {
    while !content.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

fn kind_label(kind: OccurrenceKind) -> &'static str {
    match kind {
        OccurrenceKind::Class => "class",
        OccurrenceKind::Function => "function",
        OccurrenceKind::Method => "method",
        OccurrenceKind::Property => "property",
        OccurrenceKind::Constant => "constant",
        OccurrenceKind::Variable => "variable",
        OccurrenceKind::Import => "import",
        OccurrenceKind::Type => "type",
    }
}

/// The coverage line printed after the dump: the share of member accesses
/// resolved, then every kind on its own.
fn summary(tally: &Tally) -> String {
    let members = 0..3;
    let member_total: usize = tally.total[members.clone()].iter().sum();
    let member_resolved: usize = tally.resolved[members].iter().sum();
    let mut line = format!(
        " Resolved member accesses: {}",
        share(member_resolved, member_total)
    );
    for (slot, kind) in KINDS.iter().enumerate() {
        let _ = write!(
            line,
            "\n   {:<9} {}",
            kind_label(*kind),
            share(tally.resolved[slot], tally.total[slot])
        );
    }
    line
}

fn share(resolved: usize, total: usize) -> String {
    if total == 0 {
        return "0/0".to_string();
    }
    format!(
        "{resolved}/{total} ({:.1}%)",
        resolved as f64 * 100.0 / total as f64
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_cursor_counts_characters_across_lines() {
        let content = "<?php\r\n$é = 1;\nfoo();";
        let mut cursor = LineCursor::default();
        assert_eq!(cursor.advance(content, 0), (1, 1));
        assert_eq!(cursor.advance(content, 7), (2, 1));
        // `=` follows the two-byte `é`, so it is the fourth character.
        assert_eq!(cursor.advance(content, 11), (2, 4));
        assert_eq!(
            cursor.advance(content, content.find("foo").unwrap()),
            (3, 1)
        );
        // An offset behind the cursor starts the scan over.
        assert_eq!(cursor.advance(content, 7), (2, 1));
    }
}
