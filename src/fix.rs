//! CLI fix mode.
//!
//! Applies automated code fixes across a PHP project, modeled after
//! php-cs-fixer.  Each "rule" corresponds to a diagnostic code (e.g.
//! `unused_import`) and its associated code action.
//!
//! # Usage
//!
//! ```sh
//! phpantom_lsp fix                              # apply all preferred native fixers
//! phpantom_lsp fix --rule unused_import          # only remove unused imports
//! phpantom_lsp fix --rule unused_import --rule deprecated_usage  # multiple rules
//! phpantom_lsp fix --dry-run                     # show what would change without writing
//! phpantom_lsp fix --with-phpstan                # also fix what PHPStan reports
//! phpantom_lsp fix src/                          # restrict to a subdirectory
//! phpantom_lsp fix src/Foo.php                   # fix a single file
//! ```
//!
//! # Design
//!
//! The fixer pipeline is:
//!
//! 1. **Open** — `analyse::open_project` runs the same headless
//!    `Backend` setup as `analyze` and discovers the files to fix.
//! 2. **Parse** — parallel `update_ast` pass (identical to analyse Phase 1).
//! 3. **Fix** — for each file, run the selected diagnostic collectors,
//!    compute the corresponding code-action edits, and apply them.
//! 4. **Write** — write modified files back to disk (unless `--dry-run`).
//!
//! Rules are identified by their diagnostic code string. Native rules
//! use bare identifiers (`unused_import`, `deprecated_usage`). PHPStan-based
//! rules use a `phpstan.` prefix (`phpstan.return.unusedType`). PHPStan
//! rules are only available when `--with-phpstan` is passed, which runs
//! PHPStan once over the files being fixed before step 3 and fixes what
//! it reports.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::Serialize;
use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::analyse::{
    Colour, OpenedProject, OutputFormat, TableRow, dispatch_report, github_annotation,
    note_workspace_layout, open_project, print_box, print_success_box, print_table, progress_bar,
};
use crate::blade::build_use_directive_deletion_edit;
use crate::code_actions::build_line_deletion_edit;
use crate::parser::with_parse_cache;
use crate::text_position::apply_text_edits;
use crate::virtual_members::with_active_resolved_class_cache;

/// Options for the fix command.
#[derive(Debug)]
pub struct FixOptions {
    /// Workspace root.  Usually a Composer project directory; a plain
    /// PHP tree without a composer.json is fixed by walking the root.
    pub workspace_root: PathBuf,
    /// Optional path filter: only fix files under this path.
    pub path_filter: Option<PathBuf>,
    /// Specific rules to apply. Empty means "all preferred native rules".
    pub rules: Vec<String>,
    /// When true, report what would change but do not write files.
    pub dry_run: bool,
    /// Whether to output with ANSI colours.
    pub use_colour: bool,
    /// Whether to run PHPStan-based fixers (requires `--with-phpstan`).
    pub with_phpstan: bool,
    /// Output format.
    pub output_format: OutputFormat,
    /// The global `.phpantom.toml` to merge underneath the project's own,
    /// or `None` to fix against the project config alone.
    ///
    /// The CLI passes [`crate::config::global_config_path`] so a
    /// command-line run honours the same defaults the editor does. Tests
    /// leave it `None` so the machine's config directory cannot change
    /// what they assert.
    pub global_config: Option<PathBuf>,
}

/// A single fix applied to a file.
#[derive(Debug)]
pub struct AppliedFix {
    /// The rule that produced this fix (diagnostic code).
    pub rule: String,
    /// 1-based line number where the fix was applied.
    pub line: u32,
    /// Human-readable description of what was fixed.
    pub description: String,
}

/// Summary of fixes for one file.
struct FileFixResult {
    /// Display path (relative to workspace root).
    display_path: String,
    /// Absolute path for writing back.
    abs_path: PathBuf,
    /// The new file content after all fixes.
    new_content: String,
    /// Whether the content actually changed.
    changed: bool,
    /// Individual fixes applied.
    fixes: Vec<AppliedFix>,
    /// Whether imports that look unused were kept because of a syntax
    /// error.
    imports_held_back: bool,
}

/// All native rule identifiers that have automated fixers.
///
/// They run in this order, each on the text the one before left: a
/// replaced deprecated call or a removed `@method` tag can leave an import
/// unused.
const NATIVE_RULES: &[&str] = &[
    "deprecated_usage",
    "incompatible_method_tag",
    "unused_import",
];

