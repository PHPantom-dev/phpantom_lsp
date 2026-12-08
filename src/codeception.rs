//! Codeception's configuration, read for the code `codecept build`
//! generates.
//!
//! The build writes each suite actor's actions (`$I->amOnPage()`) into a
//! trait under `_generated/` in the support directory, which Codeception's
//! bootstrap keeps out of version control, and Codeception loads its
//! support classes with an autoloader of its own.  The workspace walk skips
//! what `.gitignore` excludes, so unless `composer.json` happens to
//! autoload the support directory nothing finds the trait.  Discovery
//! indexes the directories found here the way it indexes an
//! `[indexing] include` path.

use std::path::{Path, PathBuf};

/// The configuration files Codeception reads in a directory, the second
/// over the first.
const CONFIG_FILES: [&str; 2] = ["codeception.dist.yml", "codeception.yml"];

/// The `_generated/` directories of the Codeception configuration in
/// `root` that exist: the one in the support directory it names, and those
/// of the applications it includes.
pub(crate) fn generated_dirs(root: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let Some(config) = Config::read(root) else {
        return dirs;
    };
    config.push_generated_dir(root, &mut dirs);
    for include in &config.include {
        // Codeception searches below an entry holding `?`, `.` or `*` for
        // the configurations it matches; only a plain directory is
        // followed here.
        if include.contains(['?', '.', '*']) {
            continue;
        }
        let dir = root.join(include);
        if let Some(included) = Config::read(&dir) {
            included.push_generated_dir(&dir, &mut dirs);
        }
    }
    dirs
}

/// What a Codeception configuration says about where its code lives.
#[derive(Default)]
struct Config {
    /// `paths: support:`.
    support: Option<String>,
    /// `paths: helpers:`, the older name Codeception falls back to.
    helpers: Option<String>,
    /// `include:`, the directories of the applications whose tests the
    /// configuration runs, each with a configuration of its own.
    include: Vec<String>,
}

/// The top-level key of a configuration a line is under.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Include,
    Paths,
    Other,
}

impl Config {
    /// The configuration in `dir`, its `codeception.yml` read over its
    /// `codeception.dist.yml`, or `None` when it has neither.
    fn read(dir: &Path) -> Option<Self> {
        let mut config: Option<Config> = None;
        for name in CONFIG_FILES {
            if let Ok(content) = std::fs::read_to_string(dir.join(name)) {
                config.get_or_insert_default().merge(&content);
            }
        }
        config
    }

    /// Read the YAML `content` over what an earlier file said, the way
    /// Codeception merges the two: a path it sets replaces the earlier
    /// one, and its includes join the earlier ones.
    fn merge(&mut self, content: &str) {
        let mut section = Section::Other;
        // The indentation of the keys under `paths:`, from its first one.
        let mut paths_indent = None;
        for (_, line) in crate::framework::line_offsets(content) {
            let line = crate::symfony::resources::yaml_content_before_comment(line);
            let text = line.trim();
            if text.is_empty() || text == "---" {
                continue;
            }
            let indent = crate::framework::leading_spaces(line);
            let item = text
                .strip_prefix('-')
                .filter(|rest| rest.is_empty() || rest.starts_with([' ', '\t']));
            // A block sequence can sit at its key's own indentation, so an
            // item does not end the section.
            if indent == 0 && item.is_none() {
                section = Section::Other;
                let Some((key, value)) = text.split_once(':') else {
                    continue;
                };
                let value = value.trim();
                match crate::framework::strip_yaml_quotes(key.trim_end()).0 {
                    "include" => {
                        section = Section::Include;
                        match value.strip_prefix('[') {
                            Some(list) => {
                                flow_items(list, ']').for_each(|entry| self.push_include(entry))
                            }
                            None => self.push_include(value),
                        }
                    }
                    "paths" => {
                        section = Section::Paths;
                        paths_indent = None;
                        if let Some(mapping) = value.strip_prefix('{') {
                            for entry in flow_items(mapping, '}') {
                                if let Some((key, value)) = entry.split_once(':') {
                                    self.set_path(key, value);
                                }
                            }
                        }
                    }
                    _ => {}
                }
                continue;
            }
            match (section, item) {
                (Section::Include, Some(entry)) => self.push_include(entry),
                (Section::Paths, None) => {
                    if *paths_indent.get_or_insert(indent) == indent
                        && let Some((key, value)) = text.split_once(':')
                    {
                        self.set_path(key, value);
                    }
                }
                _ => {}
            }
        }
    }

    fn push_include(&mut self, raw: &str) {
        if let Some(entry) = scalar(raw)
            && !self.include.contains(&entry)
        {
            self.include.push(entry);
        }
    }

    fn set_path(&mut self, key: &str, raw_value: &str) {
        let slot = match crate::framework::strip_yaml_quotes(key.trim()).0 {
            "support" => &mut self.support,
            "helpers" => &mut self.helpers,
            _ => return,
        };
        *slot = scalar(raw_value);
    }

