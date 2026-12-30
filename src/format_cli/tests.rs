//! The `format` command's contract with a CI pipeline: a formatted
//! project passes, an unformatted one fails and names the files, and a
//! run without `--check` leaves the project passing.

use std::path::{Path, PathBuf};

use super::*;

/// A workspace holding `files`, plus the `composer.json` that makes
/// `resources/views` a Blade view directory and `src/` a PSR-4 root.
fn workspace(files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("failed to create temp dir");
    write_file(
        dir.path(),
        "composer.json",
        r#"{"autoload": {"psr-4": {"App\\": "src/"}}}"#,
    );
    for (path, content) in files {
        write_file(dir.path(), path, content);
    }
    dir
}

fn write_file(root: &Path, path: &str, content: &str) {
    let path = root.join(path);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("failed to create parent directory");
    }
    std::fs::write(path, content).expect("failed to write file");
}

fn read_file(root: &Path, path: &str) -> String {
    std::fs::read_to_string(root.join(path)).expect("failed to read file")
}

fn options(root: &Path, check: bool) -> FormatOptions {
    FormatOptions {
        workspace_root: root.to_path_buf(),
        path_filters: Vec::new(),
        check,
        indent: "    ".to_string(),
        // No terminal to draw a progress bar on, and no ANSI in an
        // assertion.
        use_colour: false,
        output_format: OutputFormat::Table,
        // Never the machine's own: the run must be decided by the
        // project alone.
        global_config: None,
    }
}

/// The paths `collect` reports as unformatted.
fn unformatted(root: &Path, check: bool) -> Vec<String> {
    let outcomes = collect(&options(root, check)).expect("expected a run");
    assert!(
        outcomes.failures.is_empty(),
        "unexpected failures: {:?}",
        outcomes
            .failures
            .iter()
            .map(|f| format!("{}: {}", f.display_path, f.message))
            .collect::<Vec<_>>()
    );
    outcomes
        .reformatted
        .iter()
        .map(|f| f.display_path.replace('\\', "/"))
        .collect()
}

/// A PHP file the built-in formatter leaves alone, and a Blade template
/// the built-in reindenter leaves alone.
const FORMATTED_PHP: &str = "<?php\n\nnamespace App;\n\nclass Foo {}\n";
const FORMATTED_BLADE: &str = "@if ($x)\n    <p>hello</p>\n@endif\n";

#[test]
fn check_passes_on_a_formatted_project() {
    let dir = workspace(&[
        ("src/Foo.php", FORMATTED_PHP),
        ("resources/views/home.blade.php", FORMATTED_BLADE),
    ]);

    assert_eq!(unformatted(dir.path(), true), Vec::<String>::new());
    assert_eq!(run(options(dir.path(), true)), 0);
}

#[cfg(feature = "laravel")]
#[test]
fn check_names_an_unformatted_blade_template_without_writing_it() {
    let unindented = "@if ($x)\n<p>hello</p>\n@endif\n";
    let dir = workspace(&[
        ("src/Foo.php", FORMATTED_PHP),
        ("resources/views/home.blade.php", unindented),
    ]);

    assert_eq!(
        unformatted(dir.path(), true),
        vec!["resources/views/home.blade.php".to_string()]
    );
    assert_eq!(run(options(dir.path(), true)), 2);
    assert_eq!(
        read_file(dir.path(), "resources/views/home.blade.php"),
        unindented,
        "--check must not write"
    );
}

#[test]
fn check_names_an_unformatted_php_file_without_writing_it() {
    let unformatted_php = "<?php\nnamespace App;\nclass Foo    {}\n";
    let dir = workspace(&[("src/Foo.php", unformatted_php)]);

    assert_eq!(
        unformatted(dir.path(), true),
        vec!["src/Foo.php".to_string()]
    );
    assert_eq!(run(options(dir.path(), true)), 2);
    assert_eq!(
        read_file(dir.path(), "src/Foo.php"),
        unformatted_php,
        "--check must not write"
    );
}

