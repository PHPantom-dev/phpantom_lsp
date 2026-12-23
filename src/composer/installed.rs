//! `vendor/composer/installed.json`: the packages Composer installed and
//! where each one lives on disk.

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use crate::atom::{Atom, atom};

use super::psr4::{Psr4Mapping, normalise_path, normalise_prefix};

/// The package list from `vendor/composer/installed.json`, together with
/// the directories its paths are relative to.
pub(crate) struct InstalledPackages {
    /// Every entry of the package list, in `installed.json` order.
    pub(crate) packages: Vec<serde_json::Value>,
    /// `<vendor>/composer`, the directory each `install-path` is relative
    /// to.
    composer_dir: PathBuf,
    /// `<vendor>`, where a package without an `install-path` lives under
    /// its own name.
    vendor_path: PathBuf,
}

impl InstalledPackages {
    /// Where `package` is installed: its `install-path`, which Composer 2
    /// writes relative to `vendor/composer` and which also covers path
    /// repositories and custom installers, else `vendor/<name>`, the
    /// Composer 1 layout.  Canonicalized, so a symlinked package resolves
    /// to the directory it points at.
    ///
    /// `None` when the entry names neither, or nothing is installed there
    /// (a package `composer install` has not fetched yet).
    pub(crate) fn package_root(&self, package: &serde_json::Value) -> Option<PathBuf> {
        let root = match package.get("install-path").and_then(|p| p.as_str()) {
            Some(install_path) => self.composer_dir.join(install_path),
            None => self.vendor_path.join(package.get("name")?.as_str()?),
        };
        let root = dunce::canonicalize(&root).unwrap_or(root);
        root.is_dir().then_some(root)
    }
}

/// Resolve a path from a dependency's `autoload` section against
/// `package_root`.
///
/// Composer concatenates the two, so `"/"` is the package itself and
/// `"/src"` its `src` directory.  `Path::join` would treat either as
/// absolute and discard `package_root`, turning `"/"` into the root of
/// the filesystem.  Like Composer, this reads `\` as a separator on every
/// platform and resolves `..` by the text of the path, so `"../"` is the
/// directory the package lies in.
pub(crate) fn package_autoload_path(package_root: &Path, path: &str) -> PathBuf {
    let mut resolved = package_root.to_path_buf();
    for component in Path::new(&path.replace('\\', "/")).components() {
        match component {
            Component::Normal(part) => resolved.push(part),
            Component::ParentDir => {
                resolved.pop();
            }
            Component::Prefix(_) | Component::RootDir | Component::CurDir => {}
        }
    }
    resolved
}

/// Parse the package list out of `installed.json` text.
///
/// The file has two formats: Composer 1 writes a top-level array of
/// packages, Composer 2 writes `{ "packages": [...] }`. Returns an empty
/// list for anything else, and logs unparseable JSON.
pub(crate) fn parse_installed_packages(content: &str) -> Vec<serde_json::Value> {
    match serde_json::from_str::<serde_json::Value>(content) {
        Ok(serde_json::Value::Array(packages)) => packages,
        Ok(serde_json::Value::Object(mut root)) => match root.remove("packages") {
            Some(serde_json::Value::Array(packages)) => packages,
            _ => Vec::new(),
        },
        Ok(_) => Vec::new(),
        Err(e) => {
            tracing::warn!("Failed to parse Composer's installed.json: {e}");
            Vec::new()
        }
    }
}

/// Read and parse `<workspace_root>/<vendor_dir>/composer/installed.json`.
///
/// Returns `None` when the file is missing or unreadable; see
/// [`parse_installed_packages`] for the formats it accepts.
pub(crate) fn read_installed_packages(
    workspace_root: &Path,
    vendor_dir: &str,
) -> Option<InstalledPackages> {
    let vendor_path = workspace_root.join(vendor_dir);
    let composer_dir = vendor_path.join("composer");
    let content = super::read_composer_file(&composer_dir.join("installed.json"))?;
    Some(InstalledPackages {
        packages: parse_installed_packages(&content),
        composer_dir,
        vendor_path,
    })
}

