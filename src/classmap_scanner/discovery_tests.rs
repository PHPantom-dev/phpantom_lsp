use super::*;

// ── scan_directories integration tests ──────────────────────────

#[test]
fn scan_directories_finds_classes() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("src");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(
        src.join("User.php"),
        "<?php\nnamespace App\\Models;\nclass User {}",
    )
    .unwrap();
    std::fs::write(
        src.join("Order.php"),
        "<?php\nnamespace App\\Models;\nclass Order {}",
    )
    .unwrap();

    let vendor_dir_paths = vec![dir.path().join("vendor")];
    let classmap = scan_directories(&[src], &vendor_dir_paths, None);
    assert_eq!(classmap.len(), 2);
    assert!(classmap.contains_key("App\\Models\\User"));
    assert!(classmap.contains_key("App\\Models\\Order"));
}

#[test]
fn scan_directories_skips_hidden() {
    let dir = tempfile::tempdir().unwrap();
    let hidden = dir.path().join(".hidden");
    std::fs::create_dir_all(&hidden).unwrap();
    std::fs::write(hidden.join("Secret.php"), "<?php\nclass Secret {}").unwrap();

    let classmap = scan_directories(&[dir.path().to_path_buf()], &[], None);
    assert!(!classmap.contains_key("Secret"));
}

#[test]
fn scan_directories_skips_vendor() {
    let dir = tempfile::tempdir().unwrap();
    let vendor = dir.path().join("vendor");
    std::fs::create_dir_all(&vendor).unwrap();
    std::fs::write(vendor.join("Lib.php"), "<?php\nclass Lib {}").unwrap();

    let vendor_dir_paths = vec![vendor];
    let classmap = scan_directories(&[dir.path().to_path_buf()], &vendor_dir_paths, None);
    assert!(!classmap.contains_key("Lib"));
}

#[test]
fn psr4_filtering() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("src");
    let models = src.join("Models");
    std::fs::create_dir_all(&models).unwrap();

    // Compliant: App\Models\User in src/Models/User.php
    std::fs::write(
        models.join("User.php"),
        "<?php\nnamespace App\\Models;\nclass User {}",
    )
    .unwrap();

    // Non-compliant: class name doesn't match file path
    std::fs::write(
        models.join("Misplaced.php"),
        "<?php\nnamespace App\\Wrong;\nclass Misplaced {}",
    )
    .unwrap();

    let classmap = scan_psr4_directories(&[("App\\".to_string(), src)], &[], &[], None);
    assert!(classmap.contains_key("App\\Models\\User"));
    assert!(!classmap.contains_key("App\\Wrong\\Misplaced"));
}

#[test]
fn psr4_scan_reads_the_aliases_of_the_files_it_indexes() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("src");
    let service = src.join("Service");
    std::fs::create_dir_all(&service).unwrap();
    std::fs::write(
        service.join("Drive.php"),
        "<?php\nnamespace Google\\Service;\nclass Drive {}\nclass_alias(Drive::class, 'Google_Service_Drive');\n",
    )
    .unwrap();
    // The autoloader never loads a file whose class its path does not
    // name, so the call in it never runs.
    std::fs::write(
        service.join("Misplaced.php"),
        "<?php\nnamespace Elsewhere;\nclass Misplaced {}\nclass_alias(Misplaced::class, 'Never_Declared');\n",
    )
    .unwrap();

    let scan = scan_psr4_directories_with_skip(
        &[("Google\\".to_string(), src)],
        &[],
        &[],
        &HashSet::new(),
        &IndexFilters::empty(),
        None,
        None,
    );
    assert!(scan.classmap.contains_key("Google\\Service\\Drive"));
    let aliases: Vec<&String> = scan.class_aliases.keys().collect();
    assert_eq!(aliases, vec!["Google_Service_Drive"]);
    assert!(scan.class_aliases["Google_Service_Drive"].ends_with("Service/Drive.php"));
}

