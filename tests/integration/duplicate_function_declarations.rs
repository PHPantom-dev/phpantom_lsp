//! A function name declared in more than one file must resolve to the
//! same declaration no matter which file was parsed first.
//!
//! Packages ship a native function alongside a `function_exists`-guarded
//! polyfill with a different (looser) signature, and the analyzer parses
//! files in parallel, so "whichever parse finished last" made the
//! signature such a name resolved to differ from run to run. The
//! declaration PHP would call wins instead (one in Composer's autoload
//! files, then an unguarded one), and among equals the lowest-sorting URI,
//! mirroring the class tie-break in `duplicate_class_declarations.rs`.

use crate::common::create_test_backend;

const TYPED: &str = "<?php\nfunction foo(int $i): string { return (string) $i; }\n";
const UNTYPED: &str = "<?php\nfunction foo($i) {}\n";

/// The lowest-sorting URI wins when it is parsed first.
#[tokio::test]
async fn duplicate_declaration_keeps_lowest_uri_parsed_first() {
    let backend = create_test_backend();

    backend.update_ast("file:///a_typed.php", TYPED);
    backend.update_ast("file:///b_untyped.php", UNTYPED);

    let fmap = backend.global_functions().read();
    let (uri, info) = fmap.get("foo").expect("foo should be indexed");
    assert_eq!(uri, "file:///a_typed.php");
    assert!(
        info.return_type.is_some(),
        "a_typed.php sorts first, so its declaration should win"
    );
}

/// ...and still wins when the other file is parsed first.
#[tokio::test]
async fn duplicate_declaration_keeps_lowest_uri_parsed_last() {
    let backend = create_test_backend();

    backend.update_ast("file:///b_untyped.php", UNTYPED);
    backend.update_ast("file:///a_typed.php", TYPED);

    let fmap = backend.global_functions().read();
    let (uri, info) = fmap.get("foo").expect("foo should be indexed");
    assert_eq!(uri, "file:///a_typed.php");
    assert!(
        info.return_type.is_some(),
        "a_typed.php sorts first, so its declaration should win here too"
    );
}

/// Re-parsing the winning file still refreshes its own entry: the
/// tie-break must not freeze an edited file out of its own name.
#[tokio::test]
async fn winning_file_can_still_be_reparsed() {
    let backend = create_test_backend();

    backend.update_ast("file:///b_untyped.php", UNTYPED);
    backend.update_ast("file:///a_typed.php", TYPED);
    backend.update_ast(
        "file:///a_typed.php",
        "<?php\nfunction foo(int $i): int { return $i; }\n",
    );

    let fmap = backend.global_functions().read();
    let (uri, info) = fmap.get("foo").expect("foo should still be indexed");
    assert_eq!(uri, "file:///a_typed.php");
    assert_eq!(
        info.return_type.as_ref().map(|t| t.to_string()),
        Some("int".to_string()),
        "the edit should be reflected"
    );
}

/// When the winning file stops declaring the name, the other file's
/// declaration takes over rather than the name disappearing.
#[tokio::test]
async fn losing_declaration_takes_over_when_the_winner_drops_it() {
    let backend = create_test_backend();

    backend.update_ast("file:///a_typed.php", TYPED);
    backend.update_ast("file:///b_untyped.php", UNTYPED);

    backend.update_ast("file:///a_typed.php", "<?php\n");

    let fmap = backend.global_functions().read();
    let (uri, info) = fmap
        .get("foo")
        .expect("foo should remain from b_untyped.php");
    assert_eq!(uri, "file:///b_untyped.php");
    assert!(
        info.return_type.is_none(),
        "the surviving entry should be b_untyped.php's declaration"
    );
}

/// ...and the name goes away only once no file declares it.
#[tokio::test]
async fn name_disappears_once_every_declaration_is_gone() {
    let backend = create_test_backend();

    backend.update_ast("file:///a_typed.php", TYPED);
    backend.update_ast("file:///b_untyped.php", UNTYPED);

    backend.update_ast("file:///a_typed.php", "<?php\n");
    backend.update_ast("file:///b_untyped.php", "<?php\n");

    assert!(
        backend.global_functions().read().get("foo").is_none(),
        "no file declares foo any more"
    );
}

/// Reparsing the losing duplicate on its own must not steal ownership
/// away from the untouched winning file.
#[tokio::test]
async fn reparsing_losing_file_does_not_steal_ownership() {
    let backend = create_test_backend();

    backend.update_ast("file:///b_untyped.php", UNTYPED);
    backend.update_ast("file:///a_typed.php", TYPED);

    // Re-parse only the losing file with a trivial edit.
    backend.update_ast(
        "file:///b_untyped.php",
        "<?php\nfunction foo($i) { /* comment */ }\n",
    );

    let fmap = backend.global_functions().read();
    let (uri, info) = fmap.get("foo").expect("foo should still be indexed");
    assert_eq!(uri, "file:///a_typed.php");
    assert!(
        info.return_type.is_some(),
        "a_typed.php should still win even though b_untyped.php was reparsed"
    );
}

const GUARDED: &str =
    "<?php\nif (!function_exists('foo')) {\n    function foo($i) { return $i; }\n}\n";

/// A declaration inside `if (! function_exists(…))` only applies when
/// nothing else declared the name, so an unguarded one wins although the
/// guarded file sorts first, whichever is parsed first.
#[tokio::test]
async fn unguarded_declaration_wins_over_a_guarded_one() {
    for guarded_first in [true, false] {
        let backend = create_test_backend();
        if guarded_first {
            backend.update_ast("file:///a_guarded.php", GUARDED);
            backend.update_ast("file:///b_typed.php", TYPED);
        } else {
            backend.update_ast("file:///b_typed.php", TYPED);
            backend.update_ast("file:///a_guarded.php", GUARDED);
        }

        let fmap = backend.global_functions().read();
        let (uri, _) = fmap.get("foo").expect("foo should be indexed");
        assert_eq!(uri, "file:///b_typed.php", "guarded first: {guarded_first}");
    }
}

