use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use crate::Backend;
use crate::config::FormattingConfig;

use super::external::write_sibling_temp_file;
use super::mago::{MagoExcludes, format_with_mago, load_mago_format_settings, to_mago_php_version};
use super::{
    FormattingStrategy, Language, Tool, compute_edits, compute_range_edits, execute_strategy,
    resolve_strategy, resolve_strategy_with,
};
use tower_lsp_server::gen_lsp_types::{Position, Range};

// ── compute_edits ───────────────────────────────────────────────

#[test]
fn compute_edits_no_change() {
    let content = "<?php\necho 'hello';\n";
    let edits = compute_edits(content, content);
    assert!(edits.is_empty());
}

#[test]
fn compute_edits_with_change() {
    let original = "<?php\necho 'hello';\n";
    let formatted = "<?php\n\necho 'hello';\n";
    let edits = compute_edits(original, formatted);
    assert_eq!(edits.len(), 1);
    let edit = &edits[0];
    assert_eq!(edit.range.start.line, 0);
    assert_eq!(edit.range.start.character, 0);
    assert_eq!(edit.range.end.line, 2);
    assert_eq!(edit.range.end.character, 0);
    assert_eq!(edit.new_text, formatted);
}

#[test]
fn compute_edits_empty_original() {
    let original = "";
    let formatted = "<?php\n";
    let edits = compute_edits(original, formatted);
    assert_eq!(edits.len(), 1);
    let edit = &edits[0];
    assert_eq!(edit.range.start.line, 0);
    assert_eq!(edit.range.start.character, 0);
    assert_eq!(edit.range.end.line, 0);
    assert_eq!(edit.range.end.character, 0);
}

#[test]
fn compute_edits_no_trailing_newline() {
    let original = "<?php\necho 'hello';";
    let formatted = "<?php\necho 'hello';\n";
    let edits = compute_edits(original, formatted);
    assert_eq!(edits.len(), 1);
    let edit = &edits[0];
    assert_eq!(edit.range.end.line, 1);
    assert_eq!(edit.range.end.character, 13);
}

// ── compute_range_edits ─────────────────────────────────────────

fn lines(start: u32, end: u32) -> Range {
    Range {
        start: Position {
            line: start,
            character: 0,
        },
        end: Position {
            line: end,
            character: 3,
        },
    }
}

fn format_range(original: &str, formatted: &str, range: Range) -> String {
    let edits = compute_range_edits(original, formatted, range);
    crate::text_position::apply_text_edits(original, &edits)
}

#[test]
fn range_edits_no_change() {
    let content = "<?php\necho 'hello';\n";
    assert!(compute_range_edits(content, content, lines(0, 1)).is_empty());
}

#[test]
fn range_edits_keep_changes_outside_the_range() {
    let original = "<?php\nif($a){\nfoo();\n}\nif($b){\nbar();\n}\n";
    let formatted = "<?php\nif ($a) {\n    foo();\n}\nif ($b) {\n    bar();\n}\n";

    assert_eq!(
        format_range(original, formatted, lines(5, 5)),
        "<?php\nif($a){\nfoo();\n}\nif($b){\n    bar();\n}\n"
    );
    assert_eq!(
        format_range(original, formatted, lines(1, 3)),
        "<?php\nif ($a) {\n    foo();\n}\nif($b){\nbar();\n}\n"
    );
}

#[test]
fn range_edits_whole_line_selection_excludes_the_line_it_ends_on() {
    let original = "<?php\nfoo( );\nbar( );\n";
    let formatted = "<?php\nfoo();\nbar();\n";
    let range = Range {
        start: Position {
            line: 1,
            character: 0,
        },
        end: Position {
            line: 2,
            character: 0,
        },
    };

    assert_eq!(
        format_range(original, formatted, range),
        "<?php\nfoo();\nbar( );\n"
    );
}

#[test]
fn range_edits_include_a_hunk_that_straddles_the_range() {
    let original = "<?php\n$a = [\n1,\n2];\n";
    let formatted = "<?php\n$a = [1, 2];\n";

    assert_eq!(format_range(original, formatted, lines(2, 2)), formatted);
}

#[test]
fn range_edits_include_lines_inserted_at_the_edge_of_the_range() {
    let original = "<?php\nfunction a() {}\nfunction b() {}\n";
    let formatted = "<?php\n\nfunction a() {}\n\nfunction b() {}\n";

    assert_eq!(
        format_range(original, formatted, lines(1, 1)),
        "<?php\n\nfunction a() {}\n\nfunction b() {}\n"
    );
    assert_eq!(
        format_range(original, formatted, lines(2, 2)),
        "<?php\nfunction a() {}\n\nfunction b() {}\n"
    );
}

#[test]
fn range_edits_respaced_lines_apply_one_at_a_time() {
    let original = "<?php\nif ($a) {\nfoo();\nbar();\n}\n";
    let formatted = "<?php\nif ($a) {\n    foo();\n    bar();\n}\n";

    assert_eq!(
        format_range(original, formatted, lines(3, 3)),
        "<?php\nif ($a) {\nfoo();\n    bar();\n}\n"
    );
}

#[test]
fn range_edits_moved_lines_go_together() {
    let original = "<?php\nuse B;\nuse C;\nuse A;\n\nfoo( );\n";
    let formatted = "<?php\nuse A;\nuse B;\nuse C;\n\nfoo();\n";

    // The diff inserts `use A;` at the top and deletes it at the bottom.
    assert_eq!(
        format_range(original, formatted, lines(1, 1)),
        "<?php\nuse A;\nuse B;\nuse C;\n\nfoo( );\n"
    );
    assert_eq!(
        format_range(original, formatted, lines(3, 3)),
        "<?php\nuse A;\nuse B;\nuse C;\n\nfoo( );\n"
    );
    assert_eq!(
        format_range(original, formatted, lines(5, 5)),
        "<?php\nuse B;\nuse C;\nuse A;\n\nfoo();\n"
    );
}

#[test]
fn range_edits_last_line_without_trailing_newline() {
    let original = "<?php\nfoo( );\nbar( );";
    let formatted = "<?php\nfoo();\nbar();\n";

    assert_eq!(
        format_range(original, formatted, lines(2, 2)),
        "<?php\nfoo( );\nbar();\n"
    );
}

#[test]
fn range_edits_use_utf16_columns() {
    let original = "<?php\n$s = 'æø'; foo( );";
    let formatted = "<?php\n$s = 'æø';\nfoo();\n";

    let edits = compute_range_edits(original, formatted, lines(1, 1));
    assert_eq!(edits.len(), 1);
    assert_eq!(edits[0].range.end.line, 1);
    assert_eq!(edits[0].range.end.character, 18);
}

// ── resolve_strategy ────────────────────────────────────────────