/// All PHPStan rule identifiers that have automated fixers: `phpstan.`
/// followed by the PHPStan error identifier they fix.
///
/// They run before the native rules, on the text PHPStan analysed, since
/// the lines its diagnostics name are lines of that text.  The rules that
/// remove an unused member move the lines below it, so they run last, in
/// one pass (see [`fix_phpstan_rules`]).
const PHPSTAN_RULES: &[&str] = &[
    "phpstan.return.unusedType",
    "phpstan.property.unused",
    "phpstan.method.unused",
    "phpstan.classConstant.unused",
];

/// Check whether a rule identifier refers to a PHPStan-based fixer.
fn is_phpstan_rule(rule: &str) -> bool {
    rule.starts_with("phpstan.")
}

/// Validate that all requested rules are known. Returns an error message
/// for each unknown rule, or an empty vec if all are valid.
fn validate_rules(rules: &[String], with_phpstan: bool) -> Vec<String> {
    let mut errors = Vec::new();
    for rule in rules {
        if is_phpstan_rule(rule) {
            if !PHPSTAN_RULES.contains(&rule.as_str()) {
                errors.push(format!("Unknown rule: '{rule}'"));
            } else if !with_phpstan {
                errors.push(format!(
                    "Rule '{rule}' requires --with-phpstan to be enabled"
                ));
            }
        } else if !NATIVE_RULES.contains(&rule.as_str()) {
            errors.push(format!("Unknown rule: '{rule}'"));
        }
    }
    errors
}

/// Determine which native rules to run based on options.
fn effective_native_rules(rules: &[String]) -> Vec<&'static str> {
    if rules.is_empty() {
        // No rules specified: run all preferred native fixers.
        NATIVE_RULES.to_vec()
    } else {
        // Filter to only the native rules that were requested.
        NATIVE_RULES
            .iter()
            .filter(|r| rules.iter().any(|req| req == **r))
            .copied()
            .collect()
    }
}

/// Determine which PHPStan rules to run based on options.
///
/// None without `--with-phpstan`; with it, the requested ones, or all of
/// them when no rule was requested.
fn effective_phpstan_rules(rules: &[String], with_phpstan: bool) -> Vec<&'static str> {
    if !with_phpstan {
        return Vec::new();
    }
    PHPSTAN_RULES
        .iter()
        .filter(|r| rules.is_empty() || rules.iter().any(|req| req == **r))
        .copied()
        .collect()
}

/// Run PHPStan once over the files being fixed and return what it
/// reports, keyed by the canonical path of each file.
///
/// With a path filter PHPStan analyses just those paths; without one it
/// analyses the `paths` the project's own PHPStan config sets, so a
/// project without a config is refused rather than guessed at.
fn collect_phpstan_diagnostics(
    backend: &Backend,
    root: &Path,
    path_filter: &[PathBuf],
) -> Result<HashMap<PathBuf, Vec<Diagnostic>>, String> {
    let config = backend.config();
    if config.phpstan.is_disabled() {
        return Err("PHPStan is disabled in .phpantom.toml".to_string());
    }
    if path_filter.is_empty() && !crate::phpstan::has_project_config(root) {
        return Err(
            "PHPStan has no config file (phpstan.neon) to say which paths to analyse; \
             add one or pass the path to fix"
                .to_string(),
        );
    }
    let composer_pkg = crate::composer::read_composer_package(root);
    let bin_dir = composer_pkg.as_ref().map(crate::composer::get_bin_dir);
    let resolved = crate::phpstan::resolve_phpstan(
        Some(root),
        &config.phpstan,
        bin_dir.as_deref(),
        composer_pkg.as_ref(),
    )
    .ok_or_else(|| "PHPStan was not found".to_string())?;

    let cancelled = std::sync::atomic::AtomicBool::new(false);
    let by_file = crate::phpstan::run_phpstan_workspace(
        &resolved,
        root,
        &config.phpstan,
        path_filter,
        &cancelled,
    )?;
    Ok(by_file
        .into_iter()
        .map(|(path, diags)| (dunce::canonicalize(&path).unwrap_or(path), diags))
        .collect())
}