#[cfg(feature = "laravel")]
#[test]
fn formatting_rewrites_the_files_and_a_second_run_is_a_no_op() {
    let dir = workspace(&[
        ("src/Foo.php", "<?php\nnamespace App;\nclass Foo    {}\n"),
        (
            "resources/views/home.blade.php",
            "@if ($x)\n<p>hi</p>\n@endif\n",
        ),
    ]);

    assert_eq!(run(options(dir.path(), false)), 0);
    assert_eq!(
        read_file(dir.path(), "resources/views/home.blade.php"),
        "@if ($x)\n    <p>hi</p>\n@endif\n"
    );
    let php = read_file(dir.path(), "src/Foo.php");
    assert_ne!(php, "<?php\nnamespace App;\nclass Foo    {}\n");

    // The point of the command: once it has run, `--check` passes.
    assert_eq!(unformatted(dir.path(), true), Vec::<String>::new());
    assert_eq!(run(options(dir.path(), false)), 0);
    assert_eq!(read_file(dir.path(), "src/Foo.php"), php);
}

#[cfg(feature = "laravel")]
#[test]
fn a_path_filter_restricts_the_run() {
    let dir = workspace(&[
        ("src/Foo.php", "<?php\nnamespace App;\nclass Foo    {}\n"),
        (
            "resources/views/home.blade.php",
            "@if ($x)\n<p>hi</p>\n@endif\n",
        ),
    ]);

    let mut opts = options(dir.path(), true);
    opts.path_filters = vec![dir.path().join("resources")];
    let outcomes = collect(&opts).expect("expected a run");

    assert_eq!(
        outcomes
            .reformatted
            .iter()
            .map(|f| f.display_path.replace('\\', "/"))
            .collect::<Vec<_>>(),
        vec!["resources/views/home.blade.php".to_string()],
        "the filtered-out PHP file is unformatted too, but out of scope"
    );
}

/// A Twig template the built-in formatter changes, and what it makes of it.
#[cfg(feature = "twig")]
const UNFORMATTED_TWIG: &str = "{% if x %}\n<p>{{x}}</p>\n{% endif %}\n";
#[cfg(feature = "twig")]
const FORMATTED_TWIG: &str = "{% if x %}\n    <p>{{ x }}</p>\n{% endif %}\n";

#[cfg(feature = "twig")]
#[test]
fn twig_templates_are_formatted_with_the_php_files() {
    let dir = workspace(&[
        ("src/Foo.php", FORMATTED_PHP),
        ("templates/page.html.twig", UNFORMATTED_TWIG),
        ("templates/done.html.twig", FORMATTED_TWIG),
    ]);

    assert_eq!(
        unformatted(dir.path(), true),
        vec!["templates/page.html.twig".to_string()]
    );
    assert_eq!(run(options(dir.path(), true)), 2);
    assert_eq!(
        read_file(dir.path(), "templates/page.html.twig"),
        UNFORMATTED_TWIG
    );

    assert_eq!(run(options(dir.path(), false)), 0);
    assert_eq!(
        read_file(dir.path(), "templates/page.html.twig"),
        FORMATTED_TWIG
    );
    assert_eq!(run(options(dir.path(), true)), 0);

    // The command line says how wide a level is, as the editor does.
    let mut two_spaces = options(dir.path(), false);
    two_spaces.indent = "  ".to_string();
    assert_eq!(run(two_spaces), 0);
    assert_eq!(
        read_file(dir.path(), "templates/page.html.twig"),
        "{% if x %}\n  <p>{{ x }}</p>\n{% endif %}\n"
    );
}

/// No autoload rule says where the templates are, so they are found
/// wherever the project keeps them, whatever it autoloads its classes from.
#[cfg(feature = "twig")]
#[test]
fn twig_templates_are_found_all_over_the_project() {
    let dir = workspace(&[
        ("templates/page.html.twig", UNFORMATTED_TWIG),
        ("web/theme/node.html.twig", UNFORMATTED_TWIG),
        ("lib/skipped/a.html.twig", UNFORMATTED_TWIG),
        ("lib/unchecked/b.html.twig", UNFORMATTED_TWIG),
        ("vendor/acme/lib/c.html.twig", UNFORMATTED_TWIG),
        ("templates/page.html", UNFORMATTED_TWIG),
        (
            ".phpantom.toml",
            "[indexing]\nstrategy = \"composer\"\nexclude = [\"lib/skipped\"]\n\
             [diagnostics]\nexclude = [\"lib/unchecked\"]\n",
        ),
    ]);
    let named = |paths: &[&str]| {
        let mut options = options(dir.path(), true);
        options.path_filters = paths.iter().map(PathBuf::from).collect();
        let outcomes = collect(&options)?;
        Some(
            outcomes
                .reformatted
                .iter()
                .map(|file| file.display_path.replace('\\', "/"))
                .collect::<Vec<_>>(),
        )
    };

    assert_eq!(
        named(&[]).unwrap(),
        ["templates/page.html.twig", "web/theme/node.html.twig"]
    );
    assert_eq!(named(&["web"]).unwrap(), ["web/theme/node.html.twig"]);
    // Naming a file is asking for it, and naming a directory in `vendor`
    // is asking for what is in it.
    assert_eq!(
        named(&["lib/skipped/a.html.twig", "vendor/acme"]).unwrap(),
        ["lib/skipped/a.html.twig", "vendor/acme/lib/c.html.twig"]
    );
    // Whether an `.html` file is a template takes an index of the project.
    assert_eq!(named(&["templates/page.html"]), None);
}