#[test]
fn strategy_default_config_no_composer_is_builtin() {
    let config = FormattingConfig::default();
    let strategy = resolve_strategy(None, &config, None, None, None);
    assert!(matches!(strategy, FormattingStrategy::BuiltIn(None)));
}

#[test]
fn strategy_builtin_carries_mago_config_when_composer_tools_uninstalled() {
    // laravel/pint is declared in require-dev but its binary is not
    // present in the tempdir's vendor/bin, so the strategy falls back
    // to the built-in formatter — which then picks up the mago.toml.
    let dir = tempfile::tempdir().unwrap();
    let config = FormattingConfig::default();
    let composer: crate::composer::ComposerPackage = serde_json::from_value(serde_json::json!({
        "require-dev": { "laravel/pint": "^1.0" }
    }))
    .unwrap();
    std::fs::write(
        dir.path().join("mago.toml"),
        "[formatter]\npreset = \"psr-12\"\n",
    )
    .unwrap();
    let strategy = resolve_strategy(Some(dir.path()), &config, None, Some(&composer), None);

    match strategy {
        FormattingStrategy::BuiltIn(path) => {
            assert_eq!(path.unwrap(), dir.path().join("mago.toml"))
        }
        other => panic!("Expected BuiltIn with mago.toml, got {:?}", other),
    }
}

#[test]
fn mago_toml_settings_are_loaded_for_embedded_formatter() {
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("mago.toml");
    std::fs::write(
        &config_path,
        "[formatter]\npreset = \"psr-12\"\nprint-width = 80\nuse-tabs = true\n",
    )
    .unwrap();

    let settings = load_mago_format_settings(&config_path).unwrap();
    assert_eq!(settings.print_width, 80);
    assert!(settings.use_tabs);
}

/// Which of `files` a project with this `mago.toml` excludes from the PHP
/// formatter.
fn excluded<'a>(mago_toml: &str, files: &[&'a str]) -> Vec<&'a str> {
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("mago.toml");
    std::fs::write(&config_path, mago_toml).unwrap();
    for file in files {
        let path = dir.path().join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "<?php\n").unwrap();
    }
    let excludes = MagoExcludes::load(&config_path, Language::Php)
        .unwrap()
        .expect("expected excludes");
    files
        .iter()
        .copied()
        .filter(|file| excludes.contains(&dir.path().join(file)))
        .collect()
}

#[test]
fn mago_excludes_match_the_way_mago_matches_them() {
    let files = ["a/b.php", "a/c/d.php", "ab/e.php"];

    // A path is a file or a directory, never a part of a name.
    for entry in ["a", "a/", "./a", "a/*", "a/**", "./a/**"] {
        assert_eq!(
            excluded(&format!("source.excludes = [\"{entry}\"]"), &files),
            ["a/b.php", "a/c/d.php"],
            "{entry}"
        );
    }
    assert_eq!(
        excluded("formatter.excludes = [\"a/b.php\"]", &files),
        ["a/b.php"]
    );
    // Mago reads the types of these and formats none of them.
    assert_eq!(excluded("source.includes = [\"ab\"]", &files), ["ab/e.php"]);
}

/// The project's own folder is a name, whatever characters it holds.
#[test]
fn mago_excludes_take_the_workspace_literally() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("app [v2] {old}");
    let file = root.join("a/b.php");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "<?php\n").unwrap();
    let config_path = root.join("mago.toml");
    std::fs::write(&config_path, "source.excludes = [\"./a/**\"]").unwrap();

    let excludes = MagoExcludes::load(&config_path, Language::Php)
        .unwrap()
        .expect("expected excludes");
    assert!(excludes.contains(&file));
    assert!(!excludes.contains(&root.join("ab/e.php")));
}

#[test]
fn mago_excludes_follow_the_glob_options() {
    let files = ["a/b.php", "a/c/d.php"];
    let with = |option: &str, exclude: &str| {
        excluded(
            &format!("[source]\nexcludes = [\"{exclude}\"]\n[source.glob]\n{option} = true\n"),
            &files,
        )
    };

    assert_eq!(with("empty-alternates", "a/*.php"), files);
    assert_eq!(with("literal-separator", "a/*.php"), ["a/b.php"]);
    // Mago does not walk into a directory whose contents are all named.
    assert_eq!(with("literal-separator", "a/*"), files);
    assert!(with("literal-separator", "A/*").is_empty());
    assert_eq!(with("case-insensitive", "A/*"), files);

    // Unless it is one the project tells it to walk.
    assert_eq!(
        excluded(
            "[source]\npaths = [\"a\"]\nexcludes = [\"a/*\"]\nglob.literal-separator = true\n",
            &files
        ),
        ["a/b.php"]
    );
}

/// The editor asks for one file at a time, or for a selection in it.
#[test]
fn the_editor_leaves_files_the_mago_toml_excludes_alone() {
    let dir = project_with("mago.toml", "[formatter]\nexcludes = [\"generated\"]\n");
    let backend = Backend::new_headless();
    let strategy = FormattingStrategy::BuiltIn(Some(dir.path().join("mago.toml")));
    let content = "<?php\necho   'hello' ;\n";
    let range = Range {
        start: Position {
            line: 1,
            character: 0,
        },
        end: Position {
            line: 1,
            character: 5,
        },
    };

    for (file, formats) in [("generated/a.php", false), ("src/a.php", true)] {
        let path = dir.path().join(file);
        let cancelled = AtomicBool::new(false);
        let whole = backend.format_content(&strategy, &path, content, &cancelled);
        assert_eq!(whole.unwrap().is_some(), formats, "{file}");
        let part = backend.format_range_content(&strategy, &path, content, range, &cancelled);
        assert_eq!(part.unwrap().is_some(), formats, "{file}");
    }
}

#[test]
fn malformed_mago_toml_returns_error_not_panic() {
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("mago.toml");
    std::fs::write(&config_path, "this is = not [valid toml").unwrap();

    let result = load_mago_format_settings(&config_path);
    assert!(result.is_err());

    // A malformed config must surface as a formatting error, never a panic.
    let content = "<?php\necho   'hello' ;  \n";
    let result = execute_strategy(
        &FormattingStrategy::BuiltIn(Some(config_path)),
        content,
        &PathBuf::from("/tmp/test.php"),
        None,
        &FormattingConfig::default(),
        crate::types::PhpVersion::default(),
        &AtomicBool::new(false),
    );
    assert!(result.is_err());
}

#[test]
fn strategy_disabled() {
    let config = FormattingConfig {
        enabled: Some(false),
        ..FormattingConfig::default()
    };
    let strategy = resolve_strategy(None, &config, None, None, None);
    assert!(matches!(strategy, FormattingStrategy::Disabled));
}