/// Apply the PHPStan rules `rules` to a file, given what PHPStan reported
/// on it.
///
/// Every rule reads the lines PHPStan reported, so only the last edit may
/// move lines: the rules that leave every line where it is run first, and
/// then the unused-member removals together, bottom to top.
fn fix_phpstan_rules(
    rules: &[&str],
    content: &str,
    diagnostics: &[Diagnostic],
) -> (String, Vec<AppliedFix>) {
    let mut current = content.to_string();
    let mut fixes: Vec<AppliedFix> = Vec::new();
    if rules.contains(&"phpstan.return.unusedType") {
        let (new_content, removed) =
            crate::code_actions::phpstan::remove_unused_return_type::fix_unused_return_types(
                &current,
                diagnostics,
            );
        current = new_content;
        fixes.extend(removed.into_iter().map(|(line, unused_type)| AppliedFix {
            rule: "phpstan.return.unusedType".to_string(),
            line: line + 1,
            description: format!("Removed '{unused_type}' from return type"),
        }));
    }

    let member_identifiers: Vec<&str> = rules
        .iter()
        .filter_map(|rule| rule.strip_prefix("phpstan."))
        .filter(|identifier| {
            crate::code_actions::phpstan::remove_unused_member::UNUSED_MEMBER_IDENTIFIERS
                .iter()
                .any(|(id, _)| id == identifier)
        })
        .collect();
    if !member_identifiers.is_empty() {
        let (new_content, removed) =
            crate::code_actions::phpstan::remove_unused_member::fix_unused_members(
                &current,
                diagnostics,
                &member_identifiers,
            );
        current = new_content;
        fixes.extend(
            removed
                .into_iter()
                .map(|(line, identifier, message)| AppliedFix {
                    rule: format!("phpstan.{identifier}"),
                    line: line + 1,
                    description: message.to_string(),
                }),
        );
    }
    (current, fixes)
}

/// Apply unused-import fixes to a single file, which `backend` has
/// already parsed.
///
/// Returns the modified content and a list of fixes applied, or `None`
/// when imports look unused but the file has a syntax error, so the code
/// the parser could not read may be what uses them.
pub fn fix_unused_imports(
    backend: &Backend,
    uri: &str,
    content: &str,
) -> Option<(String, Vec<AppliedFix>)> {
    let mut diagnostics: Vec<Diagnostic> = Vec::new();
    // A template is analysed as the virtual PHP it lowers to (the text its
    // symbol map was extracted from), exactly as `analyse` and the LSP do.
    // The diagnostic ranges come back in template coordinates, so the edits
    // below are still built against the file's own bytes.
    let analysable = backend.analysable_content_or(uri, content);
    backend.collect_unused_import_diagnostics(uri, &analysable, &mut diagnostics);

    if diagnostics.is_empty() {
        return Some((content.to_string(), Vec::new()));
    }
    if !backend.parsed_without_errors(uri, &analysable) {
        return None;
    }

    // Collect which import lines are being removed (for blank-line
    // collapsing logic).
    let removed_import_lines: HashSet<usize> = diagnostics
        .iter()
        .map(|d| d.range.start.line as usize)
        .collect();
    let all_ranges: Vec<Range> = diagnostics.iter().map(|d| d.range).collect();

    // A template's `@use` directive is removed as the directive it is
    // written as, not as a line of PHP.
    let template = backend.is_blade_file(uri);
    let mut edits: Vec<TextEdit> = diagnostics
        .iter()
        .map(|d| {
            template
                .then(|| {
                    build_use_directive_deletion_edit(
                        content,
                        &d.range,
                        &removed_import_lines,
                        &all_ranges,
                    )
                })
                .flatten()
                .unwrap_or_else(|| {
                    build_line_deletion_edit(content, &d.range, &removed_import_lines, &all_ranges)
                })
        })
        .collect();

    // Sort edits in reverse order so byte offsets remain valid as we
    // apply deletions from bottom to top, and drop duplicate edits
    // produced when several diagnostics collapse to one whole-group-
    // statement removal.
    edits.sort_by_key(|b| std::cmp::Reverse(b.range.start));
    edits.dedup_by(|a, b| a.range == b.range);

    let fixes: Vec<AppliedFix> = diagnostics
        .iter()
        .map(|d| AppliedFix {
            rule: "unused_import".to_string(),
            line: d.range.start.line + 1,
            description: crate::util::message_text(&d.message).to_string(),
        })
        .collect();

    let new_content = apply_text_edits(content, &edits);

    Some((new_content, fixes))
}