/// The names of the packages in `<workspace_root>/<vendor_dir>/composer/installed.json`.
///
/// Reads only the names, so the rest of each entry (autoload maps,
/// descriptions, …) is skipped rather than built into a JSON tree.
/// Returns `None` when the file is missing, unreadable or unparseable.
pub(crate) fn read_installed_package_names(
    workspace_root: &Path,
    vendor_dir: &str,
) -> Option<Vec<String>> {
    #[derive(serde::Deserialize)]
    struct Entry {
        name: String,
    }
    #[derive(serde::Deserialize)]
    struct Composer2 {
        packages: Vec<Entry>,
    }

    let path = workspace_root
        .join(vendor_dir)
        .join("composer")
        .join("installed.json");
    let content = super::read_composer_file(&path)?;
    // Composer 1 writes a top-level array, Composer 2 an object.
    let entries = if content.trim_start().starts_with('[') {
        serde_json::from_str::<Vec<Entry>>(&content)
    } else {
        serde_json::from_str::<Composer2>(&content).map(|root| root.packages)
    };
    match entries {
        Ok(entries) => Some(entries.into_iter().map(|entry| entry.name).collect()),
        Err(e) => {
            tracing::warn!("Failed to parse Composer's installed.json: {e}");
            None
        }
    }
}

/// Extract PSR-4 mappings from path-repository packages in `installed.json`.
///
/// Path-repository packages (Composer `"type": "path"` repositories) are
/// local packages symlinked into `vendor/`.  They are project code that
/// happens to be organized as Composer packages — e.g. the `internachi/modular`
/// pattern where each module lives under `app-modules/` or similar and has
/// its own `composer.json` with PSR-4 mappings.
///
/// A package is included only when **all three** conditions are met:
///
/// 1. `dist.type == "path"` in `installed.json`.
/// 2. `transport-options.symlink == true` — the package is symlinked into
///    vendor, not copied.  A copied path-repo is effectively a snapshot
///    and should be treated as a regular vendor package.
/// 3. The canonicalized (symlink-resolved) package root is a subdirectory
///    of the workspace root but is **not** inside `vendor/`.  A symlink
///    pointing outside the project (e.g. a shared library on disk) is not
///    project code; neither is a package whose canonical path resolves
///    back inside `vendor/` — that is an ordinary vendored dependency,
///    already covered by the vendor classmap and service-provider scan,
///    and must not be walked by the diagnostics pass as user source.
///
/// Their `autoload.psr-4` entries and `install-path` fields are combined
/// to produce absolute directory mappings that can be appended to the
/// project's own `psr4_mappings`.
///
/// Returns an empty `Vec` if `installed.json` does not exist, cannot be
/// parsed, or contains no qualifying path-repository packages.
pub fn extract_path_repo_psr4_mappings(
    workspace_root: &Path,
    vendor_dir: &str,
) -> Vec<Psr4Mapping> {
    match read_installed_packages(workspace_root, vendor_dir) {
        Some(installed) => path_repo_psr4_mappings(workspace_root, &installed),
        None => Vec::new(),
    }
}

/// [`extract_path_repo_psr4_mappings`] over an `installed.json` already
/// read.
pub(crate) fn path_repo_psr4_mappings(
    workspace_root: &Path,
    installed: &InstalledPackages,
) -> Vec<Psr4Mapping> {
    let canonical_root =
        dunce::canonicalize(workspace_root).unwrap_or_else(|_| workspace_root.to_path_buf());
    let canonical_vendor = dunce::canonicalize(&installed.vendor_path)
        .unwrap_or_else(|_| installed.vendor_path.clone());
    let mut mappings = Vec::new();

    for package in &installed.packages {
        // Condition 1: dist.type must be "path".
        if !is_path_repository(package) {
            continue;
        }

        // Condition 2: must be symlinked, not copied.
        let is_symlinked = package
            .get("transport-options")
            .and_then(|t| t.get("symlink"))
            .and_then(|s| s.as_bool())
            == Some(true);
        if !is_symlinked {
            continue;
        }

        // Canonical, so the symlink leads to the real location.
        let Some(pkg_root) = installed.package_root(package) else {
            continue;
        };

        // Condition 3: the resolved path must be inside the workspace but
        // NOT inside the vendor directory.  Path repositories are project
        // code only when they are symlinked *out* of vendor (e.g. the
        // internachi/modular pattern, where modules live under
        // `app-modules/` and are symlinked into vendor).  A package whose
        // canonical path resolves back inside `vendor/` — because the
        // symlink target is itself in vendor, or the symlink was
        // materialised into a real copy — is an ordinary vendored
        // dependency.  It is already covered by the vendor classmap for
        // resolution and by the service-provider scan for macros, so
        // adding its PSR-4 mapping here would only cause the diagnostics
        // pass to walk and analyse the whole dependency as if it were the
        // user's own source.
        if !pkg_root.starts_with(&canonical_root) || pkg_root.starts_with(&canonical_vendor) {
            continue;
        }

        let Some(psr4) = package
            .get("autoload")
            .and_then(|a| a.get("psr-4"))
            .and_then(|p| p.as_object())
        else {
            continue;
        };

        for (prefix, paths) in psr4 {
            // The prefix should end with `\` per PSR-4 convention.
            let normalised = normalise_prefix(prefix);

            // paths can be a string or an array of strings.
            let dirs: Vec<&str> = if let Some(s) = paths.as_str() {
                vec![s]
            } else if let Some(arr) = paths.as_array() {
                arr.iter().filter_map(|v| v.as_str()).collect()
            } else {
                continue;
            };

            for dir in dirs {
                let abs_path = package_autoload_path(&pkg_root, dir);
                if abs_path.is_dir() {
                    mappings.push(Psr4Mapping {
                        prefix: normalised.clone(),
                        base_path: normalise_path(&abs_path.to_string_lossy()),
                        is_dev: false,
                    });
                }
            }
        }
    }

    // Sort by prefix length descending (longest-prefix-first matching).
    mappings.sort_by_key(|m| std::cmp::Reverse(m.prefix.len()));

    mappings
}