#[test]
fn class_alias_scan_reads_the_files_it_is_given() {
    let dir = tempfile::tempdir().unwrap();
    let drive = dir.path().join("Drive.php");
    std::fs::write(
        &drive,
        "<?php\nnamespace Google\\Service;\nclass Drive {}\nclass_alias(Drive::class, 'Google_Service_Drive');\n",
    )
    .unwrap();
    let plain = dir.path().join("Plain.php");
    std::fs::write(&plain, "<?php\nclass Plain {}\n").unwrap();

    let aliases = scan_classmap_files(&[drive.clone(), plain]).class_aliases;
    assert_eq!(
        aliases,
        HashMap::from([("Google_Service_Drive".to_string(), drive)])
    );
}

#[test]
fn scan_workspace_fallback_finds_all() {
    let dir = tempfile::tempdir().unwrap();
    let sub = dir.path().join("lib");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(sub.join("Foo.php"), "<?php\nclass Foo {}").unwrap();
    std::fs::write(dir.path().join("Bar.php"), "<?php\nclass Bar {}").unwrap();

    let vendor_dir_paths = vec![dir.path().join("vendor")];
    let classmap = scan_workspace_fallback(dir.path(), &vendor_dir_paths, None);
    assert!(classmap.contains_key("Foo"));
    assert!(classmap.contains_key("Bar"));
}

// ── scan_workspace_fallback_full tests ───────────────────────────

#[test]
fn scan_workspace_fallback_full_finds_all_symbol_types() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("helpers.php"),
        "<?php\nfunction myHelper(): void {}\ndefine('MY_CONST', 1);\nconst DEBUG = true;",
    )
    .unwrap();
    std::fs::write(dir.path().join("Model.php"), "<?php\nclass User {}").unwrap();

    let skip = std::collections::HashSet::new();
    let result =
        scan_workspace_fallback_full(dir.path(), &skip, &IndexFilters::empty(), None, None);
    assert!(result.classmap.contains_key("User"));
    assert!(
        result.function_index.contains_key("myHelper"),
        "should find function: {:?}",
        result.function_index
    );
    assert!(
        result.constant_index.contains_key("MY_CONST"),
        "should find define constant: {:?}",
        result.constant_index
    );
    assert!(
        result.constant_index.contains_key("DEBUG"),
        "should find top-level const: {:?}",
        result.constant_index
    );
}

#[test]
fn scan_workspace_fallback_full_skips_vendor() {
    let dir = tempfile::tempdir().unwrap();
    let vendor = dir.path().join("vendor");
    std::fs::create_dir_all(&vendor).unwrap();
    std::fs::write(
        vendor.join("lib.php"),
        "<?php\nfunction vendorFunc(): void {}",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("app.php"),
        "<?php\nfunction appFunc(): void {}",
    )
    .unwrap();

    let mut skip = std::collections::HashSet::new();
    skip.insert(vendor.clone());
    let result =
        scan_workspace_fallback_full(dir.path(), &skip, &IndexFilters::empty(), None, None);
    assert!(result.function_index.contains_key("appFunc"));
    assert!(
        !result.function_index.contains_key("vendorFunc"),
        "vendor functions should be excluded"
    );
}

#[test]
fn scan_workspace_fallback_full_skips_hidden_dirs() {
    let dir = tempfile::tempdir().unwrap();
    let hidden = dir.path().join(".hidden");
    std::fs::create_dir_all(&hidden).unwrap();
    std::fs::write(
        hidden.join("secret.php"),
        "<?php\nfunction secretFunc(): void {}",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("public.php"),
        "<?php\nfunction publicFunc(): void {}",
    )
    .unwrap();

    let skip = std::collections::HashSet::new();
    let result =
        scan_workspace_fallback_full(dir.path(), &skip, &IndexFilters::empty(), None, None);
    assert!(result.function_index.contains_key("publicFunc"));
    assert!(
        !result.function_index.contains_key("secretFunc"),
        "hidden dir functions should be excluded"
    );
}

// ── scan_include_paths ──────────────────────────────────────────