/// Files that nothing formats are not reported as formatted.
#[test]
fn a_missing_tool_leaves_its_files_out_of_the_run() {
    let dir = workspace(&[]);
    let mut strategies = Strategies::resolve(dir.path(), &Config::default(), PhpVersion::default());
    strategies.twig = FormattingStrategy::Unavailable(Tool::TwigCsFixer);

    let php = (Kind::Php, PathBuf::from("src/Foo.php"));
    let twig = (Kind::Twig, PathBuf::from("templates/page.html.twig"));
    let mut files = vec![php.clone(), twig.clone()];
    assert_eq!(
        keep_formatted(&mut files, &strategies),
        ["PHP with the built-in formatter"]
    );
    assert_eq!(files, [php]);

    let mut files = vec![twig];
    assert!(keep_formatted(&mut files, &strategies).is_empty());
    assert!(files.is_empty());
}

/// The same goes for the templates of a project that has their formatting
/// turned off.
#[cfg(feature = "twig")]
#[test]
fn templates_can_be_left_out_in_the_mago_toml() {
    let dir = workspace(&[
        ("src/Foo.php", FORMATTED_PHP),
        ("templates/page.html.twig", UNFORMATTED_TWIG),
        ("mago.toml", "[twig.formatter]\nenabled = false\n"),
    ]);
    let outcomes = collect(&options(dir.path(), true)).unwrap();
    assert!(outcomes.reformatted.is_empty());
    assert_eq!(outcomes.file_count, 1);
}

const UNFORMATTED_CLASS: &str = "<?php\nnamespace App;\nclass Foo    {}\n";

/// A `mago.toml` keeps files out of formatting whether the run covers the
/// project or names them, as it does for `mago fmt`.
#[test]
fn files_the_mago_toml_excludes_are_left_alone() {
    let dir = workspace(&[
        ("src/Foo.php", UNFORMATTED_CLASS),
        ("src/Generated/Foo.php", UNFORMATTED_CLASS),
        ("src/GeneratedToo/Foo.php", UNFORMATTED_CLASS),
        ("src/Cache/Deep/Foo.php", UNFORMATTED_CLASS),
        (
            "mago.toml",
            "[source]\nexcludes = [\"src/Cache/**\"]\n\
             [formatter]\nexcludes = [\"src/Generated\"]\n",
        ),
    ]);
    assert_eq!(
        unformatted(dir.path(), true),
        ["src/Foo.php", "src/GeneratedToo/Foo.php"]
    );

    let mut named = options(dir.path(), false);
    named.path_filters = vec![PathBuf::from("src/Generated/Foo.php")];
    assert_eq!(run(named), 0);
    assert_eq!(
        read_file(dir.path(), "src/Generated/Foo.php"),
        UNFORMATTED_CLASS
    );
}

/// Excludes and settings add up over the files a config extends, and a path
/// in any of them is relative to the project.
#[test]
fn the_configs_a_mago_config_extends_are_followed() {
    let dir = workspace(&[
        ("src/Foo.php", "<?php\n\nif ($a) {\n  echo 1;\n}\n"),
        ("src/Bar.php", UNFORMATTED_CLASS),
        ("src/Shared/Foo.php", UNFORMATTED_CLASS),
        ("src/Own/Foo.php", UNFORMATTED_CLASS),
        (
            "mago.yaml",
            "extends: standards/mago.toml\nsource: {excludes: [src/Own]}\n",
        ),
        (
            "standards/mago.toml",
            "[source]\nexcludes = [\"src/Shared\"]\n[formatter]\ntab-width = 2\n",
        ),
    ]);
    assert_eq!(unformatted(dir.path(), true), ["src/Bar.php"]);
}