/// Packages whose name says stubs but which are not a stub source.
///
/// `phpstan/php-8-stubs` holds one signature-only declaration per
/// built-in function, less precise than the embedded stubs and their
/// corrections, and would replace every built-in it covers.
/// `php-stubs/generator` is the tool that writes stub packages.
const NOT_STUB_PACKAGES: &[&str] = &["phpstan/php-8-stubs", "php-stubs/generator"];

/// Whether an `installed.json` entry is a stub package: declarations
/// meant to describe code that is not installed (WordPress core, a PHP
/// extension), which win over any other declaration of the same name.
///
/// Recognised by name (`jetbrains/phpstorm-stubs`, `php-stubs/*`,
/// `*-stubs`) or by the `phpstorm-stubs` and `php-stubs` package types
/// some stub packages declare.
fn is_stub_package(package: &serde_json::Value) -> bool {
    let name = package.get("name").and_then(|n| n.as_str()).unwrap_or("");
    if NOT_STUB_PACKAGES.contains(&name) {
        return false;
    }
    name.starts_with("php-stubs/")
        || name.ends_with("-stubs")
        || matches!(
            package.get("type").and_then(|t| t.as_str()),
            Some("phpstorm-stubs" | "php-stubs")
        )
}

/// The roots of the installed packages that live outside the vendor
/// directory: path repositories symlinked into it, and packages a custom
/// installer placed elsewhere.  Each is given canonically and, when that
/// differs, as `install-path` spells it from the vendor directory.
pub(crate) fn linked_package_roots(installed: &InstalledPackages) -> Vec<PathBuf> {
    roots_outside_vendor(installed, |_| true)
}

/// The roots of the packages a custom installer placed outside the vendor
/// directory (Drupal core and contributed extensions under the web root,
/// say), spelled as [`linked_package_roots`] spells them.  Path
/// repositories are left out: they are the project's own code, linked in.
pub(crate) fn installed_package_roots(installed: &InstalledPackages) -> Vec<PathBuf> {
    roots_outside_vendor(installed, |package| !is_path_repository(package))
}

fn is_path_repository(package: &serde_json::Value) -> bool {
    package
        .get("dist")
        .and_then(|d| d.get("type"))
        .and_then(|t| t.as_str())
        == Some("path")
}

fn roots_outside_vendor(
    installed: &InstalledPackages,
    include: impl Fn(&serde_json::Value) -> bool,
) -> Vec<PathBuf> {
    let canonical_vendor = dunce::canonicalize(&installed.vendor_path)
        .unwrap_or_else(|_| installed.vendor_path.clone());
    let mut roots = Vec::new();
    for package in installed.packages.iter().filter(|package| include(package)) {
        let Some(root) = installed.package_root(package) else {
            continue;
        };
        if root.starts_with(&canonical_vendor) {
            continue;
        }
        if let Some(install_path) = package.get("install-path").and_then(|p| p.as_str()) {
            let spelled =
                crate::document_links::normalize_path(&installed.composer_dir.join(install_path));
            if spelled != root {
                roots.push(spelled);
            }
        }
        roots.push(root);
    }
    roots
}

