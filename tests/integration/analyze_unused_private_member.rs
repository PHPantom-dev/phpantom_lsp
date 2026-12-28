//! `analyze` limited to part of a project counts the uses of a private
//! member that closures in the rest of the project make.

use crate::common::write_file_at;
use std::path::{Path, PathBuf};

const BOUND: &str =
    "<?php\nnamespace App;\nclass Bound {\n    private function hidden(): void {}\n}\n";

fn project(files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    write_file_at(
        dir.path(),
        "composer.json",
        r#"{"autoload": {"psr-4": {"App\\": "src/"}}}"#,
    );
    write_file_at(dir.path(), "src/Bound.php", BOUND);
    for (path, content) in files {
        write_file_at(dir.path(), path, content);
    }
    dir
}

async fn analyze(root: &Path, selected: &str) -> i32 {
    phpantom_lsp::analyse::run(phpantom_lsp::analyse::AnalyseOptions {
        workspace_root: root.to_path_buf(),
        path_filters: vec![PathBuf::from(selected)],
        severity_filter: phpantom_lsp::analyse::SeverityFilter::All,
        code_filter: phpantom_lsp::analyse::CodeFilter::default(),
        use_colour: false,
        output_format: phpantom_lsp::analyse::OutputFormat::Json,
        debug: true,
        verbosity: 0,
        global_config: None,
    })
    .await
}

#[tokio::test]
async fn a_closure_outside_the_selection_uses_the_member() {
    // The binding goes through a function and a class only the unselected
    // file declares, one of them outside every autoload root.
    let dir = project(&[(
        "bootstrap/app.php",
        r#"<?php
namespace Boot;
use App\Bound;
final class Binder {
    /** @param-closure-this Bound $callback */
    public function bind(callable $callback): void {}
}
function binder(): Binder { return new Binder(); }
binder()->bind(function () { $this->hidden(); });
"#,
    )]);
    assert_eq!(analyze(dir.path(), "src/Bound.php").await, 0);
}

#[tokio::test]
async fn a_closure_bound_to_another_class_does_not_use_the_member() {
    let dir = project(&[(
        "src/Provider.php",
        r#"<?php
namespace App;
class Provider {
    private function hidden(): void {}
    public function boot(): void {
        (function () { $this->hidden(); })->call(new Provider());
    }
}
"#,
    )]);
    assert_eq!(analyze(dir.path(), "src/Bound.php").await, 1);
}

#[tokio::test]
async fn a_closure_in_an_excluded_path_does_not_use_the_member() {
    let dir = project(&[
        (
            "src/Provider.php",
            "<?php\nnamespace App;\n(function () { $this->hidden(); })->call(new Bound());\n",
        ),
        (
            ".phpantom.toml",
            "[indexing]\nexclude = [\"src/Provider.php\"]\n",
        ),
    ]);
    assert_eq!(analyze(dir.path(), "src/Bound.php").await, 1);
}