#[test]
fn strategy_all_tools_disabled_falls_back_to_builtin() {
    let config = FormattingConfig {
        enabled: Some(true),
        pint: Some(String::new()),
        php_cs_fixer: Some(String::new()),
        phpcbf: Some(String::new()),
        ..FormattingConfig::default()
    };
    let strategy = resolve_strategy(None, &config, None, None, None);
    assert!(matches!(strategy, FormattingStrategy::BuiltIn(None)));
}

#[test]
fn strategy_disabled_wins_over_explicit_command() {
    let config = FormattingConfig {
        enabled: Some(false),
        php_cs_fixer: Some("/usr/bin/php-cs-fixer".to_string()),
        ..FormattingConfig::default()
    };
    let strategy = resolve_strategy(None, &config, None, None, None);
    assert!(matches!(strategy, FormattingStrategy::Disabled));
}

#[test]
fn strategy_explicit_commands() {
    let config = FormattingConfig {
        enabled: Some(true),
        php_cs_fixer: Some("/usr/bin/php-cs-fixer".to_string()),
        phpcbf: Some("/usr/bin/phpcbf".to_string()),
        ..FormattingConfig::default()
    };
    let strategy = resolve_strategy(None, &config, None, None, None);
    match &strategy {
        FormattingStrategy::External(tools) => {
            assert_eq!(tools.len(), 2);
            assert_eq!(tools[0].tool, Tool::PhpCsFixer);
            assert_eq!(tools[0].path, PathBuf::from("/usr/bin/php-cs-fixer"));
            assert_eq!(tools[1].tool, Tool::Phpcbf);
            assert_eq!(tools[1].path, PathBuf::from("/usr/bin/phpcbf"));
        }
        other => panic!("Expected External, got {:?}", other),
    }
}

#[test]
fn strategy_one_explicit_one_disabled() {
    let config = FormattingConfig {
        enabled: Some(true),
        php_cs_fixer: Some("/usr/bin/php-cs-fixer".to_string()),
        phpcbf: Some(String::new()),
        ..FormattingConfig::default()
    };
    let strategy = resolve_strategy(None, &config, None, None, None);
    match &strategy {
        FormattingStrategy::External(tools) => {
            assert_eq!(tools.len(), 1);
            assert_eq!(tools[0].tool, Tool::PhpCsFixer);
        }
        other => panic!("Expected External, got {:?}", other),
    }
}

#[test]
fn strategy_require_dev_php_cs_fixer() {
    let dir = tempfile::tempdir().unwrap();
    let vendor_bin = dir.path().join("vendor/bin");
    std::fs::create_dir_all(&vendor_bin).unwrap();

    let p = vendor_bin.join("php-cs-fixer");
    std::fs::write(&p, "#!/bin/sh\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    let composer: crate::composer::ComposerPackage = serde_json::from_value(serde_json::json!({
        "require-dev": {
            "friendsofphp/php-cs-fixer": "^3.0"
        }
    }))
    .unwrap();

    let config = FormattingConfig::default();
    let strategy = resolve_strategy(Some(dir.path()), &config, None, Some(&composer), None);
    match &strategy {
        FormattingStrategy::External(tools) => {
            assert_eq!(tools.len(), 1);
            assert_eq!(tools[0].tool, Tool::PhpCsFixer);
            assert_eq!(tools[0].path, vendor_bin.join("php-cs-fixer"));
        }
        other => panic!("Expected External, got {:?}", other),
    }
}

#[test]
fn strategy_require_dev_phpcodesniffer() {
    let dir = tempfile::tempdir().unwrap();
    let vendor_bin = dir.path().join("vendor/bin");
    std::fs::create_dir_all(&vendor_bin).unwrap();

    let p = vendor_bin.join("phpcbf");
    std::fs::write(&p, "#!/bin/sh\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    let composer: crate::composer::ComposerPackage = serde_json::from_value(serde_json::json!({
        "require-dev": {
            "squizlabs/php_codesniffer": "^3.0"
        }
    }))
    .unwrap();

    let config = FormattingConfig::default();
    let strategy = resolve_strategy(Some(dir.path()), &config, None, Some(&composer), None);
    match &strategy {
        FormattingStrategy::External(tools) => {
            assert_eq!(tools.len(), 1);
            assert_eq!(tools[0].tool, Tool::Phpcbf);
            assert_eq!(tools[0].path, vendor_bin.join("phpcbf"));
        }
        other => panic!("Expected External, got {:?}", other),
    }
}