/// Remove every `@method` tag that widens the method it redeclares when
/// the inherited declaration already says everything the tag does, in a
/// file `backend` has already parsed.
pub fn fix_incompatible_method_tags(
    backend: &Backend,
    uri: &str,
    content: &str,
) -> (String, Vec<AppliedFix>) {
    // A template declares no classes of its own to carry tags.
    if backend.is_php_template(uri) {
        return (content.to_string(), Vec::new());
    }
    let ctx = crate::diagnostics::helpers::FileDiagnosticContext::gather(backend, uri);
    let mut edits: Vec<TextEdit> = Vec::new();
    let mut fixes: Vec<AppliedFix> = Vec::new();
    for tag in backend.incompatible_method_tags(&ctx, content) {
        let Some((from, to)) = tag.removal else {
            continue;
        };
        let range = crate::text_position::byte_range_to_lsp_range(content, from, to);
        fixes.push(AppliedFix {
            rule: crate::diagnostics::incompatible_method_tags::CODE.to_string(),
            line: range.start.line + 1,
            description: tag.message,
        });
        edits.push(TextEdit {
            range,
            new_text: String::new(),
        });
    }
    if edits.is_empty() {
        return (content.to_string(), fixes);
    }
    edits.sort_by_key(|edit| std::cmp::Reverse(edit.range.start));
    edits.dedup_by(|a, b| a.range == b.range);
    (apply_text_edits(content, &edits), fixes)
}

/// Rewrite every call to a deprecated function or method whose
/// `#[Deprecated(replacement: "...")]` names a replacement, in a file
/// `backend` has already parsed.
///
/// A replacement is spliced together from the call's own argument text,
/// so when one deprecated call encloses another (`old(old($x))`) only the
/// outer one is rewritten in a pass, carrying the inner call along as
/// written.  The file is then parsed again and the next pass picks the
/// inner one up.  Every pass rewrites at least one of the calls the first
/// found, so there are never more passes than that.
///
/// Leaves `backend` holding a parse of an earlier text than the one
/// returned when anything changed.
pub fn fix_deprecated(backend: &Backend, uri: &str, content: &str) -> (String, Vec<AppliedFix>) {
    let mut current = content.to_string();
    let mut fixes: Vec<AppliedFix> = Vec::new();
    let mut passes_left: Option<usize> = None;

    loop {
        // A template's calls are found in the virtual PHP it lowers to,
        // and each rewrite is moved back into the template's own text.
        let template = if backend.is_php_template(uri) {
            let Some(template) = backend.template_text_of(uri, &current) else {
                break;
            };
            Some(template)
        } else {
            None
        };
        let analysable = backend.analysable_content_or(uri, &current);
        let mut found = backend.deprecated_call_replacements(uri, &analysable, 0, analysable.len());
        if found.is_empty() {
            break;
        }
        let passes = passes_left.get_or_insert(found.len());

        found.sort_by(|a, b| {
            a.range
                .start
                .cmp(&b.range.start)
                .then(b.range.end.cmp(&a.range.end))
        });
        found.dedup_by(|a, b| a.range == b.range);

        let mut edits: Vec<TextEdit> = Vec::new();
        let mut enclosed = false;
        let mut taken_until: Option<Position> = None;
        for call in &found {
            if taken_until.is_some_and(|end| call.range.start < end) {
                enclosed = true;
                continue;
            }
            taken_until = Some(call.range.end);
            let range = match &template {
                Some(template) => match template.translate_edit(call.range, &call.replacement) {
                    Some(range) => range,
                    None => continue,
                },
                None => call.range,
            };
            fixes.push(AppliedFix {
                rule: "deprecated_usage".to_string(),
                line: range.start.line + 1,
                description: call.title(),
            });
            edits.push(TextEdit {
                range,
                new_text: call.replacement.clone(),
            });
        }
        if edits.is_empty() {
            break;
        }

        edits.sort_by_key(|edit| std::cmp::Reverse(edit.range.start));
        current = apply_text_edits(&current, &edits);

        *passes -= 1;
        if !enclosed || *passes == 0 {
            break;
        }
        backend.update_ast(uri, &current);
    }

    (current, fixes)
}

