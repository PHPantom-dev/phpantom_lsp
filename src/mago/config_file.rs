//! Finding and reading a project's Mago config, the way Mago does.
//!
//! The config is one file at the workspace root, in TOML, YAML or JSON,
//! which can build on others through `extends`.  Every reader deserializes
//! the parts it needs from the merged result, so none of them has to know
//! how many files that came from.
//!
//! The user-wide config Mago falls back to is not looked for: it says
//! nothing about what this project uses Mago for.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

/// The extensions Mago reads, in the order it prefers them.
const EXTENSIONS: [&str; 4] = ["toml", "yaml", "yml", "json"];

/// The Mago config of the project at `workspace_root`, if it has one.
///
/// A `mago.dist.*` file is what a project ships for others to override with
/// a `mago.*` of their own.
pub(crate) fn find(workspace_root: &Path) -> Option<PathBuf> {
    find_named(workspace_root, "mago").or_else(|| find_named(workspace_root, "mago.dist"))
}

fn find_named(directory: &Path, name: &str) -> Option<PathBuf> {
    EXTENSIONS
        .iter()
        .map(|extension| directory.join(format!("{name}.{extension}")))
        .find(|candidate| candidate.is_file())
}

/// Read `T` from the config at `path` merged with the files it extends.
pub(crate) fn load<T: DeserializeOwned>(path: &Path) -> Result<T, String> {
    let merged = load_layer(path, &mut HashSet::new())?;
    serde_json::from_value(merged).map_err(|e| parse_error(path, e))
}