#[test]
fn strategy_phpcs_config_file_without_composer_dependency() {
    let dir = tempfile::tempdir().unwrap();
    let vendor_bin = dir.path().join("vendor/bin");
    std::fs::create_dir_all(&vendor_bin).unwrap();

    let p = vendor_bin.join("phpcbf");
    std::fs::write(&p, "#!/bin/sh\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    // squizlabs/php_codesniffer is pulled in only transitively (e.g.
    // via slevomat/coding-standard), so it never appears in
    // require-dev directly. A hand-authored phpcs.xml certifies
    // phpcbf on its own, even with no composer.json at all.
    std::fs::write(dir.path().join("phpcs.xml"), "").unwrap();

    let config = FormattingConfig::default();
    let strategy = resolve_strategy(Some(dir.path()), &config, None, None, None);
    match &strategy {
        FormattingStrategy::External(tools) => {
            assert_eq!(tools.len(), 1);
            assert_eq!(tools[0].tool, Tool::Phpcbf);
            assert_eq!(tools[0].path, vendor_bin.join("phpcbf"));
        }
        other => panic!("Expected External, got {:?}", other),
    }
}

#[test]
fn strategy_phpcs_xml_dist_certifies_phpcbf_over_transitive_dependency() {
    let dir = tempfile::tempdir().unwrap();
    let vendor_bin = dir.path().join("vendor/bin");
    std::fs::create_dir_all(&vendor_bin).unwrap();

    let p = vendor_bin.join("phpcbf");
    std::fs::write(&p, "#!/bin/sh\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    std::fs::write(dir.path().join("phpcs.xml.dist"), "").unwrap();

    // Only a coding-standard package that pulls in squizlabs/php_codesniffer
    // transitively; the direct dependency check alone would miss this.
    let composer: crate::composer::ComposerPackage = serde_json::from_value(serde_json::json!({
        "require-dev": {
            "slevomat/coding-standard": "^8.0"
        }
    }))
    .unwrap();

    let config = FormattingConfig::default();
    let strategy = resolve_strategy(Some(dir.path()), &config, None, Some(&composer), None);
    match &strategy {
        FormattingStrategy::External(tools) => {
            assert_eq!(tools.len(), 1);
            assert_eq!(tools[0].tool, Tool::Phpcbf);
        }
        other => panic!("Expected External, got {:?}", other),
    }
}

#[test]
fn strategy_phpcs_standard_alone_selects_phpcbf() {
    let dir = tempfile::tempdir().unwrap();
    let vendor_bin = dir.path().join("vendor/bin");
    std::fs::create_dir_all(&vendor_bin).unwrap();

    let p = vendor_bin.join("phpcbf");
    std::fs::write(&p, "#!/bin/sh\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    let config = FormattingConfig::default();
    let strategy = resolve_strategy(Some(dir.path()), &config, Some("PSR12"), None, None);
    match &strategy {
        FormattingStrategy::External(tools) => {
            assert_eq!(tools.len(), 1);
            assert_eq!(tools[0].tool, Tool::Phpcbf);
            assert_eq!(tools[0].standard.as_deref(), Some("PSR12"));
        }
        other => panic!("Expected External, got {:?}", other),
    }
}

#[test]
fn strategy_mago_formatter_table_keeps_phpcbf_off_a_phpcs_project() {
    let dir = tempfile::tempdir().unwrap();
    let vendor_bin = dir.path().join("vendor/bin");
    std::fs::create_dir_all(&vendor_bin).unwrap();

    let p = vendor_bin.join("phpcbf");
    std::fs::write(&p, "#!/bin/sh\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    // The project lints with PHPCS and formats with Mago; the phpcs
    // ruleset must not take the formatter over.
    std::fs::write(dir.path().join("phpcs.xml"), "").unwrap();
    std::fs::write(
        dir.path().join("mago.toml"),
        "[formatter]\nprint-width = 100\n",
    )
    .unwrap();

    let composer: crate::composer::ComposerPackage = serde_json::from_value(serde_json::json!({
        "require-dev": { "squizlabs/php_codesniffer": "^3.0" }
    }))
    .unwrap();

    let config = FormattingConfig::default();
    let strategy = resolve_strategy(Some(dir.path()), &config, None, Some(&composer), None);
    match strategy {
        FormattingStrategy::BuiltIn(path) => {
            assert_eq!(path.unwrap(), dir.path().join("mago.toml"))
        }
        other => panic!("Expected BuiltIn with mago.toml, got {:?}", other),
    }
}

#[test]
fn strategy_mago_toml_without_formatter_table_leaves_phpcbf_in_charge() {
    let dir = tempfile::tempdir().unwrap();
    let vendor_bin = dir.path().join("vendor/bin");
    std::fs::create_dir_all(&vendor_bin).unwrap();

    let p = vendor_bin.join("phpcbf");
    std::fs::write(&p, "#!/bin/sh\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    // A mago.toml that only configures the linter says nothing about
    // what the project formats with.
    std::fs::write(dir.path().join("phpcs.xml"), "").unwrap();
    std::fs::write(dir.path().join("mago.toml"), "[linter]\n").unwrap();

    let config = FormattingConfig::default();
    let strategy = resolve_strategy(Some(dir.path()), &config, None, None, None);
    match &strategy {
        FormattingStrategy::External(tools) => {
            assert_eq!(tools.len(), 1);
            assert_eq!(tools[0].tool, Tool::Phpcbf);
        }
        other => panic!("Expected External, got {:?}", other),
    }
}

#[test]
fn strategy_require_dev_both_tools() {
    let dir = tempfile::tempdir().unwrap();
    let vendor_bin = dir.path().join("vendor/bin");
    std::fs::create_dir_all(&vendor_bin).unwrap();

    for name in &["php-cs-fixer", "phpcbf"] {
        let p = vendor_bin.join(name);
        std::fs::write(&p, "#!/bin/sh\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    let composer: crate::composer::ComposerPackage = serde_json::from_value(serde_json::json!({
        "require-dev": {
            "friendsofphp/php-cs-fixer": "^3.0",
            "squizlabs/php_codesniffer": "^3.0"
        }
    }))
    .unwrap();

    let config = FormattingConfig::default();
    let strategy = resolve_strategy(Some(dir.path()), &config, None, Some(&composer), None);
    match &strategy {
        FormattingStrategy::External(tools) => {
            assert_eq!(tools.len(), 2);
            assert_eq!(tools[0].tool, Tool::PhpCsFixer);
            assert_eq!(tools[1].tool, Tool::Phpcbf);
        }
        other => panic!("Expected External, got {:?}", other),
    }
}

/// A `PATH` that holds nothing, so a test does not depend on what the
/// machine running it has installed.
fn empty_path(_: &str) -> Option<PathBuf> {
    None
}

#[test]
fn strategy_require_dev_binary_missing_formats_nothing() {
    // require-dev lists the package but the binary is not installed: the
    // built-in formatter would rewrite the code in another style.
    let dir = tempfile::tempdir().unwrap();
    let vendor_bin = dir.path().join("vendor/bin");
    std::fs::create_dir_all(&vendor_bin).unwrap();

    let composer: crate::composer::ComposerPackage = serde_json::from_value(serde_json::json!({
        "require-dev": {
            "friendsofphp/php-cs-fixer": "^3.0"
        }
    }))
    .unwrap();

    let config = FormattingConfig::default();
    let strategy = resolve_strategy_with(
        Language::Php,
        Some(dir.path()),
        &config,
        None,
        Some(&composer),
        None,
        &empty_path,
    );
    assert!(
        matches!(strategy, FormattingStrategy::Unavailable(Tool::PhpCsFixer)),
        "Expected Unavailable when binary is missing, got {:?}",
        strategy,
    );
}

#[test]
fn strategy_explicit_overrides_require_dev() {
    let dir = tempfile::tempdir().unwrap();
    let vendor_bin = dir.path().join("vendor/bin");
    std::fs::create_dir_all(&vendor_bin).unwrap();

    let p = vendor_bin.join("php-cs-fixer");
    std::fs::write(&p, "#!/bin/sh\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    let composer: crate::composer::ComposerPackage = serde_json::from_value(serde_json::json!({
        "require-dev": {
            "friendsofphp/php-cs-fixer": "^3.0"
        }
    }))
    .unwrap();

    // User explicitly set a different path.
    let config = FormattingConfig {
        enabled: Some(true),
        php_cs_fixer: Some("/opt/php-cs-fixer".to_string()),
        phpcbf: Some(String::new()),
        ..FormattingConfig::default()
    };
    let strategy = resolve_strategy(Some(dir.path()), &config, None, Some(&composer), None);
    match &strategy {
        FormattingStrategy::External(tools) => {
            assert_eq!(tools.len(), 1);
            assert_eq!(tools[0].path, PathBuf::from("/opt/php-cs-fixer"));
        }
        other => panic!("Expected External, got {:?}", other),
    }
}

#[test]
fn strategy_custom_bin_dir() {
    let dir = tempfile::tempdir().unwrap();
    let custom_bin = dir.path().join("bin");
    std::fs::create_dir_all(&custom_bin).unwrap();

    let p = custom_bin.join("php-cs-fixer");
    std::fs::write(&p, "#!/bin/sh\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    let composer: crate::composer::ComposerPackage = serde_json::from_value(serde_json::json!({
        "require-dev": {
            "friendsofphp/php-cs-fixer": "^3.0"
        }
    }))
    .unwrap();

    let config = FormattingConfig::default();
    let strategy = resolve_strategy(
        Some(dir.path()),
        &config,
        None,
        Some(&composer),
        Some("bin"),
    );
    match &strategy {
        FormattingStrategy::External(tools) => {
            assert_eq!(tools.len(), 1);
            assert_eq!(tools[0].path, custom_bin.join("php-cs-fixer"));
        }
        other => panic!("Expected External, got {:?}", other),
    }
}