/// Composer declares the functions of its autoload files at bootstrap, so
/// one of those wins over a shim another package ships, here both guarded
/// and the shim's path sorting first: whether a request parsed the shim
/// before or after the autoload file, and when a cold lookup picks the file
/// to parse.
#[tokio::test]
async fn composer_autoload_file_wins_over_a_shim_elsewhere() {
    use std::fs;
    use tower_lsp_server::LanguageServer;
    use tower_lsp_server::gen_lsp_types::InitializedParams;

    const SYMFONY: &str = "<?php\nif (!function_exists('trigger_deprecation')) {\n    function trigger_deprecation(string $package, string $version, string $message, mixed ...$args): void {}\n}\n";
    const SHIM: &str = "<?php\nif (!function_exists('trigger_deprecation')) { function trigger_deprecation() { return \\RectorPrefix\\trigger_deprecation(...func_get_args()); } }\n";

    for shim_parsed_first in [true, false] {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path();
        let write = |relative: &str, content: &str| {
            let path = root.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
        };
        write(
            "composer.json",
            r#"{ "autoload": { "psr-4": { "App\\": "src/" } } }"#,
        );
        write("vendor/symfony/deprecation-contracts/function.php", SYMFONY);
        write("vendor/rector/rector/vendor/scoper-autoload.php", SHIM);
        write(
            "vendor/composer/installed.json",
            r#"{ "packages": [ {
                "name": "rector/rector",
                "install-path": "../rector/rector",
                "autoload": { "classmap": ["vendor/"] }
            } ] }"#,
        );
        write(
            "vendor/composer/autoload_files.php",
            "<?php\n$vendorDir = dirname(__DIR__);\n$baseDir = dirname($vendorDir);\nreturn array(\n    'abc' => $vendorDir . '/symfony/deprecation-contracts/function.php',\n);\n",
        );
        let symfony =
            dunce::canonicalize(root.join("vendor/symfony/deprecation-contracts/function.php"))
                .unwrap();
        let shim =
            dunce::canonicalize(root.join("vendor/rector/rector/vendor/scoper-autoload.php"))
                .unwrap();
        let shim_uri = crate::common::file_uri(&shim);

        let backend = create_test_backend();
        if shim_parsed_first {
            backend.update_ast(&shim_uri, SHIM);
        }
        *backend.workspace_root().write() = Some(root.to_path_buf());
        backend.initialized(InitializedParams {}).await;

        assert_eq!(
            backend
                .autoload_function_index()
                .read()
                .get("trigger_deprecation")
                .cloned(),
            Some(symfony.clone()),
            "a cold lookup should parse the autoload file"
        );

        backend.update_ast(&shim_uri, SHIM);
        let function = backend
            .find_or_load_function(&["trigger_deprecation"])
            .expect("trigger_deprecation should resolve");
        assert_eq!(
            function.parameters.len(),
            4,
            "shim parsed first: {shim_parsed_first}"
        );
        let fmap = backend.global_functions().read();
        let (uri, _) = fmap.get("trigger_deprecation").unwrap();
        assert_eq!(*uri, crate::common::file_uri(&symfony));
    }
}

#[cfg(feature = "wordpress")]
const WP_NOOPS: &str = "file:///wp/wp-admin/includes/noop.php";
#[cfg(feature = "wordpress")]
const WP_L10N: &str = "file:///wp/wp-includes/l10n.php";

/// WordPress core declares some of its functions again as no-ops for its
/// script loader. PHP never loads those beside the real ones, so the real
/// declaration wins although the no-ops' file sorts first, and a name only
/// the no-ops declare stays theirs.
#[tokio::test]
#[cfg(feature = "wordpress")]
async fn wordpress_script_loader_noops_give_way_to_the_real_declaration() {
    for noops_first in [true, false] {
        let backend = create_test_backend();
        let noops = "<?php\nfunction __() {}\nfunction get_file( $path ) {}\n";
        let l10n = "<?php\nfunction __( $text, $domain = 'default' ) { return $text; }\n";
        if noops_first {
            backend.update_ast(WP_NOOPS, noops);
            backend.update_ast(WP_L10N, l10n);
        } else {
            backend.update_ast(WP_L10N, l10n);
            backend.update_ast(WP_NOOPS, noops);
        }

        let fmap = backend.global_functions().read();
        let (uri, info) = fmap.get("__").expect("__ should be indexed");
        assert_eq!(uri, WP_L10N);
        assert_eq!(info.parameters.len(), 2);
        let (uri, _) = fmap.get("get_file").expect("get_file should be indexed");
        assert_eq!(uri, WP_NOOPS);
    }
}

/// The no-ops take the name back only once the real declaration is gone.
#[tokio::test]
#[cfg(feature = "wordpress")]
async fn wordpress_script_loader_noops_take_over_when_the_real_declaration_goes() {
    let backend = create_test_backend();
    backend.update_ast(WP_NOOPS, "<?php\nfunction __() {}\n");
    backend.update_ast(
        WP_L10N,
        "<?php\nfunction __( $text, $domain = 'default' ) { return $text; }\n",
    );
    backend.update_ast(WP_L10N, "<?php\n");

    let fmap = backend.global_functions().read();
    let (uri, _) = fmap.get("__").expect("__ should remain from noop.php");
    assert_eq!(uri, WP_NOOPS);
}