/// What an installed package's `composer.json` says about other packages,
/// as far as it decides whose classes its code can name.
pub(crate) struct PackageLinks {
    name: Atom,
    /// The packages it stands in for (`replace`, `provide`).
    provides: Vec<Atom>,
    /// The packages its code may name classes of: what it requires, and what
    /// it works with when installed, which it lists under `require-dev` and
    /// `suggest`.
    references: Vec<Atom>,
}

/// The [`PackageLinks`] of each installed package.
pub(crate) fn package_links(installed: &InstalledPackages) -> Vec<PackageLinks> {
    let names = |package: &serde_json::Value, sections: &[&str]| {
        sections
            .iter()
            .filter_map(|section| package.get(section)?.as_object())
            .flat_map(|section| section.keys())
            .map(|name| atom(name))
            .collect()
    };
    installed
        .packages
        .iter()
        .filter_map(|package| {
            Some(PackageLinks {
                name: atom(package.get("name")?.as_str()?),
                provides: names(package, &["replace", "provide"]),
                references: names(package, &["require", "require-dev", "suggest"]),
            })
        })
        .collect()
}

/// The packages whose code can reach `package`: itself, the ones that may
/// name its classes, and the ones that may name theirs.
pub(crate) fn packages_reaching<'a>(
    package: Atom,
    links: impl Iterator<Item = &'a PackageLinks> + Clone,
) -> HashSet<Atom> {
    let mut reaching = HashSet::from([package]);
    let mut pending = vec![package];
    while let Some(target) = pending.pop() {
        let mut spellings = vec![target];
        for link in links.clone().filter(|link| link.name == target) {
            spellings.extend(&link.provides);
        }
        for link in links.clone() {
            if link.references.iter().any(|name| spellings.contains(name))
                && reaching.insert(link.name)
            {
                pending.push(link.name);
            }
        }
    }
    reaching
}

/// The install roots of the stub packages Composer installed, in
/// `installed.json` order.
pub(crate) fn stub_package_roots(installed: &InstalledPackages) -> Vec<PathBuf> {
    installed
        .packages
        .iter()
        .filter(|package| is_stub_package(package))
        .filter_map(|package| installed.package_root(package))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_package_is_reached_by_what_may_name_its_classes() {
        let installed = InstalledPackages {
            packages: parse_installed_packages(
                r#"{"packages": [
                    {"name": "acme/framework", "replace": {"acme/support": "self.version"}},
                    {"name": "acme/plugin", "require": {"acme/support": "^1.0"}},
                    {"name": "acme/addon", "suggest": {"acme/plugin": "For more"}},
                    {"name": "acme/bridge", "require-dev": {"acme/framework": "^1.0"}},
                    {"name": "acme/yaml", "require": {"php": ">=8.1"}}
                ]}"#,
            ),
            composer_dir: PathBuf::new(),
            vendor_path: PathBuf::new(),
        };
        let links = package_links(&installed);
        let reaching = |name: &str| packages_reaching(atom(name), links.iter());
        let names = |names: &[&str]| names.iter().map(|name| atom(name)).collect::<HashSet<_>>();

        assert_eq!(
            reaching("acme/framework"),
            names(&["acme/framework", "acme/plugin", "acme/addon", "acme/bridge"])
        );
        assert_eq!(reaching("acme/yaml"), names(&["acme/yaml"]));
    }

    #[test]
    fn a_leading_slash_in_an_autoload_path_stays_inside_the_package() {
        let root = Path::new("/project/vendor/acme/data");

        for path in ["", ".", "./", "/", "//", "\\"] {
            assert_eq!(package_autoload_path(root, path), root, "{path:?}");
        }
        for path in ["src", "src/", "./src", "/src/", "//src", "\\src"] {
            assert_eq!(
                package_autoload_path(root, path),
                root.join("src"),
                "{path:?}"
            );
        }
        assert_eq!(
            package_autoload_path(root, "src\\Data"),
            root.join("src").join("Data")
        );
    }

    #[test]
    fn an_autoload_path_can_lead_out_of_the_package() {
        let root = Path::new("/project/vendor/acme/data");
        let vendor_name = Path::new("/project/vendor/acme");

        assert_eq!(package_autoload_path(root, "../"), vendor_name);
        assert_eq!(
            package_autoload_path(root, "/../shared/src"),
            vendor_name.join("shared").join("src")
        );
    }
}