#[test]
fn strategy_custom_bin_dir_ignores_default_vendor_bin() {
    // Tools exist in vendor/bin but the project uses a custom bin
    // dir that does NOT contain them, so the tool is not installed.
    let dir = tempfile::tempdir().unwrap();
    let vendor_bin = dir.path().join("vendor/bin");
    std::fs::create_dir_all(&vendor_bin).unwrap();
    let custom_bin = dir.path().join("custom-bin");
    std::fs::create_dir_all(&custom_bin).unwrap();

    let p = vendor_bin.join("php-cs-fixer");
    std::fs::write(&p, "#!/bin/sh\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    let composer: crate::composer::ComposerPackage = serde_json::from_value(serde_json::json!({
        "require-dev": {
            "friendsofphp/php-cs-fixer": "^3.0"
        }
    }))
    .unwrap();

    let config = FormattingConfig::default();
    let strategy = resolve_strategy_with(
        Language::Php,
        Some(dir.path()),
        &config,
        None,
        Some(&composer),
        Some("custom-bin"),
        &empty_path,
    );
    // php-cs-fixer is in vendor/bin but NOT in custom-bin.
    assert!(
        matches!(strategy, FormattingStrategy::Unavailable(Tool::PhpCsFixer)),
        "Expected Unavailable when custom bin dir doesn't have the tool, got {:?}",
        strategy,
    );
}

#[test]
fn strategy_no_require_dev_no_config_is_builtin() {
    // composer.json exists but has no require-dev.
    let composer: crate::composer::ComposerPackage = serde_json::from_value(serde_json::json!({
        "require": {
            "php": "^8.0"
        }
    }))
    .unwrap();
    let config = FormattingConfig::default();
    let strategy = resolve_strategy(None, &config, None, Some(&composer), None);
    assert!(matches!(strategy, FormattingStrategy::BuiltIn(None)));
}

/// A project root holding a php-cs-fixer config and nothing else.
fn php_cs_fixer_config_project(config_name: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(config_name), "<?php\n").unwrap();
    dir
}

#[test]
fn strategy_php_cs_fixer_config_uses_the_tool_on_path() {
    for config_name in [".php-cs-fixer.php", ".php-cs-fixer.dist.php"] {
        let dir = php_cs_fixer_config_project(config_name);
        let global = PathBuf::from("/usr/local/bin/php-cs-fixer");
        let on_path = |name: &str| (name == "php-cs-fixer").then(|| global.clone());
        let strategy = resolve_strategy_with(
            Language::Php,
            Some(dir.path()),
            &FormattingConfig::default(),
            None,
            None,
            None,
            &on_path,
        );
        match &strategy {
            FormattingStrategy::External(tools) => {
                assert_eq!(tools.len(), 1);
                assert_eq!(tools[0].tool, Tool::PhpCsFixer);
                assert_eq!(tools[0].path, global);
            }
            other => panic!("Expected External for {config_name}, got {other:?}"),
        }
    }
}

#[test]
fn strategy_bin_dir_wins_over_path() {
    let dir = php_cs_fixer_config_project(".php-cs-fixer.dist.php");
    let vendor_bin = dir.path().join("vendor/bin");
    std::fs::create_dir_all(&vendor_bin).unwrap();
    std::fs::write(vendor_bin.join("php-cs-fixer"), "#!/bin/sh\n").unwrap();
    let on_path = |_: &str| Some(PathBuf::from("/usr/local/bin/php-cs-fixer"));
    let strategy = resolve_strategy_with(
        Language::Php,
        Some(dir.path()),
        &FormattingConfig::default(),
        None,
        None,
        None,
        &on_path,
    );
    match &strategy {
        FormattingStrategy::External(tools) => {
            assert_eq!(tools[0].path, vendor_bin.join("php-cs-fixer"));
        }
        other => panic!("Expected External, got {other:?}"),
    }
}

#[test]
fn strategy_php_cs_fixer_config_without_the_tool_formats_nothing() {
    let dir = php_cs_fixer_config_project(".php-cs-fixer.dist.php");
    let strategy = resolve_strategy_with(
        Language::Php,
        Some(dir.path()),
        &FormattingConfig::default(),
        None,
        None,
        None,
        &empty_path,
    );
    assert!(
        matches!(strategy, FormattingStrategy::Unavailable(Tool::PhpCsFixer)),
        "got {strategy:?}"
    );
}

#[test]
fn strategy_disabled_php_cs_fixer_ignores_its_config() {
    // `php-cs-fixer = ""` opts out of the tool, so the project's config
    // no longer selects it and the built-in formatter runs.
    let dir = php_cs_fixer_config_project(".php-cs-fixer.dist.php");
    let config = FormattingConfig {
        php_cs_fixer: Some(String::new()),
        ..FormattingConfig::default()
    };
    let strategy = resolve_strategy_with(
        Language::Php,
        Some(dir.path()),
        &config,
        None,
        None,
        None,
        &empty_path,
    );
    assert!(
        matches!(strategy, FormattingStrategy::BuiltIn(None)),
        "got {strategy:?}"
    );
}

// ── Twig templates ──────────────────────────────────────────────

/// The strategy for the Twig templates of the project in `root`, on a
/// machine that has the tools `installed` on its `PATH`.
fn twig_strategy(
    root: &std::path::Path,
    config: &FormattingConfig,
    installed: &[&str],
) -> FormattingStrategy {
    let composer = crate::composer::read_composer_package(root);
    resolve_strategy_with(
        Language::Twig,
        Some(root),
        config,
        None,
        composer.as_ref(),
        None,
        &|name| {
            installed
                .contains(&name)
                .then(|| PathBuf::from("/usr/bin").join(name))
        },
    )
}

/// A project root holding one file.
fn project_with(name: &str, content: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(name), content).unwrap();
    dir
}

/// The tools `strategy` runs.
fn tools_of(strategy: &FormattingStrategy) -> Vec<Tool> {
    match strategy {
        FormattingStrategy::External(tools) => tools.iter().map(|tool| tool.tool).collect(),
        other => panic!("Expected External, got {other:?}"),
    }
}

const TWIG_CS_FIXER_COMPOSER: &str =
    r#"{ "require-dev": { "vincentlanglet/twig-cs-fixer": "^3.0" } }"#;