/// Projects keep Blade templates from Mago because it cannot read them.
#[cfg(feature = "laravel")]
#[test]
fn blade_templates_the_mago_toml_excludes_are_still_formatted() {
    let dir = workspace(&[
        (
            "resources/views/a.blade.php",
            "@if ($x)\n<p>x</p>\n@endif\n",
        ),
        ("mago.toml", "[source]\nexcludes = [\"resources\"]\n"),
    ]);
    assert_eq!(
        unformatted(dir.path(), true),
        ["resources/views/a.blade.php"]
    );
}

#[cfg(feature = "twig")]
#[test]
fn templates_the_mago_toml_excludes_are_left_alone() {
    let dir = workspace(&[
        ("templates/a.html.twig", UNFORMATTED_TWIG),
        ("templates/php/b.html.twig", UNFORMATTED_TWIG),
        ("templates/twig/c.html.twig", UNFORMATTED_TWIG),
        ("cache/d.html.twig", UNFORMATTED_TWIG),
        (
            "mago.toml",
            "[source]\nexcludes = [\"cache\"]\n\
             [formatter]\nexcludes = [\"templates/php\"]\n\
             [twig.formatter]\nexcludes = [\"templates/twig/*\"]\n",
        ),
    ]);
    // `[formatter]` is about PHP files.
    assert_eq!(
        unformatted(dir.path(), true),
        ["templates/a.html.twig", "templates/php/b.html.twig"]
    );
}

/// Which files a broken exclude was meant for is unknown, so the run fails
/// instead of formatting them.
#[test]
fn an_invalid_exclude_fails_the_run_and_formats_nothing() {
    let dir = workspace(&[
        ("src/Foo.php", UNFORMATTED_CLASS),
        ("mago.toml", "[formatter]\nexcludes = [\"src/[*\"]\n"),
    ]);
    assert_eq!(run(options(dir.path(), false)), 1);
    assert_eq!(read_file(dir.path(), "src/Foo.php"), UNFORMATTED_CLASS);
}

#[test]
fn a_template_whose_whitespace_is_output_is_left_alone() {
    // A mail template's leading spaces are Markdown, so no formatter may
    // touch them; `--check` must not fail a project for having one.
    let dir = workspace(&[(
        "resources/views/mail/welcome.blade.php",
        "@component('mail::message')\n<p>hello</p>\n@endcomponent\n",
    )]);

    assert_eq!(unformatted(dir.path(), true), Vec::<String>::new());
}

#[test]
fn formatting_disabled_in_config_reports_no_run_at_all() {
    let dir = workspace(&[("src/Foo.php", "<?php\nnamespace App;\nclass Foo    {}\n")]);
    write_file(
        dir.path(),
        ".phpantom.toml",
        "[formatting]\nenabled = false\n",
    );

    assert!(
        collect(&options(dir.path(), true)).is_none(),
        "a disabled formatter has nothing to enforce"
    );
    assert_eq!(run(options(dir.path(), true)), 0);
}

#[test]
fn every_external_tool_disabled_still_formats_with_the_builtin_formatter() {
    let dir = workspace(&[("src/Foo.php", "<?php\nnamespace App;\nclass Foo    {}\n")]);
    write_file(
        dir.path(),
        ".phpantom.toml",
        "[formatting]\npint = \"\"\nphp-cs-fixer = \"\"\nphpcbf = \"\"\n",
    );

    assert_eq!(
        unformatted(dir.path(), true),
        vec!["src/Foo.php".to_string()]
    );
    assert_eq!(run(options(dir.path(), true)), 2);
}

// ── Machine-readable output ─────────────────────────────────────────

fn sample() -> (Vec<Reformatted>, Vec<Failure>) {
    (
        vec![Reformatted {
            display_path: "resources/views/home.blade.php".to_string(),
            abs_path: PathBuf::from("/ws/resources/views/home.blade.php"),
            formatted: None,
        }],
        vec![Failure {
            display_path: "src/Foo.php".to_string(),
            message: "pint failed".to_string(),
        }],
    )
}