/// Run the fix command and return the process exit code.
///
/// Returns `0` when fixes were applied (or nothing to fix), `1` on error,
/// `2` when `--dry-run` found fixable issues.
pub async fn run(options: FixOptions) -> i32 {
    let root = &options.workspace_root;

    note_workspace_layout(root, "treating it as a plain PHP project.");

    // ── Validate rules ──────────────────────────────────────────────
    let rule_errors = validate_rules(&options.rules, options.with_phpstan);
    if !rule_errors.is_empty() {
        for err in &rule_errors {
            eprintln!("Error: {err}");
        }
        return 1;
    }

    let native_rules = effective_native_rules(&options.rules);
    let phpstan_rules = effective_phpstan_rules(&options.rules, options.with_phpstan);
    if native_rules.is_empty() && phpstan_rules.is_empty() {
        eprintln!("No applicable rules to run.");
        return 0;
    }

    // ── 1. Open the project and discover the files to fix ───────────
    let cfg = crate::analyse::load_config_or_default(root, options.global_config.as_deref());
    let Some(OpenedProject { backend, files }) =
        open_project(root, cfg, options.path_filter.as_slice()).await
    else {
        return 0;
    };
    // Files outside the project stay parsed, since the files being fixed
    // can depend on their declarations, but are never rewritten.
    let writable =
        crate::analyse::writable_files_mask(&files, root, options.path_filter.as_slice());
    crate::analyse::note_skipped_outside_files(writable.iter().filter(|w| !**w).count());

    let file_count = files.len();
    let use_colour = options.use_colour;
    let output_format = options.output_format;
    // ── 2. Parse all files (parallel) ───────────────────────────────
    if use_colour && output_format == OutputFormat::Table {
        eprint!("\r\x1b[2K {}", progress_bar(0, file_count, "Parsing"));
    }
    let file_data = crate::analyse::parse_user_files(&backend, root, &files, false);
    if use_colour && output_format == OutputFormat::Table {
        eprint!(
            "\r\x1b[2K {}\n",
            progress_bar(file_count, file_count, "Parsing")
        );
    }

    // Without the discovery the LSP does on `initialized`, fixes could be
    // driven by false-positive diagnostics.
    crate::laravel::discover_laravel_resources(&backend);

    let phpstan_diagnostics = if phpstan_rules.is_empty() {
        HashMap::new()
    } else {
        if use_colour && output_format == OutputFormat::Table {
            eprintln!(" Running PHPStan...");
        }
        match collect_phpstan_diagnostics(&backend, root, options.path_filter.as_slice()) {
            Ok(diagnostics) => diagnostics,
            Err(e) => {
                eprintln!("Error: {e}");
                return 1;
            }
        }
    };

    // ── 3. Fix files (parallel) ─────────────────────────────────────
    if use_colour && output_format == OutputFormat::Table {
        eprint!("\r\x1b[2K {}", progress_bar(0, file_count, "Fixing"));
    }
    let dry_run = options.dry_run;

    let results: Vec<FileFixResult> =
        crate::parallel::map_indexed("fix-worker", file_count, |_worker, i| {
            if use_colour && output_format == OutputFormat::Table && i.is_multiple_of(20) {
                eprint!("\r\x1b[2K {}", progress_bar(i + 1, file_count, "Fixing"));
            }

            if !writable[i] {
                return None;
            }
            let (uri, content) = file_data[i].as_ref()?;

            let _project_guard = backend.enter_project_scope(uri);
            let _parse_guard = with_parse_cache(content);
            let _cache_guard = with_active_resolved_class_cache(&backend.resolved_class_cache);

            let mut current_content = content.clone();
            let mut all_fixes: Vec<AppliedFix> = Vec::new();

            let reported = if phpstan_diagnostics.is_empty() {
                None
            } else {
                phpstan_diagnostics
                    .get(&dunce::canonicalize(&files[i]).unwrap_or_else(|_| files[i].clone()))
            };
            if let Some(reported) = reported {
                let (new_content, fixes) =
                    fix_phpstan_rules(&phpstan_rules, &current_content, reported);
                current_content = new_content;
                all_fixes.extend(fixes);
            }

            let mut imports_held_back = false;
            let mut parsed = current_content == *content;
            for rule in native_rules.iter() {
                // A rule reads the file through its parse, which has to be
                // of the text the rule before it left.
                if !parsed {
                    backend.update_ast(uri, &current_content);
                }
                let (new_content, fixes) = match *rule {
                    "deprecated_usage" => fix_deprecated(&backend, uri, &current_content),
                    "incompatible_method_tag" => {
                        fix_incompatible_method_tags(&backend, uri, &current_content)
                    }
                    "unused_import" => match fix_unused_imports(&backend, uri, &current_content) {
                        Some(fixed) => fixed,
                        None => {
                            imports_held_back = true;
                            continue;
                        }
                    },
                    _ => continue,
                };
                parsed = fixes.is_empty();
                current_content = new_content;
                all_fixes.extend(fixes);
            }

            let changed = current_content != *content;
            if !changed && !imports_held_back {
                return None;
            }
            let display_path = files[i]
                .strip_prefix(root)
                .unwrap_or(&files[i])
                .to_string_lossy()
                .to_string();
            Some(FileFixResult {
                display_path,
                abs_path: files[i].clone(),
                new_content: current_content,
                changed,
                fixes: all_fixes,
                imports_held_back,
            })
        })
        .into_iter()
        .map(|(_, result)| result)
        .collect();

    if use_colour && output_format == OutputFormat::Table {
        eprint!(
            "\r\x1b[2K {}\n",
            progress_bar(file_count, file_count, "Fixing")
        );
    }

    // ── 4. Write results ────────────────────────────────────────────
    let mut sorted_results = results;
    sorted_results.sort_by(|a, b| a.display_path.cmp(&b.display_path));
    let held_back: Vec<&str> = sorted_results
        .iter()
        .filter(|r| r.imports_held_back)
        .map(|r| r.display_path.as_str())
        .collect();
    let held_back_count = held_back.len();
    if held_back_count > 0 {
        eprintln!("{}", held_back_note(&held_back));
    }
    sorted_results.retain(|r| r.changed);

    if sorted_results.is_empty() {
        dispatch_report(
            output_format,
            || {
                if held_back_count > 0 {
                    print_held_back_box(held_back_count, use_colour);
                } else {
                    print_success_box(" [OK] No fixable issues found ", use_colour);
                }
            },
            || {}, // no output on success
            || print_fix_json(&[], 0, dry_run),
        );
        return 0;
    }

    let total_fixes: usize = sorted_results.iter().map(|r| r.fixes.len()).sum();
    let files_changed = sorted_results.len();

    dispatch_report(
        output_format,
        || {
            for result in &sorted_results {
                print_fix_table(&result.display_path, &result.fixes, use_colour);
            }
        },
        || print_fix_github_annotations(&sorted_results),
        || print_fix_json(&sorted_results, total_fixes, dry_run),
    );

    if dry_run {
        if output_format == OutputFormat::Table {
            print_dry_run_box(total_fixes, files_changed, use_colour);
        }
        return 2;
    }

    let mut write_errors = 0;
    for result in &sorted_results {
        if let Err(e) = std::fs::write(&result.abs_path, &result.new_content) {
            eprintln!("Error: failed to write {}: {e}", result.display_path);
            write_errors += 1;
        }
    }

    if write_errors > 0 {
        eprintln!("{write_errors} file(s) failed to write.");
        return 1;
    }

    if output_format == OutputFormat::Table {
        print_fixed_box(total_fixes, files_changed, use_colour);
    }

    0
}

