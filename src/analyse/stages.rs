//! The stages of a command-line run over a whole project.
//!
//! `analyze` and `fix` both open the project, discover the user files
//! they cover, and report on what they found.  The stages the two share
//! live here so neither can drift from the other in what it opens or
//! which files it picks up, next to the ones only `analyze` performs.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::Backend;
use crate::class_lookup::Fqn;
use crate::config::Config;
use crate::types::ClassInfo;

use super::output::{
    dispatch_report, print_error_box, print_file_table, print_github_annotations,
    print_json_output, print_success_box,
};
use super::{FileDiagnostic, OutputFormat};

// ── Shared with `fix` ───────────────────────────────────────────────────────

/// Note on stderr that `root` holds no `composer.json`, spelling out
/// what the command does instead in `consequence`.
///
/// A missing `composer.json` is not an error: plain PHP trees (a
/// WordPress site, a legacy codebase) work fine — classes are indexed by
/// scanning the tree and files are discovered by walking the root.  The
/// note exists so a mistyped `--project-root` does not silently work on
/// the wrong directory as a bare tree.
pub(crate) fn note_plain_php_project(root: &Path, consequence: &str) {
    if !root.join("composer.json").is_file() {
        eprintln!(
            "Note: no composer.json found in {} - {consequence}",
            root.display()
        );
    }
}

/// [`note_plain_php_project`] for the commands that index the workspace
/// the way the language server does: a root without a `composer.json`
/// whose subdirectories hold Composer projects is indexed as those
/// projects, so the note names them instead, along with a Drupal site none
/// of them holds (see [`crate::composer::discover_workspace_projects`]).
pub(crate) fn note_workspace_layout(root: &Path, consequence: &str) {
    if root.join("composer.json").is_file() {
        return;
    }
    let (subprojects, drupal_tree) = crate::composer::discover_workspace_projects(root);
    let drupal_site = drupal_tree.map(|web_root| {
        let relative = web_root.strip_prefix(root).unwrap_or(&web_root);
        if relative.as_os_str().is_empty() {
            "a Drupal site".to_string()
        } else {
            format!("the Drupal site in {}", relative.display())
        }
    });
    if subprojects.is_empty() {
        match drupal_site {
            Some(site) => eprintln!(
                "Note: no composer.json found in {} - indexing it as {site}.",
                root.display()
            ),
            None => note_plain_php_project(root, consequence),
        }
        return;
    }
    let names: Vec<String> = subprojects
        .iter()
        .map(|(sub_root, _)| {
            sub_root
                .strip_prefix(root)
                .unwrap_or(sub_root)
                .display()
                .to_string()
        })
        .collect();
    let beside = drupal_site
        .map(|site| format!(" and {site}"))
        .unwrap_or_default();
    eprintln!(
        "Note: no composer.json found in {} - using the Composer projects in {}{beside}.",
        root.display(),
        names.join(", ")
    );
}

/// A project indexed on a headless `Backend`, with the user files the
/// command works on already discovered.
pub(crate) struct OpenedProject {
    /// The backend the project was indexed on.
    pub(crate) backend: Backend,
    /// The user files to work on, in path order.
    pub(crate) files: Vec<PathBuf>,
}

/// Index the project under `root` on a headless `Backend` (no LSP
/// client, so the log and progress calls are no-ops) and discover the
/// user files `path_filters` selects.
///
/// `None` when the project holds no PHP file to work on, which is
/// reported on stderr: a run with nothing to do is not a failure.
pub(crate) async fn open_project(
    root: &Path,
    cfg: Config,
    path_filters: &[PathBuf],
) -> Option<OpenedProject> {
    if !crate::stubs::has_embedded_stubs() {
        eprintln!("Warning: {}", crate::stubs::MISSING_STUBS_WARNING);
    }

    let backend = Backend::new_headless();
    super::open_headless_project(&backend, root, cfg).await;

    let files = super::discover_user_files(&backend, root, path_filters);
    if files.is_empty() {
        eprintln!("No PHP files found.");
        return None;
    }

    Some(OpenedProject { backend, files })
}