#[test]
fn check_annotates_an_unformatted_file_as_an_error() {
    let (reformatted, _) = sample();
    assert_eq!(
        github_annotations(&reformatted, &[], true),
        vec![
            "::error file=resources/views/home.blade.php,line=1,col=0,title=format::File is not formatted. Run `phpantom_lsp format`.".to_string(),
        ]
    );
}

#[test]
fn a_write_run_annotates_a_reformatted_file_as_a_notice() {
    let (reformatted, _) = sample();
    assert_eq!(
        github_annotations(&reformatted, &[], false),
        vec![
            "::notice file=resources/views/home.blade.php,line=1,col=0,title=format::File was reformatted.".to_string(),
        ]
    );
}

#[test]
fn a_failure_is_always_an_error_annotation() {
    let (_, failures) = sample();
    assert_eq!(
        github_annotations(&[], &failures, false),
        vec!["::error file=src/Foo.php,line=1,col=0,title=format::pint failed".to_string(),]
    );
}

#[test]
fn json_lists_the_files_and_the_failures() {
    let (reformatted, failures) = sample();
    let parsed: serde_json::Value =
        serde_json::from_str(&json_report(&reformatted, &failures, true)).expect("valid json");
    assert_eq!(
        parsed["totals"],
        serde_json::json!({ "files": 1, "errors": 1, "check": true })
    );
    assert_eq!(
        parsed["files"],
        serde_json::json!(["resources/views/home.blade.php"])
    );
    assert_eq!(
        parsed["errors"],
        serde_json::json!([{ "file": "src/Foo.php", "message": "pint failed" }])
    );
}

#[test]
fn json_of_a_clean_run_has_empty_lists() {
    let parsed: serde_json::Value =
        serde_json::from_str(&json_report(&[], &[], false)).expect("valid json");
    assert_eq!(
        parsed["totals"],
        serde_json::json!({ "files": 0, "errors": 0, "check": false })
    );
    assert_eq!(parsed["files"], serde_json::json!([]));
    assert_eq!(parsed["errors"], serde_json::json!([]));
}

/// A project, and a sibling directory holding a badly formatted file that
/// is not part of it.
fn project_beside_outside_file(unformatted_php: &str) -> (tempfile::TempDir, PathBuf, PathBuf) {
    let base = tempfile::tempdir().expect("failed to create temp dir");
    let root = base.path().join("ws");
    let outside = base.path().join("outside");
    write_file(
        &root,
        "composer.json",
        r#"{"autoload": {"psr-4": {"App\\": "src/"}}}"#,
    );
    write_file(&root, "src/Foo.php", unformatted_php);
    write_file(&outside, "Out.php", unformatted_php);
    (base, root, outside)
}

#[cfg(unix)]
#[test]
fn formatting_leaves_files_behind_a_symlink_out_of_the_project_alone() {
    let unformatted_php = "<?php\nnamespace App;\nclass Foo    {}\n";
    let (_base, root, outside) = project_beside_outside_file(unformatted_php);
    std::os::unix::fs::symlink(&outside, root.join("src/leak")).unwrap();

    assert_eq!(run(options(&root, false)), 0);
    assert_ne!(read_file(&root, "src/Foo.php"), unformatted_php);
    assert_eq!(read_file(&outside, "Out.php"), unformatted_php);
}

#[test]
fn formatting_leaves_an_include_path_outside_the_project_alone() {
    let unformatted_php = "<?php\nnamespace App;\nclass Foo    {}\n";
    let (_base, root, outside) = project_beside_outside_file(unformatted_php);
    write_file(
        &root,
        ".phpantom.toml",
        "[indexing]\ninclude = [\"../outside\"]\n",
    );

    assert_eq!(run(options(&root, false)), 0);
    assert_ne!(read_file(&root, "src/Foo.php"), unformatted_php);
    assert_eq!(read_file(&outside, "Out.php"), unformatted_php);
}

/// Naming a path on the command line is asking for it, wherever it is.
#[cfg(unix)]
#[test]
fn formatting_follows_a_symlink_the_user_named() {
    let unformatted_php = "<?php\nnamespace App;\nclass Foo    {}\n";
    let (_base, root, outside) = project_beside_outside_file(unformatted_php);
    std::os::unix::fs::symlink(&outside, root.join("src/leak")).unwrap();

    let mut options = options(&root, false);
    options.path_filters = vec![PathBuf::from("src/leak")];
    assert_eq!(run(options), 0);
    assert_ne!(read_file(&outside, "Out.php"), unformatted_php);
}