#[test]
fn twig_goes_to_twig_cs_fixer_when_the_project_uses_it() {
    for (name, content) in [
        ("composer.json", TWIG_CS_FIXER_COMPOSER),
        (".twig-cs-fixer.php", "<?php\n"),
        (".twig-cs-fixer.dist.php", "<?php\n"),
    ] {
        let dir = project_with(name, content);
        let config = FormattingConfig::default();
        let strategy = twig_strategy(dir.path(), &config, &["twig-cs-fixer", "php-cs-fixer"]);
        assert_eq!(tools_of(&strategy), [Tool::TwigCsFixer], "{name}");

        // What the templates are formatted with says nothing about the
        // PHP files.
        let php = resolve_strategy_with(
            Language::Php,
            Some(dir.path()),
            &config,
            None,
            crate::composer::read_composer_package(dir.path()).as_ref(),
            None,
            &|name| Some(PathBuf::from("/usr/bin").join(name)),
        );
        assert!(matches!(php, FormattingStrategy::BuiltIn(None)), "{name}");
    }
}

#[test]
fn a_formatter_for_php_does_not_format_twig() {
    let dir = project_with(".php-cs-fixer.dist.php", "<?php\n");
    let config = FormattingConfig {
        pint: Some("pint".to_string()),
        ..FormattingConfig::default()
    };
    let strategy = twig_strategy(dir.path(), &config, &["php-cs-fixer", "pint"]);
    assert!(
        matches!(strategy, FormattingStrategy::BuiltIn(None)),
        "got {strategy:?}"
    );
}

#[test]
fn a_missing_twig_cs_fixer_formats_nothing_unless_mago_formats_twig() {
    let dir = project_with("composer.json", TWIG_CS_FIXER_COMPOSER);
    let config = FormattingConfig::default();
    let missing = twig_strategy(dir.path(), &config, &[]);
    assert!(
        matches!(missing, FormattingStrategy::Unavailable(Tool::TwigCsFixer)),
        "got {missing:?}"
    );

    // How Mago formats PHP says nothing about the templates.
    let mago_toml = dir.path().join("mago.toml");
    std::fs::write(&mago_toml, "[formatter]\nprint-width = 100\n").unwrap();
    let missing = twig_strategy(dir.path(), &config, &[]);
    assert!(
        matches!(missing, FormattingStrategy::Unavailable(Tool::TwigCsFixer)),
        "got {missing:?}"
    );

    std::fs::write(&mago_toml, "[twig.formatter]\nprint-width = 100\n").unwrap();
    let mago = twig_strategy(dir.path(), &config, &[]);
    assert!(
        matches!(&mago, FormattingStrategy::BuiltIn(Some(path)) if *path == mago_toml),
        "got {mago:?}"
    );
}

/// `enabled = false` is about Mago's formatter, so the project's own tool
/// still formats the templates.
#[test]
fn a_mago_toml_can_turn_the_built_in_formatting_of_twig_off() {
    let config = FormattingConfig::default();
    let off = "[twig.formatter]\nenabled = false\n";

    let dir = project_with("mago.toml", off);
    let strategy = twig_strategy(dir.path(), &config, &["twig-cs-fixer"]);
    assert!(
        matches!(strategy, FormattingStrategy::Disabled),
        "got {strategy:?}"
    );

    std::fs::write(dir.path().join("composer.json"), TWIG_CS_FIXER_COMPOSER).unwrap();
    let installed = twig_strategy(dir.path(), &config, &["twig-cs-fixer"]);
    assert_eq!(tools_of(&installed), [Tool::TwigCsFixer]);
    let missing = twig_strategy(dir.path(), &config, &[]);
    assert!(
        matches!(missing, FormattingStrategy::Unavailable(Tool::TwigCsFixer)),
        "got {missing:?}"
    );
}

#[test]
fn twig_cs_fixer_can_be_named_or_switched_off() {
    let dir = project_with("composer.json", TWIG_CS_FIXER_COMPOSER);
    let with = |command: &str| FormattingConfig {
        twig_cs_fixer: Some(command.to_string()),
        ..FormattingConfig::default()
    };
    let named = twig_strategy(dir.path(), &with("/opt/twig-cs-fixer"), &["twig-cs-fixer"]);
    let FormattingStrategy::External(tools) = &named else {
        panic!("Expected External, got {named:?}");
    };
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].path, PathBuf::from("/opt/twig-cs-fixer"));

    let off = twig_strategy(dir.path(), &with(""), &["twig-cs-fixer"]);
    assert!(
        matches!(off, FormattingStrategy::BuiltIn(None)),
        "got {off:?}"
    );

    let nothing = FormattingConfig {
        enabled: Some(false),
        ..with("/opt/twig-cs-fixer")
    };
    assert!(matches!(
        twig_strategy(dir.path(), &nothing, &["twig-cs-fixer"]),
        FormattingStrategy::Disabled
    ));
}

#[cfg(unix)]
#[test]
fn twig_cs_fixer_fixes_a_copy_next_to_the_template() {
    use super::ResolvedTool;
    use super::external::run_external_pipeline;

    let dir = tempfile::tempdir().unwrap();
    let run_with = |script: &str| {
        let tool = ResolvedTool {
            tool: Tool::TwigCsFixer,
            path: write_fake_tool(dir.path(), "fake-twig-cs-fixer", script),
            standard: None,
        };
        run_external_pipeline(
            &[tool],
            "{{x}}\n",
            &dir.path().join("page.html.twig"),
            Some(dir.path()),
            &FormattingConfig::default(),
            &AtomicBool::new(false),
        )
    };

    // Rewrites the file it is given (the last argument) with its arguments,
    // and reports that something it cannot fix remains.
    let arguments =
        run_with("for arg; do file=$arg; done\nprintf '%s\\n' \"$@\" > \"$file\"\nexit 1").unwrap();
    let arguments: Vec<&str> = arguments.lines().collect();
    let (file, options) = arguments.split_last().unwrap();
    assert_eq!(options, ["lint", "--fix", "--no-cache", "--no-interaction"]);
    let file = std::path::Path::new(file);
    assert_eq!(file.parent(), Some(dir.path()));
    assert!(file.to_string_lossy().ends_with(".html.twig"), "{file:?}");
    assert!(!file.exists());

    // It says on stdout why a run failed.
    let error = run_with("echo 'Error: no such ruleset'\nexit 2").unwrap_err();
    assert!(
        error.contains("twig-cs-fixer") && error.contains("no such ruleset"),
        "{error}"
    );
}

// ── format_with_mago ────────────────────────────────────────────