// ── Output formatting ───────────────────────────────────────────────────────

/// Print a file's fixes in a table format.
fn print_fix_table(path: &str, fixes: &[AppliedFix], use_colour: bool) {
    let rows: Vec<TableRow> = fixes
        .iter()
        .map(|fix| TableRow {
            line: fix.line.to_string(),
            message: fix.description.clone(),
            detail: Some(format!("\u{1f527}  {}", fix.rule)),
        })
        .collect();
    print_table(path, &rows, false, use_colour);
}

/// Name the files whose imports were left alone because of a syntax error.
fn held_back_note(paths: &[&str]) -> String {
    let files = if paths.len() == 1 { "a file" } else { "files" };
    let mut note = format!("Note: kept imports that look unused in {files} with a syntax error:");
    for path in paths {
        note.push_str("\n  ");
        note.push_str(path);
    }
    note
}

/// Print the summary box for a run that fixed nothing but held back on
/// some files.
fn print_held_back_box(files: usize, use_colour: bool) {
    let file_label = if files == 1 { "file" } else { "files" };
    let text =
        format!(" [SKIPPED] Nothing fixed, {files} {file_label} skipped due to a syntax error ");
    print_box(&text, Colour::Yellow, use_colour);
}

/// Print the dry-run summary box.
fn print_dry_run_box(total_fixes: usize, files_changed: usize, use_colour: bool) {
    let fix_label = if total_fixes == 1 { "fix" } else { "fixes" };
    let file_label = if files_changed == 1 { "file" } else { "files" };
    let text = format!(
        " [DRY RUN] {total_fixes} {fix_label} in {files_changed} {file_label} (not applied) "
    );
    print_box(&text, Colour::Yellow, use_colour);
}