/// A hidden directory holding first-party PHP (Castor's `.castor/`) is
/// invisible to the workspace walk, which is the case `include` exists
/// for.
#[test]
fn scan_include_paths_walks_hidden_directory() {
    let dir = tempfile::tempdir().unwrap();
    let hidden = dir.path().join(".castor");
    std::fs::create_dir_all(&hidden).unwrap();
    std::fs::write(
        hidden.join("docker.php"),
        "<?php\nnamespace docker;\nfunction up(): void {}\n",
    )
    .unwrap();

    let skip = std::collections::HashSet::new();
    assert!(
        !scan_workspace_fallback_full(dir.path(), &skip, &IndexFilters::empty(), None, None)
            .function_index
            .contains_key("docker\\up"),
        "precondition: the workspace walk must not see it"
    );

    let result = scan_include_paths(
        &[hidden],
        crate::ClassCompletionOrigin::Project,
        &IndexFilters::empty(),
        None,
    );
    assert!(
        result.function_index.contains_key("docker\\up"),
        "got: {:?}",
        result.function_index.keys().collect::<Vec<_>>()
    );
}

/// A generated stub is hidden *and* gitignored; naming it directly has
/// to defeat both filters.
#[test]
fn scan_include_paths_reads_hidden_gitignored_file() {
    let dir = tempfile::tempdir().unwrap();
    // `ignore` only honours `.gitignore` inside a git repository.
    std::fs::create_dir_all(dir.path().join(".git")).unwrap();
    std::fs::write(dir.path().join(".gitignore"), "/.castor.stub.php\n").unwrap();
    let stub = dir.path().join(".castor.stub.php");
    std::fs::write(
        &stub,
        "<?php\nnamespace Castor {\n    function run(string $command): void {}\n    function io(): void {}\n}\n",
    )
    .unwrap();

    let skip = std::collections::HashSet::new();
    assert!(
        !scan_workspace_fallback_full(dir.path(), &skip, &IndexFilters::empty(), None, None)
            .function_index
            .contains_key("Castor\\run"),
        "precondition: the workspace walk must not see it"
    );

    let result = scan_include_paths(
        &[stub],
        crate::ClassCompletionOrigin::Project,
        &IndexFilters::empty(),
        None,
    );
    assert!(result.function_index.contains_key("Castor\\run"));
    assert!(result.function_index.contains_key("Castor\\io"));
}

#[test]
fn scan_include_paths_reports_classes_and_constants() {
    let dir = tempfile::tempdir().unwrap();
    let hidden = dir.path().join(".tools");
    std::fs::create_dir_all(&hidden).unwrap();
    std::fs::write(
        hidden.join("helpers.php"),
        "<?php\nclass Helper {}\nconst TOOL_VERSION = 1;\n",
    )
    .unwrap();

    let result = scan_include_paths(
        &[hidden],
        crate::ClassCompletionOrigin::Project,
        &IndexFilters::empty(),
        None,
    );
    assert!(result.classmap.contains_key("Helper"));
    assert!(result.constant_index.contains_key("TOOL_VERSION"));
}

/// Non-PHP files in an included directory must be left alone.
#[test]
fn scan_include_paths_ignores_non_php_files() {
    let dir = tempfile::tempdir().unwrap();
    let included = dir.path().join(".castor");
    std::fs::create_dir_all(&included).unwrap();
    std::fs::write(included.join("notes.md"), "function notAFunction() {}").unwrap();
    std::fs::write(
        included.join("tasks.php"),
        "<?php\nfunction realFunction(): void {}\n",
    )
    .unwrap();

    let result = scan_include_paths(
        &[included],
        crate::ClassCompletionOrigin::Project,
        &IndexFilters::empty(),
        None,
    );
    assert!(result.function_index.contains_key("realFunction"));
    assert!(!result.function_index.contains_key("notAFunction"));
}