// ── `analyze` only ──────────────────────────────────────────────────────────

/// The parsed user files, and what each half of the index build cost.
pub(super) struct IndexedProject {
    /// Each file's URI and content, at the same index as the file list;
    /// `None` for a file that could not be read.
    pub(super) file_data: Vec<Option<(String, String)>>,
    /// How long parsing took.
    pub(super) parse_elapsed: Duration,
    /// How long the eager class population took.
    pub(super) populate_elapsed: Duration,
}

/// Parse every user file and resolve every class the project knows, so
/// the diagnostic pass starts from a fully populated index.
///
/// Parsing first means `fqn_class_index`, `uri_classes_index`,
/// every file's `FileState` (symbol map, imports, namespaces) and `fqn_uri_index`
/// cover the whole project before a single diagnostic runs, so a
/// cross-file reference resolves through an O(1) hash lookup instead of
/// falling through to `fqn_uri_index` / PSR-4 lazy loading (which takes
/// write locks and serialises threads).  It also keeps the diagnostic
/// pass from ever calling `parse_and_cache_file` for another *user*
/// file, which was the main source of write-lock contention behind the
/// "stuck at 99 %" stall.
///
/// Resolving every class afterwards, in topological (dependency-first)
/// order, pre-populates the `resolved_class_cache` so the diagnostic
/// pass finds every dependency of a type it resolves already cached,
/// which is what keeps `resolve_class_fully_inner` out of the unbounded
/// mutual recursion that used to overflow the stack.
///
/// The `(uri, content)` pairs come back so the diagnostic pass can reuse
/// them without re-reading.  With `trace`, each file is named on stderr
/// as it is parsed.
pub(super) fn index_project(
    backend: &Backend,
    root: &Path,
    files: &[PathBuf],
    trace: bool,
) -> IndexedProject {
    let parse_t0 = Instant::now();
    // The unknown-member check asks for the subtypes of a class across the
    // whole class index; reading their headers alongside the parse and
    // the population keeps the first diagnostic that needs them waiting
    // for less.
    let header_backend = backend.clone_for_blocking();
    std::thread::spawn(move || header_backend.warm_header_subtypes());
    let file_data = super::parse_user_files(backend, root, files, trace);
    let parse_elapsed = parse_t0.elapsed();
    let populate_t0 = Instant::now();

    crate::laravel::discover_laravel_resources(backend);

    // The toposorted FQN list is snapshotted while holding the
    // uri_classes_index read lock, then the lock is dropped before
    // resolving: resolution may call find_or_load_class, which takes
    // write locks on uri_classes_index.
    let sorted_fqns = {
        let uri_classes_index = backend.symbols.uri_classes_index.read();
        crate::toposort::toposort_from_uri_classes_index(&uri_classes_index)
    };
    // `populate_from_sorted` fans the list out over its own large-stack
    // workers, so this needs no wrapper thread of its own.
    let class_loader =
        |name: Fqn<'_>| -> Option<Arc<ClassInfo>> { backend.find_or_load_class(&name) };
    crate::virtual_members::populate_from_sorted(
        &sorted_fqns,
        &backend.resolved_class_cache,
        &class_loader,
    );

    // Blade templates parsed before their controllers saw no `view()`
    // call sites.  With every user file parsed, re-run call-site
    // inference and re-parse the templates whose inferred set changed, so
    // the diagnostic pass sees them with injected variables in scope.
    //
    // In a Laravel project the diagnostic pass asks for the whole
    // workspace (routes, config writes, translations, the auth model),
    // and left to itself it builds that index from inside a diagnostic
    // worker, refreshing the templates again while other workers are
    // diagnosing them.  Settling it here does that refresh once, after
    // the resource files are indexed, the way the editor does.  On a
    // full run the files are already parsed, so this only adds the walk.
    // A Symfony project's service IDs and parameters are declared in its
    // YAML and XML configuration, a project's Twig templates are found
    // only by that walk, and a Yii project's routes are declared in its
    // `config/`, which no autoloader names.
    if backend.resolved_class_cache.read().is_laravel_enabled()
        || backend.reads_service_container()
        || backend.is_twig_project()
        || backend.is_yii_project()
    {
        backend.ensure_workspace_index_ready_with_progress(None);
    } else {
        backend.refresh_blade_injected_vars();
        backend.refresh_tempest_inference();
    }

    IndexedProject {
        file_data,
        parse_elapsed,
        populate_elapsed: populate_t0.elapsed(),
    }
}