/// Print the fixed summary box.
fn print_fixed_box(total_fixes: usize, files_changed: usize, use_colour: bool) {
    let fix_label = if total_fixes == 1 { "fix" } else { "fixes" };
    let file_label = if files_changed == 1 { "file" } else { "files" };
    let text =
        format!(" [FIXED] Applied {total_fixes} {fix_label} across {files_changed} {file_label} ");
    print_box(&text, Colour::Green, use_colour);
}

// ── GitHub Actions annotations ──────────────────────────────────────────────

/// Emit GitHub Actions workflow commands for fix results.
///
/// Each fix is printed as a `::notice` annotation so it appears as an
/// inline annotation on pull request diffs.
fn print_fix_github_annotations(results: &[FileFixResult]) {
    for result in results {
        for fix in &result.fixes {
            println!(
                "{}",
                github_annotation(
                    "notice",
                    &result.display_path,
                    fix.line,
                    &fix.rule,
                    &fix.description,
                )
            );
        }
    }
}

/// One entry of the `fix` report's `"files"` object.
#[derive(Serialize)]
struct FixFileEntry<'a> {
    fixes: usize,
    changes: Vec<FixChange<'a>>,
}

/// One applied fix inside a [`FixFileEntry`].
#[derive(Serialize)]
struct FixChange<'a> {
    line: u32,
    rule: &'a str,
    description: &'a str,
}

/// The whole `fix` report; see [`print_fix_json`].
#[derive(Serialize)]
struct FixReport<'a> {
    totals: FixTotals,
    files: BTreeMap<&'a str, FixFileEntry<'a>>,
}

/// The `"totals"` object of the `fix` report.
#[derive(Serialize)]
struct FixTotals {
    fixes: usize,
    dry_run: bool,
}

/// Print fix results as a single JSON object.
///
/// ```json
/// {
///   "totals": { "fixes": 3, "dry_run": false },
///   "files": {
///     "src/Foo.php": {
///       "fixes": 1,
///       "changes": [
///         { "line": 5, "rule": "unused_import", "description": "..." }
///       ]
///     }
///   }
/// }
/// ```
fn print_fix_json(results: &[FileFixResult], total_fixes: usize, dry_run: bool) {
    println!("{}", fix_json_body(results, total_fixes, dry_run));
}