/// `[indexing] exclude` still prunes inside an included directory (a
/// dependency tree under `.castor/vendor`, say) without excluding the
/// named directory itself, and `[indexing] extensions` still widens
/// what counts as PHP there.
#[test]
fn scan_include_paths_honours_exclude_and_extensions_below_the_root() {
    let dir = tempfile::tempdir().unwrap();
    let included = dir.path().join(".castor");
    std::fs::create_dir_all(included.join("vendor")).unwrap();
    std::fs::write(
        included.join("tasks.php"),
        "<?php\nfunction ownTask(): void {}\n",
    )
    .unwrap();
    std::fs::write(
        included.join("helpers.inc"),
        "<?php\nfunction incHelper(): void {}\n",
    )
    .unwrap();
    std::fs::write(
        included.join("vendor/dep.php"),
        "<?php\nfunction vendoredDep(): void {}\n",
    )
    .unwrap();

    let filters = std::sync::Arc::new(IndexFilters::compile(
        Some(dir.path()),
        &[".castor".to_string(), ".castor/vendor".to_string()],
        &["inc".to_string()],
    ));
    let result = scan_include_paths(
        &[included],
        crate::ClassCompletionOrigin::Project,
        &filters,
        None,
    );
    assert!(result.function_index.contains_key("ownTask"));
    assert!(result.function_index.contains_key("incHelper"));
    assert!(!result.function_index.contains_key("vendoredDep"));
}

#[test]
fn scan_include_paths_with_no_paths_is_empty() {
    let result = scan_include_paths(
        &[],
        crate::ClassCompletionOrigin::Project,
        &IndexFilters::empty(),
        None,
    );
    assert!(result.classmap.is_empty());
    assert!(result.function_index.is_empty());
    assert!(result.constant_index.is_empty());
}

#[test]
fn psr4_prefixes_sharing_a_directory_both_resolve() {
    // A package can point two namespace prefixes at the same directory
    // (Laravel does something close to this with `Illuminate\Support`).
    // The parallel walk visits such a directory once, so the file has to
    // be handed to both mappings or one prefix loses its classes.
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("src");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(
        src.join("Thing.php"),
        "<?php\nnamespace One;\nclass Thing {}",
    )
    .unwrap();
    std::fs::write(
        src.join("Other.php"),
        "<?php\nnamespace Two;\nclass Other {}",
    )
    .unwrap();

    let classmap = scan_psr4_directories(
        &[
            ("One\\".to_string(), src.clone()),
            ("Two\\".to_string(), src),
        ],
        &[],
        &[],
        None,
    );
    assert!(classmap.contains_key("One\\Thing"));
    assert!(classmap.contains_key("Two\\Other"));
}

#[test]
fn psr4_nested_mapping_does_not_shadow_its_parent() {
    // Laravel maps both `src/Illuminate` and `src/Illuminate/Collections`,
    // so the nested directory is reached by two walks.  Each mapping must
    // still see the files below it under its own namespace prefix.
    let dir = tempfile::tempdir().unwrap();
    let outer = dir.path().join("src");
    let inner = outer.join("Nested");
    std::fs::create_dir_all(&inner).unwrap();
    std::fs::write(
        inner.join("Item.php"),
        "<?php\nnamespace Outer\\Nested;\nclass Item {}",
    )
    .unwrap();
    std::fs::write(
        inner.join("Other.php"),
        "<?php\nnamespace Inner;\nclass Other {}",
    )
    .unwrap();

    let classmap = scan_psr4_directories(
        &[
            ("Outer\\".to_string(), outer),
            ("Inner\\".to_string(), inner),
        ],
        &[],
        &[],
        None,
    );
    assert!(classmap.contains_key("Outer\\Nested\\Item"));
    assert!(classmap.contains_key("Inner\\Other"));
}

#[test]
fn scan_directories_follows_a_symlinked_root() {
    // A monorepo or path repository can expose a source directory through
    // a symlink; the walk has to descend into the root it was given, which
    // is a different code path from the interior links covered below (a
    // root is never a second spelling of anything the walk already has).
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().join("real");
    std::fs::create_dir_all(&real).unwrap();
    std::fs::write(real.join("Linked.php"), "<?php\nclass Linked {}").unwrap();

    let link = dir.path().join("link");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&real, &link).unwrap();
    #[cfg(windows)]
    std::os::windows::fs::symlink_dir(&real, &link).unwrap();

    let classmap = scan_directories(&[link], &[], None);
    assert!(classmap.contains_key("Linked"));
}

// ── [indexing] exclude / extensions filters ──────────────────────