/// Render `diagnostics` in the requested format and return the process
/// exit code: `0` when the project is clean, `1` when it is not.
pub(super) fn report(
    diagnostics: &[(String, Vec<FileDiagnostic>)],
    file_count: usize,
    output_format: OutputFormat,
    use_colour: bool,
) -> i32 {
    if diagnostics.is_empty() {
        dispatch_report(
            output_format,
            || print_success_box(" [OK] No errors ", use_colour),
            || {}, // no output on success
            || print_json_output(&[], 0),
        );
        return 0;
    }

    let total_errors: usize = diagnostics.iter().map(|(_, diags)| diags.len()).sum();

    dispatch_report(
        output_format,
        || {
            for (path, file_diagnostics) in diagnostics {
                print_file_table(path, file_diagnostics, use_colour);
            }
            print_error_box(total_errors, file_count, use_colour);
        },
        || print_github_annotations(diagnostics),
        || print_json_output(diagnostics, total_errors),
    );

    1
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    /// Open the project in `root`, select `selected` alone, and index it the
    /// way `analyze` does before its diagnostic pass.
    async fn index_selected(root: &Path, selected: &str) -> Backend {
        let OpenedProject { backend, files } =
            open_project(root, Config::default(), &[root.join(selected)])
                .await
                .expect("the selected file should be found");
        index_project(&backend, root, &files, false);
        backend
    }

    fn write_project(root: &Path, require: &str) {
        std::fs::write(
            root.join("composer.json"),
            format!(
                r#"{{ "require": {{ {require} }}, "autoload": {{ "psr-4": {{ "App\\": "app/" }} }} }}"#
            ),
        )
        .unwrap();
        std::fs::create_dir_all(root.join("app")).unwrap();
        std::fs::write(
            root.join("app/Helper.php"),
            "<?php\nnamespace App;\nclass Helper {}\n",
        )
        .unwrap();
        std::fs::create_dir_all(root.join("routes")).unwrap();
        std::fs::write(root.join("routes/web.php"), "<?php\n").unwrap();
    }

    /// A Laravel project's diagnostics ask for the whole workspace.  The
    /// index has to be complete before the pass starts, even when the run
    /// is limited to one file, so no diagnostic worker builds it (and
    /// re-types the Blade templates) while others are diagnosing.
    #[cfg(feature = "laravel")]
    #[tokio::test]
    async fn laravel_index_is_settled_before_diagnostics() {
        let dir = tempfile::tempdir().unwrap();
        write_project(dir.path(), r#""laravel/framework": "^11.0""#);

        let backend = index_selected(dir.path(), "app/Helper.php").await;

        assert!(backend.workspace_index.indexed.load(Ordering::Acquire));
        let routes_uri = crate::util::path_to_uri(&dir.path().join("routes/web.php"));
        assert!(
            backend.symbol_map_for(&routes_uri).is_some(),
            "files outside the selection should be indexed"
        );
    }

    /// Nothing a plain project diagnoses needs the whole workspace indexed, so
    /// a run limited to one file does not pay for that up front.
    #[tokio::test]
    async fn plain_project_skips_the_workspace_walk() {
        let dir = tempfile::tempdir().unwrap();
        write_project(dir.path(), r#""php": ">=8.1""#);

        let backend = index_selected(dir.path(), "app/Helper.php").await;

        assert!(!backend.workspace_index.indexed.load(Ordering::Acquire));
    }
}