/// Build the `fix` JSON document; see [`print_fix_json`].
fn fix_json_body(results: &[FileFixResult], total_fixes: usize, dry_run: bool) -> String {
    let report = FixReport {
        totals: FixTotals {
            fixes: total_fixes,
            dry_run,
        },
        files: results
            .iter()
            .map(|result| {
                (
                    result.display_path.as_str(),
                    FixFileEntry {
                        fixes: result.fixes.len(),
                        changes: result
                            .fixes
                            .iter()
                            .map(|fix| FixChange {
                                line: fix.line,
                                rule: &fix.rule,
                                description: &fix.description,
                            })
                            .collect(),
                    },
                )
            })
            .collect(),
    };
    serde_json::to_string_pretty(&report).unwrap_or_else(|_| "{}".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Re-import for tests that call position_to_byte_offset directly.
    use crate::text_position::position_to_byte_offset as lsp_position_to_byte_offset;

    #[test]
    fn apply_text_edits_removes_lines_bottom_to_top() {
        let content = "line 0\nline 1\nline 2\nline 3\n";
        // Remove line 2 and line 0 (reverse order).
        let edits = vec![
            TextEdit {
                range: Range {
                    start: Position::new(2, 0),
                    end: Position::new(3, 0),
                },
                new_text: String::new(),
            },
            TextEdit {
                range: Range {
                    start: Position::new(0, 0),
                    end: Position::new(1, 0),
                },
                new_text: String::new(),
            },
        ];
        let result = apply_text_edits(content, &edits);
        assert_eq!(result, "line 1\nline 3\n");
    }

    #[test]
    fn apply_text_edits_empty_list_returns_unchanged() {
        let content = "unchanged\n";
        let result = apply_text_edits(content, &[]);
        assert_eq!(result, content);
    }

    #[test]
    fn position_to_byte_offset_first_line() {
        let content = "hello world\nsecond line\n";
        assert_eq!(lsp_position_to_byte_offset(content, Position::new(0, 0)), 0);
        assert_eq!(lsp_position_to_byte_offset(content, Position::new(0, 5)), 5);
    }

    #[test]
    fn position_to_byte_offset_second_line() {
        let content = "hello\nworld\n";
        // "world" starts at byte 6.
        assert_eq!(lsp_position_to_byte_offset(content, Position::new(1, 0)), 6);
        assert_eq!(lsp_position_to_byte_offset(content, Position::new(1, 3)), 9);
    }

    #[test]
    fn position_to_byte_offset_past_end() {
        let content = "abc";
        assert_eq!(lsp_position_to_byte_offset(content, Position::new(5, 0)), 3);
    }

    #[test]
    fn held_back_note_names_every_file() {
        assert_eq!(
            held_back_note(&["src/A.php"]),
            "Note: kept imports that look unused in a file with a syntax error:\n  src/A.php"
        );
        assert_eq!(
            held_back_note(&["src/A.php", "src/B.php"]),
            "Note: kept imports that look unused in files with a syntax error:\n  src/A.php\n  src/B.php"
        );
    }

    #[test]
    fn validate_rules_accepts_known_native_rules() {
        let errors = validate_rules(&["unused_import".to_string()], false);
        assert!(errors.is_empty());
    }

    #[test]
    fn validate_rules_rejects_unknown_rules() {
        let errors = validate_rules(&["nonexistent_rule".to_string()], false);
        assert_eq!(errors.len(), 1);
        assert!(errors[0].contains("Unknown rule"));
    }

    #[test]
    fn validate_rules_rejects_phpstan_without_flag() {
        let errors = validate_rules(&["phpstan.return.unusedType".to_string()], false);
        assert_eq!(errors.len(), 1);
        assert!(errors[0].contains("--with-phpstan"));
    }

    #[test]
    fn validate_rules_accepts_phpstan_with_flag() {
        let errors = validate_rules(&["phpstan.return.unusedType".to_string()], true);
        assert!(errors.is_empty());
    }

    #[test]
    fn validate_rules_rejects_unknown_phpstan_rules() {
        let errors = validate_rules(&["phpstan.nonexistent".to_string()], true);
        assert_eq!(errors.len(), 1);
        assert!(errors[0].contains("Unknown rule"));
    }

    #[test]
    fn effective_phpstan_rules_need_the_flag() {
        assert!(effective_phpstan_rules(&[], false).is_empty());
        assert_eq!(effective_phpstan_rules(&[], true), PHPSTAN_RULES);
        assert!(effective_phpstan_rules(&["unused_import".to_string()], true).is_empty());
    }

    #[test]
    fn effective_native_rules_empty_returns_all() {
        let rules = effective_native_rules(&[]);
        assert_eq!(rules, NATIVE_RULES);
    }

    #[test]
    fn effective_native_rules_filters_to_requested() {
        let rules = effective_native_rules(&["unused_import".to_string()]);
        assert_eq!(rules, vec!["unused_import"]);
    }

    #[test]
    fn effective_native_rules_ignores_phpstan_rules() {
        let rules = effective_native_rules(&["phpstan.return.unusedType".to_string()]);
        assert!(rules.is_empty());
    }

    #[test]
    fn is_phpstan_rule_with_prefix() {
        assert!(is_phpstan_rule("phpstan.return.unusedType"));
        assert!(is_phpstan_rule("phpstan.anything"));
    }

    #[test]
    fn is_phpstan_rule_without_prefix() {
        assert!(!is_phpstan_rule("unused_import"));
        assert!(!is_phpstan_rule("deprecated_usage"));
    }
}