#[test]
fn mago_formats_simple_php() {
    let input = "<?php\necho   'hello' ;  \n";
    let result = format_with_mago(
        input,
        mago_php_version::PHPVersion::PHP84,
        mago_formatter::settings::FormatSettings::default(),
    );
    assert!(result.is_ok(), "Expected Ok, got: {:?}", result);
    let formatted = result.unwrap();
    // The formatter should produce valid PHP with normalized spacing.
    assert!(formatted.starts_with("<?php"));
    assert!(formatted.contains("echo"));
}

#[test]
fn mago_returns_error_for_unparseable_php() {
    let input = "<?php\nfunction { broken syntax";
    let result = format_with_mago(
        input,
        mago_php_version::PHPVersion::PHP84,
        mago_formatter::settings::FormatSettings::default(),
    );
    assert!(result.is_err());
}

#[test]
fn mago_preserves_already_formatted() {
    // A well-formatted snippet should round-trip cleanly.
    let input = "<?php\n\necho 'hello';\n";
    let result = format_with_mago(
        input,
        mago_php_version::PHPVersion::PHP84,
        mago_formatter::settings::FormatSettings::default(),
    );
    assert!(result.is_ok());
    let formatted = result.unwrap();
    assert_eq!(formatted, input);
}

#[test]
fn mago_reformats_messy_class() {
    let input = "<?php\n\nnamespace Demo;\nclass User\n{ public function foo(): string\n{\n    return \"1a11a\";}\n}\n";
    let result = format_with_mago(
        input,
        mago_php_version::PHPVersion::PHP84,
        mago_formatter::settings::FormatSettings::default(),
    );
    assert!(result.is_ok(), "Expected Ok, got: {:?}", result);
    let formatted = result.unwrap();
    assert_ne!(
        formatted, input,
        "Formatter should have changed the messy input"
    );
    // The formatter should produce proper brace placement.
    assert!(
        formatted.contains("class User\n{"),
        "Expected class brace on next line, got:\n{}",
        formatted,
    );
}

// ── to_mago_php_version ─────────────────────────────────────────

#[test]
fn php_version_conversion() {
    let v = crate::types::PhpVersion { major: 8, minor: 4 };
    let mago = to_mago_php_version(v);
    assert_eq!(mago.major(), 8);
    assert_eq!(mago.minor(), 4);
    assert_eq!(mago.patch(), 0);
}

// ── sibling temp file ───────────────────────────────────────────

#[test]
fn write_sibling_temp_file_in_same_dir() {
    let dir = tempfile::tempdir().unwrap();
    let original = dir.path().join("MyClass.php");
    std::fs::write(&original, "<?php\n").unwrap();

    let content = "<?php\necho 'formatted';\n";
    let temp = write_sibling_temp_file(&original, content).unwrap();

    assert_eq!(temp.path().parent(), original.parent());
    let name = temp.path().file_name().unwrap().to_str().unwrap();
    assert!(name.starts_with("phpantom-fmt-"));
    assert!(name.ends_with(".php"));

    let read_back = std::fs::read_to_string(temp.path()).unwrap();
    assert_eq!(read_back, content);

    // NamedTempFile auto-deletes on drop — no manual remove needed.
}

#[test]
fn write_sibling_temp_file_keeps_the_extension() {
    let dir = tempfile::tempdir().unwrap();
    for (original, suffix) in [
        ("details.phtml", ".phtml"),
        ("config.php.dist", ".php.dist"),
        (".php-cs-fixer.dist.php", ".dist.php"),
        ("console", ".php"),
        (".hidden", ".php"),
        ("trailing.", ".php"),
    ] {
        let temp = write_sibling_temp_file(&dir.path().join(original), "<?php\n").unwrap();
        let name = temp.path().file_name().unwrap().to_str().unwrap();
        let (_, extension) = name.split_once('.').unwrap();
        assert_eq!(format!(".{extension}"), suffix, "for {original}");
    }
}

// ── execute_strategy with built-in ──────────────────────────────

#[test]
fn execute_builtin_returns_edits_for_unformatted_input() {
    let content = "<?php\necho   'hello' ;  \n";
    let config = FormattingConfig::default();
    let php_version = crate::types::PhpVersion { major: 8, minor: 4 };
    let file_path = PathBuf::from("/tmp/test.php");

    let result = execute_strategy(
        &FormattingStrategy::BuiltIn(None),
        content,
        &file_path,
        None,
        &config,
        php_version,
        &AtomicBool::new(false),
    );
    assert!(result.is_ok());
    let edits = result.unwrap();
    assert!(edits.is_some(), "Expected some edits for unformatted input");
}

#[test]
fn execute_builtin_reformats_messy_class() {
    let content = "<?php\n\nnamespace Demo;\nclass User\n{ public function foo(): string\n{\n    return \"1a11a\";}\n}\n";
    let config = FormattingConfig::default();
    let php_version = crate::types::PhpVersion { major: 8, minor: 4 };
    let file_path = PathBuf::from("/tmp/sandbox.php");

    let result = execute_strategy(
        &FormattingStrategy::BuiltIn(None),
        content,
        &file_path,
        None,
        &config,
        php_version,
        &AtomicBool::new(false),
    );
    assert!(result.is_ok());
    let edits = result.unwrap();
    assert!(edits.is_some(), "Expected edits for messy class, got None");
    let edits = edits.unwrap();
    assert!(!edits.is_empty());
    // The replacement text should have proper PER-CS formatting.
    let new_text = &edits[0].new_text;
    assert!(
        new_text.contains("class User\n{"),
        "Expected class brace on next line, got:\n{}",
        new_text,
    );
}

#[test]
fn execute_disabled_returns_none() {
    let content = "<?php\necho 'hello';\n";
    let config = FormattingConfig {
        enabled: Some(true),
        php_cs_fixer: Some(String::new()),
        phpcbf: Some(String::new()),
        ..FormattingConfig::default()
    };
    let php_version = crate::types::PhpVersion { major: 8, minor: 4 };
    let file_path = PathBuf::from("/tmp/test.php");

    let result = execute_strategy(
        &FormattingStrategy::Disabled,
        content,
        &file_path,
        None,
        &config,
        php_version,
        &AtomicBool::new(false),
    );
    assert!(result.is_ok());
    assert!(result.unwrap().is_none());
}

// ── stdin tool producing empty output ────────────────────────────

/// Writes an executable shell script standing in for a stdin-driven
/// formatter (Pint) and returns its path.
#[cfg(unix)]
pub(crate) fn write_fake_tool(dir: &std::path::Path, name: &str, script_body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;

    let path = dir.join(name);
    std::fs::write(
        &path,
        format!(
            "#!/bin/sh\n[ -n \"$PHPANTOM_FAKE_TOOL_PROBE\" ] && exit 0\n{}\n",
            script_body
        ),
    )
    .unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();

    // A process another test thread forks while the script is open for
    // writing holds that handle until it execs, and executing the script
    // in that window fails with ETXTBSY. Run it once (as a no-op) so the
    // test's own spawn never meets that window.
    loop {
        match std::process::Command::new(&path)
            .env("PHPANTOM_FAKE_TOOL_PROBE", "1")
            .output()
        {
            Err(e) if e.raw_os_error() == Some(26) => std::thread::yield_now(),
            result => {
                result.unwrap();
                break;
            }
        }
    }
    path
}