    /// Add the `_generated/` directory of the support directory to `dirs`,
    /// with the configuration read from `dir`, if it exists.
    fn push_generated_dir(&self, dir: &Path, dirs: &mut Vec<PathBuf>) {
        let Some(support) = self.support.as_deref().or(self.helpers.as_deref()) else {
            return;
        };
        let generated = dir.join(support).join("_generated");
        if generated.is_dir() && !dirs.contains(&generated) {
            dirs.push(generated);
        }
    }
}

/// The comma-separated entries of a flow collection whose opening bracket
/// has been stripped, up to its `close` bracket.
fn flow_items(body: &str, close: char) -> impl Iterator<Item = &str> {
    body.split_once(close)
        .map_or(body, |(inside, _)| inside)
        .split(',')
}

/// A YAML scalar without its quotes, or `None` for an empty value or a
/// null.
fn scalar(raw: &str) -> Option<String> {
    let value = crate::framework::strip_yaml_quotes(raw.trim()).0.trim();
    let null = value.is_empty() || value == "~" || value.eq_ignore_ascii_case("null");
    (!null).then(|| value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::fs;

    /// A temp directory holding `files`, each `(relative path, contents)`,
    /// and the `dirs` given.
    fn project(files: &[(&str, &str)], dirs: &[&str]) -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        for (path, contents) in files {
            let path = root.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, contents).unwrap();
        }
        for dir in dirs {
            fs::create_dir_all(root.path().join(dir)).unwrap();
        }
        root
    }

    #[test]
    fn reads_the_support_path_codecept_bootstrap_writes() {
        // Verbatim what `codecept bootstrap --namespace Tests` writes.
        let root = project(
            &[(
                "codeception.yml",
                "namespace: Tests\n\
                 support_namespace: Support\n\
                 paths:\n    \
                     tests: tests\n    \
                     output: tests/_output\n    \
                     data: tests/Support/Data\n    \
                     support: tests/Support\n    \
                     envs: tests/_envs\n\
                 actor_suffix: Tester\n\
                 extensions:\n    \
                     enabled:\n        \
                         - Codeception\\Extension\\RunFailed\n",
            )],
            &["tests/Support/_generated"],
        );
        assert_eq!(
            generated_dirs(root.path()),
            [root.path().join("tests/Support/_generated")]
        );
    }

    #[test]
    fn codeception_yml_is_read_over_the_dist_file() {
        let root = project(
            &[
                (
                    "codeception.dist.yml",
                    "paths:\n  tests: tests\n  support: tests/_support\n",
                ),
                (
                    "codeception.yml",
                    "paths:\r\n  support: 'tests/Support' # moved\r\n",
                ),
            ],
            &["tests/_support/_generated", "tests/Support/_generated"],
        );
        assert_eq!(
            generated_dirs(root.path()),
            [root.path().join("tests/Support/_generated")]
        );
    }

    #[test]
    fn falls_back_to_the_helpers_path() {
        let root = project(
            &[(
                "codeception.dist.yml",
                "paths: { tests: tests, helpers: \"tests/_helpers\" }\n",
            )],
            &["tests/_helpers/_generated"],
        );
        assert_eq!(
            generated_dirs(root.path()),
            [root.path().join("tests/_helpers/_generated")]
        );
    }

    #[test]
    fn follows_the_applications_a_configuration_includes() {
        // Laid out like the Yii 2 advanced application template.
        let app = "namespace: frontend\\tests\npaths:\n    support: tests/_support\n";
        let root = project(
            &[
                (
                    "codeception.yml",
                    "include:\n- common\n- frontend # the site\n- apps/*\npaths:\n    output: console/runtime/output\n",
                ),
                ("common/codeception.yml", app),
                ("frontend/codeception.yml", app),
                ("apps/admin/codeception.yml", app),
            ],
            &[
                "common/tests/_support/_generated",
                "frontend/tests/_support/_generated",
                "apps/admin/tests/_support/_generated",
            ],
        );
        assert_eq!(
            generated_dirs(root.path()),
            [
                root.path().join("common/tests/_support/_generated"),
                root.path().join("frontend/tests/_support/_generated"),
            ]
        );

        let flow = project(
            &[
                ("codeception.yml", "include: [ 'backend' ]\n"),
                ("backend/codeception.yml", app),
            ],
            &["backend/tests/_support/_generated"],
        );
        assert_eq!(
            generated_dirs(flow.path()),
            [flow.path().join("backend/tests/_support/_generated")]
        );
    }

    #[test]
    fn nothing_without_a_configuration_or_a_generated_directory() {
        let bare = project(&[], &["tests/Support/_generated"]);
        assert!(generated_dirs(bare.path()).is_empty());

        let unbuilt = project(
            &[("codeception.yml", "paths:\n    support: tests/Support\n")],
            &["tests/Support"],
        );
        assert!(generated_dirs(unbuilt.path()).is_empty());
    }
}