/// The config at `path` on top of the files it extends, which are in turn on
/// top of each other in the order they are listed.
///
/// `visited` holds every file read so far.  Mago refuses to read one twice,
/// whether that is a cycle or two files that share a parent.
fn load_layer(path: &Path, visited: &mut HashSet<PathBuf>) -> Result<Value, String> {
    let canonical = dunce::canonicalize(path).map_err(|e| read_error(path, e))?;
    if !visited.insert(canonical) {
        return Err(format!(
            "Failed to read the Mago config: {} is extended more than once",
            path.display()
        ));
    }

    let source = crate::util::read_file_to_string(path).map_err(|e| read_error(path, e))?;
    let mut config = parse(path, &source)?;
    let Some(extends) = config
        .as_object_mut()
        .and_then(|table| table.remove("extends"))
    else {
        return Ok(config);
    };
    let entries = match Extends::deserialize(extends) {
        Ok(Extends::One(entry)) => vec![entry],
        Ok(Extends::Many(entries)) => entries,
        Err(_) => {
            return Err(parse_error(
                path,
                "`extends` must be a path or a list of paths",
            ));
        }
    };

    let directory = path.parent().unwrap_or(Path::new(""));
    let mut merged = Value::Object(serde_json::Map::new());
    for entry in entries {
        let mut parent = directory.join(entry);
        if parent.is_dir() {
            // Mago skips a directory without a config.
            match find_named(&parent, "mago") {
                Some(file) => parent = file,
                None => continue,
            }
        }
        merge(&mut merged, load_layer(&parent, visited)?);
    }
    merge(&mut merged, config);
    Ok(merged)
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Extends {
    One(String),
    Many(Vec<String>),
}

fn parse(path: &Path, source: &str) -> Result<Value, String> {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match extension.as_str() {
        "toml" => toml::from_str(source).map_err(|e| parse_error(path, e)),
        "yaml" | "yml" => serde_norway::from_str(source).map_err(|e| parse_error(path, e)),
        "json" => serde_json::from_str(source).map_err(|e| parse_error(path, e)),
        _ => Err(parse_error(path, "not a TOML, YAML or JSON file")),
    }
}

/// Lay `layer` over `base`: tables are merged, lists are concatenated, and
/// anything else is replaced.
///
/// Mago replaces one list as well, the `command` of an extension host, which
/// nothing here reads.
fn merge(base: &mut Value, layer: Value) {
    match (base, layer) {
        (Value::Object(base), Value::Object(layer)) => {
            for (key, value) in layer {
                match base.get_mut(&key) {
                    Some(existing) => merge(existing, value),
                    None => {
                        base.insert(key, value);
                    }
                }
            }
        }
        (Value::Array(base), Value::Array(layer)) => base.extend(layer),
        (base, layer) => *base = layer,
    }
}

fn read_error(path: &Path, error: std::io::Error) -> String {
    format!("Failed to read {}: {}", path.display(), error)
}

fn parse_error(path: &Path, error: impl std::fmt::Display) -> String {
    format!("Failed to parse {}: {}", path.display(), error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn project(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (name, content) in files {
            let path = dir.path().join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, content).unwrap();
        }
        dir
    }

    /// The merged config of a project with these files.
    fn merged(files: &[(&str, &str)]) -> Result<Value, String> {
        let dir = project(files);
        load(&find(dir.path()).expect("expected a config"))
    }

    #[test]
    fn a_config_is_found_in_the_order_mago_looks() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(find(dir.path()), None);
        // From the last choice to the first.
        for name in [
            "mago.dist.json",
            "mago.dist.yml",
            "mago.dist.yaml",
            "mago.dist.toml",
            "mago.json",
            "mago.yml",
            "mago.yaml",
            "mago.toml",
        ] {
            let path = dir.path().join(name);
            std::fs::write(&path, "").unwrap();
            assert_eq!(find(dir.path()), Some(path));
        }
    }

    #[test]
    fn every_format_reads_the_same() {
        let expected = json!({"formatter": {"print-width": 100, "excludes": ["a"]}});
        for (name, source) in [
            (
                "mago.toml",
                "[formatter]\nprint-width = 100\nexcludes = [\"a\"]\n",
            ),
            (
                "mago.yaml",
                "formatter:\n  print-width: 100\n  excludes: [a]\n",
            ),
            (
                "mago.dist.yml",
                "formatter:\n  print-width: 100\n  excludes:\n    - a\n",
            ),
            (
                "mago.json",
                r#"{"formatter": {"print-width": 100, "excludes": ["a"]}}"#,
            ),
        ] {
            assert_eq!(merged(&[(name, source)]).as_ref(), Ok(&expected), "{name}");
        }
    }

    #[test]
    fn later_files_are_merged_over_the_ones_they_extend() {
        let config = merged(&[
            (
                "mago.toml",
                "extends = [\"first.yaml\", \"second.json\"]\n\
                 [source]\nexcludes = [\"own\"]\n[formatter]\ntab-width = 3\n",
            ),
            (
                "first.yaml",
                "source: {excludes: [first]}\nformatter: {tab-width: 1, print-width: 1}\n",
            ),
            (
                "second.json",
                r#"{"source": {"excludes": ["second"]},
                    "formatter": {"tab-width": 2, "print-width": 2, "use-tabs": true}}"#,
            ),
        ]);
        assert_eq!(
            config,
            Ok(json!({
                "source": {"excludes": ["first", "second", "own"]},
                "formatter": {"tab-width": 3, "print-width": 2, "use-tabs": true},
            }))
        );
    }

    /// A path is relative to the file that has it, and a directory stands for
    /// the config in it.
    #[test]
    fn extended_paths_are_resolved_from_the_file_that_has_them() {
        let config = merged(&[
            ("mago.toml", "extends = [\"standards/php\", \"empty\"]\n"),
            ("standards/php/mago.yml", "extends: ../base.toml\n"),
            ("standards/base.toml", "[linter]\n"),
            // Only a project's own config can be a `dist` file.
            ("empty/mago.dist.toml", "[analyzer]\n"),
        ]);
        assert_eq!(config, Ok(json!({"linter": {}})));
    }

    #[test]
    fn a_config_mago_rejects_is_an_error() {
        for (files, reason) in [
            (
                &[("mago.toml", "extends = \"gone.toml\"\n")][..],
                "gone.toml",
            ),
            (
                &[
                    ("mago.toml", "extends = \"a.toml\"\n"),
                    ("a.toml", "extends = \"mago.toml\"\n"),
                ],
                "more than once",
            ),
            (
                &[("mago.toml", "extends = \"mago.ini\"\n"), ("mago.ini", "")],
                "mago.ini",
            ),
            (&[("mago.toml", "extends = 1\n")], "`extends`"),
            (
                &[
                    ("mago.toml", "extends = \"a.yaml\"\n"),
                    ("a.yaml", "a: [\n"),
                ],
                "a.yaml",
            ),
        ] {
            let error = merged(files).unwrap_err();
            assert!(error.contains(reason), "{error}");
        }
    }
}
