//! `analyze --resolutions` lists every reference with the declaration it
//! resolves to, so two runs can be diffed.

use std::fs;

use phpantom_lsp::analyse::{AnalyseOptions, CodeFilter, OutputFormat, SeverityFilter};

fn project() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(
        root.join("composer.json"),
        r#"{ "autoload": { "psr-4": { "App\\": "src/" } } }"#,
    )
    .unwrap();
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(
        root.join("src/Base.php"),
        "<?php\nnamespace App;\nclass Base { public function save(): void {} }\n",
    )
    .unwrap();
    fs::write(
        root.join("src/Child.php"),
        "<?php\nnamespace App;\nclass Child extends Base {}\n",
    )
    .unwrap();
    fs::write(
        root.join("src/Other.php"),
        "<?php\nnamespace App;\nclass Other { public function save(): void {} }\n",
    )
    .unwrap();
    fs::write(
        root.join("src/use.php"),
        "<?php\nnamespace App;\n\nfunction run(Child $child, Child|Other $either): void {\n    $child->save();\n    $either->save();\n    $child->missing();\n    strlen('é'); strlen('x');\n}\n",
    )
    .unwrap();
    dir
}

async fn dump(root: &std::path::Path, path_filters: Vec<std::path::PathBuf>) -> (i32, String) {
    let mut out = Vec::new();
    let code = phpantom_lsp::analyse::run_resolutions(
        AnalyseOptions {
            workspace_root: root.to_path_buf(),
            path_filters,
            severity_filter: SeverityFilter::All,
            code_filter: CodeFilter::default(),
            use_colour: false,
            output_format: OutputFormat::Table,
            debug: false,
            verbosity: 0,
            global_config: None,
        },
        &mut out,
    )
    .await;
    (code, String::from_utf8(out).unwrap())
}

#[tokio::test]
async fn every_reference_is_listed_with_its_declaration() {
    let dir = project();
    let (code, out) = dump(dir.path(), Vec::new()).await;
    assert_eq!(code, 0);
    // Declarations are left out, a union receiver lists each declaration it
    // reaches, an unresolved member shows `-`, and columns count characters
    // (the second `strlen` follows a two-byte `é`).
    let expected = "\
src/Child.php:3:21\tclass\tBase\tApp\\Base
src/use.php:4:14\ttype\tChild\tApp\\Child
src/use.php:4:28\ttype\tChild\tApp\\Child
src/use.php:4:34\ttype\tOther\tApp\\Other
src/use.php:5:13\tmethod\tsave\tApp\\Base::save
src/use.php:6:14\tmethod\tsave\tApp\\Base::save|App\\Other::save
src/use.php:7:13\tmethod\tmissing\t-
src/use.php:8:5\tfunction\tstrlen\tstrlen
src/use.php:8:18\tfunction\tstrlen\tstrlen
";
    assert_eq!(out, expected);
}

#[tokio::test]
async fn a_path_filter_limits_the_dump() {
    let dir = project();
    let (_, out) = dump(dir.path(), vec![dir.path().join("src/Child.php")]).await;
    assert_eq!(out, "src/Child.php:3:21\tclass\tBase\tApp\\Base\n");
}