/// Compile filters rooted at the test workspace.
fn test_filters(
    root: &std::path::Path,
    exclude: &[&str],
    extensions: &[&str],
) -> std::sync::Arc<IndexFilters> {
    std::sync::Arc::new(IndexFilters::compile(
        Some(root),
        &exclude.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
        &extensions.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
    ))
}

#[test]
fn workspace_scan_honors_exclude_globs() {
    let dir = tempfile::tempdir().unwrap();
    let generated = dir.path().join("generated");
    let nested = dir.path().join("src").join("fixtures");
    std::fs::create_dir_all(&generated).unwrap();
    std::fs::create_dir_all(&nested).unwrap();
    std::fs::write(dir.path().join("Keep.php"), "<?php\nclass Keep {}").unwrap();
    std::fs::write(generated.join("Skipped.php"), "<?php\nclass Skipped {}").unwrap();
    std::fs::write(nested.join("Fixture.php"), "<?php\nclass Fixture {}").unwrap();

    let filters = test_filters(dir.path(), &["generated", "fixtures/"], &[]);
    let skip = std::collections::HashSet::new();
    let result = scan_workspace_fallback_full(dir.path(), &skip, &filters, None, None);

    assert!(result.classmap.contains_key("Keep"));
    assert!(
        !result.classmap.contains_key("Skipped"),
        "anchored exclude should prune the directory"
    );
    assert!(
        !result.classmap.contains_key("Fixture"),
        "bare-name exclude should match at any depth"
    );
}

#[test]
fn workspace_scan_honors_extra_extensions() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("hooks.module"),
        "<?php\nfunction hooks_help() {}\nclass HooksHelper {}",
    )
    .unwrap();
    std::fs::write(dir.path().join("notes.txt"), "<?php\nclass NotPhp {}").unwrap();

    let filters = test_filters(dir.path(), &[], &["module"]);
    let skip = std::collections::HashSet::new();
    let result = scan_workspace_fallback_full(dir.path(), &skip, &filters, None, None);

    assert!(result.classmap.contains_key("HooksHelper"));
    assert!(result.function_index.contains_key("hooks_help"));
    assert!(
        !result.classmap.contains_key("NotPhp"),
        "unlisted extensions must stay invisible"
    );
}

#[test]
#[cfg(feature = "wordpress")]
fn wordpress_script_loader_noops_give_way_to_the_real_declarations() {
    let dir = tempfile::tempdir().unwrap();
    let includes = dir.path().join("wp-admin").join("includes");
    let wp_includes = dir.path().join("wp-includes");
    std::fs::create_dir_all(&includes).unwrap();
    std::fs::create_dir_all(&wp_includes).unwrap();
    std::fs::write(
        includes.join("noop.php"),
        "<?php\nfunction __() {}\nfunction get_file( $path ) {}\n",
    )
    .unwrap();
    std::fs::write(
        wp_includes.join("l10n.php"),
        "<?php\nfunction __( $text, $domain = 'default' ) {}\n",
    )
    .unwrap();

    let skip = std::collections::HashSet::new();
    let result =
        scan_workspace_fallback_full(dir.path(), &skip, &IndexFilters::empty(), None, None);
    assert!(
        result.function_index["__"].ends_with("wp-includes/l10n.php"),
        "{:?}",
        result.function_index
    );
    assert!(result.function_index["get_file"].ends_with("wp-admin/includes/noop.php"));

    // Folding the scans together decides the same way in either order.
    let noops = || {
        let path = includes.join("noop.php");
        WorkspaceScanResult::from_file(crate::classmap_scanner::scan_file_full(&path), &path)
    };
    let l10n = || {
        let path = wp_includes.join("l10n.php");
        WorkspaceScanResult::from_file(crate::classmap_scanner::scan_file_full(&path), &path)
    };
    for (mut into, from) in [(noops(), l10n()), (l10n(), noops())] {
        into.absorb_missing(from);
        assert!(into.function_index["__"].ends_with("wp-includes/l10n.php"));
        assert!(into.function_index["get_file"].ends_with("wp-admin/includes/noop.php"));
    }
}
