//! The Twig templates the installed bundles ship, under each bundle's Twig
//! namespace.
//!
//! TwigBundle registers the templates of every bundle under the bundle's
//! name without its `Bundle` suffix (`@SyliusAdmin/…`): first the
//! application's `templates/bundles/SyliusAdminBundle/`, which overrides
//! them, then the bundle's own `Resources/views/` (or `templates/` when it
//! has none).  The bundle's own directory is registered under `@!Name` as
//! well, so an override can extend the template it replaces.
//!
//! The overrides are the project's templates (see [`crate::twig`]).  The
//! bundles' are not in the workspace index, so their directories are listed
//! once and kept until the dependencies change, the way the bundles'
//! catalogues are (see `super::translations`).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use parking_lot::Mutex;

use crate::Backend;
use crate::symbol_map::{StringKeyKind, SymbolKind, SymbolMap};
use crate::twig::roots::slash_path;
use crate::twig::templates::template_declaration_spans;

/// Template files, each by its URI, with the names it is loaded by.
pub(crate) type TemplateMaps = Arc<[(String, Arc<SymbolMap>)]>;

/// The templates of the installed bundles, once listed (see
/// [`Backend::symfony_bundle_templates`]).
#[derive(Default)]
pub(crate) struct BundleTemplates {
    /// Held while they are listed, so the workers that ask at once list
    /// them once.
    cached: Mutex<Option<TemplateMaps>>,
}

/// The directory TwigBundle loads the templates of the bundle whose class
/// is at `class_file` from: `Resources/views/` under the bundle's path, or
/// else its `templates/`.  The path is the class's directory, or the
/// package root above a `src/` the class is in, where an `AbstractBundle`
/// (and any bundle laid out the modern way) keeps it.
fn bundle_template_dir(class_file: &Path) -> Option<PathBuf> {
    let dir = class_file.parent()?;
    let mut paths = vec![dir];
    if dir.file_name().is_some_and(|name| name == "src")
        && let Some(root) = dir.parent()
    {
        paths.push(root);
    }
    paths
        .into_iter()
        .flat_map(|path| [path.join("Resources/views"), path.join("templates")])
        .find(|candidate| candidate.is_dir())
}

/// The Twig namespace of the bundle whose class is at `class_file`: the
/// class's name without its `Bundle` suffix.
fn bundle_namespace(class_file: &Path) -> Option<&str> {
    class_file
        .file_stem()?
        .to_str()?
        .strip_suffix("Bundle")
        .filter(|namespace| !namespace.is_empty())
}

/// The templates the bundle whose class is at `class_file` ships, each with
/// the names it is loaded by.
fn bundle_template_maps(class_file: &Path, out: &mut Vec<(String, Arc<SymbolMap>)>) {
    let (Some(namespace), Some(dir)) = (
        bundle_namespace(class_file),
        bundle_template_dir(class_file),
    ) else {
        return;
    };
    let mut paths = Vec::new();
    super::bundles::files_under(&dir, &["twig"], &mut paths);
    for path in paths {
        let Some(name) = path.strip_prefix(&dir).ok().and_then(slash_path) else {
            continue;
        };
        let map = SymbolMap {
            spans: template_declaration_spans(vec![
                format!("@{namespace}/{name}"),
                format!("@!{namespace}/{name}"),
            ]),
            ..SymbolMap::default()
        };
        out.push((crate::util::path_to_uri(&path), Arc::new(map)));
    }
}

impl Backend {
    /// The templates the installed bundles ship, each with the names it is
    /// loaded by, sorted by URI.  Listed the first time they are asked for,
    /// and kept until the dependencies change.
    pub(crate) fn symfony_bundle_templates(&self) -> TemplateMaps {
        let mut cached = self.symfony.bundle_templates.cached.lock();
        if let Some(templates) = cached.as_ref() {
            return Arc::clone(templates);
        }
        let mut found = Vec::new();
        for class_file in self.vendor_bundle_class_files() {
            bundle_template_maps(&class_file, &mut found);
        }
        found.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        found.dedup_by(|a, b| a.0 == b.0);
        let templates: TemplateMaps = found.into();
        *cached = Some(Arc::clone(&templates));
        templates
    }

    /// Forget the installed bundles' templates, once the dependencies
    /// changed.
    pub(crate) fn forget_symfony_bundle_templates(&self) {
        *self.symfony.bundle_templates.cached.lock() = None;
    }

    /// Visit every name an installed bundle's template is loaded by, but
    /// the ones the project's `templates/bundles/` overrides: Twig loads
    /// the override by that name instead.
    pub(super) fn visit_bundle_templates(
        &self,
        mut visit: impl FnMut(&str, &SymbolMap, u32, u32, &str),
    ) {
        let templates = self.symfony_bundle_templates();
        if templates.is_empty() {
            return;
        }
        let overridden = self.twig_bundle_overrides();
        for (uri, map) in templates.iter() {
            for span in &map.spans {
                if let SymbolKind::StringKey {
                    kind: StringKeyKind::TwigTemplate,
                    key,
                    ..
                } = &span.kind
                    && overridden
                        .binary_search_by(|name| name.as_str().cmp(key))
                        .is_err()
                {
                    visit(uri, map, span.start, span.end, key);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bundle_is_named_without_its_suffix() {
        assert_eq!(
            bundle_namespace(Path::new("/v/acme/src/AcmeShopBundle.php")),
            Some("AcmeShop")
        );
        assert_eq!(bundle_namespace(Path::new("/v/acme/src/Bundle.php")), None);
    }

    #[test]
    fn views_win_over_templates_and_src_looks_above() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let class_file = root.join("src/AcmeBundle.php");
        std::fs::create_dir_all(root.join("src")).unwrap();
        assert_eq!(bundle_template_dir(&class_file), None);

        std::fs::create_dir_all(root.join("templates")).unwrap();
        assert_eq!(
            bundle_template_dir(&class_file),
            Some(root.join("templates"))
        );

        std::fs::create_dir_all(root.join("src/Resources/views")).unwrap();
        assert_eq!(
            bundle_template_dir(&class_file),
            Some(root.join("src/Resources/views"))
        );
    }
}