#[cfg(unix)]
#[test]
fn run_external_pipeline_rejects_empty_stdout_for_nonempty_input() {
    use super::ResolvedTool;
    use super::external::run_external_pipeline;

    let dir = tempfile::tempdir().unwrap();
    // Exits successfully but prints nothing, e.g. a wrapper that formats
    // in place instead of writing the result to stdout.
    let tool_path = write_fake_tool(dir.path(), "fake-pint", "exit 0");
    let file_path = dir.path().join("Example.php");

    let result = run_external_pipeline(
        &[ResolvedTool {
            tool: Tool::Pint,
            path: tool_path,
            standard: None,
        }],
        "<?php\necho 'hello';\n",
        &file_path,
        None,
        &FormattingConfig::default(),
        &AtomicBool::new(false),
    );

    let err = result.expect_err("empty stdout for non-empty input must be rejected");
    assert!(err.contains("pint"), "unexpected error: {err}");
}

#[cfg(unix)]
#[test]
fn phpcbf_fixes_against_the_phpcs_standard() {
    let dir = tempfile::tempdir().unwrap();
    // Rewrites the file it is given (the last argument) with its first
    // argument, so the result shows what standard it was asked to apply.
    let tool_path = write_fake_tool(
        dir.path(),
        "fake-phpcbf",
        "for arg; do file=$arg; done\nprintf '%s\\n' \"$1\" > \"$file\"",
    );
    let config = FormattingConfig {
        php_cs_fixer: Some("/usr/bin/php-cs-fixer".to_string()),
        phpcbf: Some(tool_path.to_string_lossy().into_owned()),
        ..FormattingConfig::default()
    };

    let strategy = resolve_strategy(None, &config, Some("WordPress"), None, None);
    let FormattingStrategy::External(tools) = &strategy else {
        panic!("Expected External, got {:?}", strategy);
    };
    assert_eq!(tools[0].tool, Tool::PhpCsFixer);
    assert_eq!(tools[0].standard, None);

    let phpcbf_only = FormattingStrategy::External(tools[1..].to_vec());
    let formatted = super::format_content(
        &phpcbf_only,
        "<?php\n",
        &dir.path().join("Example.php"),
        None,
        &config,
        crate::types::PhpVersion::default(),
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(formatted.as_deref(), Some("--standard=WordPress\n"));
}

#[cfg(unix)]
#[test]
fn phpcbf_is_told_to_read_an_extension_it_may_not_list() {
    use super::ResolvedTool;
    use super::external::run_external_pipeline;

    let dir = tempfile::tempdir().unwrap();
    // Rewrites the file it is given (the last argument) with its arguments.
    let tool_path = write_fake_tool(
        dir.path(),
        "fake-phpcbf",
        "for arg; do file=$arg; done\nprintf '%s\\n' \"$@\" > \"$file\"",
    );
    let tools = [ResolvedTool {
        tool: Tool::Phpcbf,
        path: tool_path,
        standard: None,
    }];
    let options_for = |name: &str| {
        let arguments = run_external_pipeline(
            &tools,
            "<?php\n",
            &dir.path().join(name),
            None,
            &FormattingConfig::default(),
            &AtomicBool::new(false),
        )
        .unwrap();
        let mut options: Vec<String> = arguments.lines().map(str::to_string).collect();
        options.pop();
        options
    };

    assert_eq!(
        options_for("details.phtml"),
        ["--no-colors", "-q", "--extensions=phtml"]
    );
    assert_eq!(options_for("Example.php"), ["--no-colors", "-q"]);
}

#[cfg(unix)]
#[test]
fn run_external_pipeline_allows_empty_stdout_for_empty_input() {
    use super::ResolvedTool;
    use super::external::run_external_pipeline;

    let dir = tempfile::tempdir().unwrap();
    let tool_path = write_fake_tool(dir.path(), "fake-pint", "exit 0");
    let file_path = dir.path().join("Example.php");

    let result = run_external_pipeline(
        &[ResolvedTool {
            tool: Tool::Pint,
            path: tool_path,
            standard: None,
        }],
        "",
        &file_path,
        None,
        &FormattingConfig::default(),
        &AtomicBool::new(false),
    );

    assert_eq!(result.unwrap(), "");
}

#[cfg(feature = "laravel")]
#[cfg(unix)]
#[test]
fn run_pint_on_blade_rejects_empty_stdout_for_nonempty_input() {
    use super::ResolvedTool;
    #[cfg(feature = "laravel")]
    use super::external::run_pint_on_blade;

    let dir = tempfile::tempdir().unwrap();
    let tool_path = write_fake_tool(dir.path(), "fake-pint", "exit 0");
    let file_path = dir.path().join("example.blade.php");

    let result = run_pint_on_blade(
        &ResolvedTool {
            tool: Tool::Pint,
            path: tool_path,
            standard: None,
        },
        "<div>{{ $hello }}</div>\n",
        &file_path,
        None,
        true,
        &FormattingConfig::default(),
        &AtomicBool::new(false),
    );

    let err = result.expect_err("empty stdout for non-empty input must be rejected");
    assert!(err.contains("pint"), "unexpected error: {err}");
}

/// The project's own formatter is not run in a workspace nobody has
/// trusted, and the built-in one does not stand in for it either: it
/// would rewrite the file in a style the project does not use.
#[test]
fn untrusted_workspace_does_not_format_with_the_project_tool() {
    let dir = tempfile::tempdir().unwrap();
    let vendor_bin = dir.path().join("vendor/bin");
    std::fs::create_dir_all(&vendor_bin).unwrap();
    for tool in ["php-cs-fixer", "twig-cs-fixer"] {
        std::fs::write(vendor_bin.join(tool), "#!/bin/sh\n").unwrap();
    }
    std::fs::write(
        dir.path().join("composer.json"),
        r#"{ "require-dev": {
            "friendsofphp/php-cs-fixer": "^3.0",
            "vincentlanglet/twig-cs-fixer": "^3.0"
        } }"#,
    )
    .unwrap();

    let backend = crate::Backend::new_test_with_workspace(dir.path().to_path_buf(), Vec::new());
    for language in [Language::Php, Language::Twig] {
        backend.init_workspace_trust(None, false, Some(dir.path()));
        assert!(matches!(
            backend.resolve_formatting_strategy(language),
            FormattingStrategy::Disabled
        ));

        backend.init_workspace_trust(Some(true), false, Some(dir.path()));
        assert!(matches!(
            backend.resolve_formatting_strategy(language),
            FormattingStrategy::External(_)
        ));
    }
}
