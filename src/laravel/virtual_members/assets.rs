//! The files Laravel's asset helpers and Inertia's renders name: a path
//! under `public/` (`asset('css/app.css')`), a key of Laravel Mix's
//! `public/mix-manifest.json` (`mix('js/app.js')`), a Vite entry point
//! relative to the project root (`@vite('resources/js/app.js')`), and an
//! Inertia page (see `crate::inertia`).
//!
//! Every answer is read from the filesystem when it is asked for rather than
//! enumerated once and cached: none of these files is PHP, so no watched-file
//! notification says when a build adds one, and a stat per name is cheaper
//! than keeping a listing of `public/` current.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tower_lsp_server::gen_lsp_types::{Location, Position};

use crate::Backend;
use crate::document_links::normalize_path;
use crate::symbol_map::StringKeyKind;

/// The configuration file names Vite looks for in the project root.
const VITE_CONFIG_FILES: [&str; 6] = [
    "vite.config.js",
    "vite.config.ts",
    "vite.config.mjs",
    "vite.config.mts",
    "vite.config.cjs",
    "vite.config.cts",
];

/// The path under `public/` an `asset()` argument names, without the query
/// string or fragment a URL may carry, or `None` when the argument is a URL
/// of its own or names the root.
fn public_relative_path(key: &str) -> Option<&str> {
    if key.contains("://") || key.starts_with("//") {
        return None;
    }
    let path = key.split(['?', '#']).next()?.trim_start_matches('/');
    (!path.is_empty()).then_some(path)
}

/// The key `mix()` looks an argument up under: Laravel adds the leading
/// slash the manifest's keys carry.
fn mix_manifest_key(key: &str) -> std::borrow::Cow<'_, str> {
    if key.starts_with('/') {
        std::borrow::Cow::Borrowed(key)
    } else {
        std::borrow::Cow::Owned(format!("/{key}"))
    }
}

/// The entries of `public/mix-manifest.json`, keyed as Mix writes them.
pub(crate) struct MixManifest {
    path: PathBuf,
    entries: serde_json::Map<String, serde_json::Value>,
}

impl MixManifest {
    /// Read the project's manifest, if it has one that parses.
    fn read(root: &Path) -> Option<Self> {
        let path = root.join("public").join("mix-manifest.json");
        let content = crate::util::read_file_to_string(&path).ok()?;
        let entries = serde_json::from_str(&content).ok()?;
        Some(Self { path, entries })
    }

    /// The compiled file `key` maps to, relative to `public/`.
    fn compiled_path(&self, key: &str) -> Option<&str> {
        let value = self.entries.get(mix_manifest_key(key).as_ref())?.as_str()?;
        public_relative_path(value)
    }

    fn contains(&self, key: &str) -> bool {
        self.entries.contains_key(mix_manifest_key(key).as_ref())
    }
}

/// What the filesystem says about the asset keys of one diagnostic pass,
/// read once for every span in the file.
#[derive(Default)]
pub(crate) struct AssetWorld {
    root: Option<PathBuf>,
    /// `public/` exists.
    has_public: bool,
    /// The Mix manifest, unless Mix's dev server is running (`public/hot`),
    /// in which case `mix()` never reads it.
    mix: Option<MixManifest>,
    /// The project builds with Vite.
    has_vite: bool,
    inertia: Option<Arc<crate::inertia::InertiaPages>>,
}

impl AssetWorld {
    /// Whether the asset `key` of `kind` exists, or `None` when that cannot
    /// be told: the directory it would be in is missing, or it names a
    /// file only the running application puts there.
    pub(crate) fn judge(&self, kind: StringKeyKind, key: &str) -> Option<bool> {
        let root = self.root.as_deref()?;
        match kind {
            StringKeyKind::Asset => {
                if !self.has_public {
                    return None;
                }
                let path = public_relative_path(key)?;
                let public = root.join("public");
                // `public/storage` is the link `storage:link` makes to the
                // files the application stores at runtime, and any other
                // link under `public/` shares a directory the same way.
                let first = path.split('/').next().unwrap_or(path);
                if first == "storage" || public.join(first).is_symlink() {
                    return None;
                }
                Some(normalize_path(&public.join(path)).exists())
            }
            StringKeyKind::MixAsset => Some(self.mix.as_ref()?.contains(key)),
            StringKeyKind::ViteAsset => {
                if !self.has_vite || key.contains("://") {
                    return None;
                }
                let path = key.trim_start_matches('/');
                (!path.is_empty()).then(|| normalize_path(&root.join(path)).is_file())
            }
            StringKeyKind::InertiaPage => self.inertia.as_ref()?.has_page(key),
            _ => None,
        }
    }
}

/// Whether the project at `root` builds with Vite.
fn has_vite_config(root: &Path) -> bool {
    VITE_CONFIG_FILES
        .iter()
        .any(|name| root.join(name).is_file())
}

impl Backend {
    /// Whether `key` names a `kind` asset the project could hold and does
    /// not, as the unknown-asset diagnostics judge it.
    pub(crate) fn is_missing_asset_name(&self, kind: StringKeyKind, key: &str) -> bool {
        self.asset_world(|candidate| candidate == kind)
            .judge(kind, key)
            == Some(false)
    }

    /// Read what the asset keys of `kinds` are judged against.
    pub(crate) fn asset_world(&self, kinds: impl Fn(StringKeyKind) -> bool) -> AssetWorld {
        let Some(root) = self.laravel_root() else {
            return AssetWorld::default();
        };
        let public = root.join("public");
        AssetWorld {
            has_public: kinds(StringKeyKind::Asset) && public.is_dir(),
            mix: (kinds(StringKeyKind::MixAsset) && !public.join("hot").exists())
                .then(|| MixManifest::read(&root))
                .flatten(),
            has_vite: kinds(StringKeyKind::ViteAsset) && has_vite_config(&root),
            inertia: kinds(StringKeyKind::InertiaPage).then(|| self.inertia_pages()),
            root: Some(root),
        }
    }

    /// The directory an asset path of `kind` is typed relative to, for the
    /// kinds completed a directory at a time.
    pub(crate) fn asset_completion_base(&self, kind: StringKeyKind) -> Option<PathBuf> {
        let root = self.laravel_root()?;
        match kind {
            StringKeyKind::Asset => Some(root.join("public")),
            StringKeyKind::ViteAsset => Some(root),
            _ => None,
        }
    }

    /// The keys of the Mix manifest, spelled the way `typed_prefix` starts
    /// them: with the leading slash the manifest writes, or without it, the
    /// way `mix()` is usually called.
    pub(crate) fn mix_manifest_keys(&self, typed_prefix: &str) -> Vec<String> {
        let Some(root) = self.laravel_root() else {
            return Vec::new();
        };
        let Some(manifest) = MixManifest::read(&root) else {
            return Vec::new();
        };
        let keep_slash = typed_prefix.starts_with('/');
        let mut keys: Vec<String> = manifest
            .entries
            .keys()
            .map(|key| {
                if keep_slash {
                    key.clone()
                } else {
                    key.trim_start_matches('/').to_string()
                }
            })
            .collect();
        keys.sort();
        keys
    }

    /// The file an asset key of `kind` names, when it exists.
    pub(crate) fn asset_file(&self, kind: StringKeyKind, key: &str) -> Option<PathBuf> {
        let root = self.laravel_root()?;
        let file = match kind {
            StringKeyKind::Asset => {
                normalize_path(&root.join("public").join(public_relative_path(key)?))
            }
            StringKeyKind::MixAsset => {
                let manifest = MixManifest::read(&root)?;
                let compiled = manifest
                    .compiled_path(key)
                    .map(|path| normalize_path(&root.join("public").join(path)));
                match compiled {
                    Some(file) if file.is_file() => file,
                    // An entry whose build output is missing still has its
                    // line in the manifest.
                    _ => manifest.contains(key).then_some(manifest.path)?,
                }
            }
            StringKeyKind::ViteAsset => {
                if key.contains("://") {
                    return None;
                }
                normalize_path(&root.join(key.trim_start_matches('/')))
            }
            StringKeyKind::InertiaPage => self.inertia_pages().page_file(key)?,
            _ => return None,
        };
        file.is_file().then_some(file)
    }
}

/// Resolve an asset key or an Inertia page name to the file it names.
pub(crate) fn resolve_asset_definitions(
    backend: &Backend,
    kind: StringKeyKind,
    key: &str,
) -> Vec<Location> {
    backend
        .asset_file(kind, key)
        .and_then(|file| crate::util::path_to_url(&file))
        .map(|uri| vec![crate::definition::point_location(uri, Position::new(0, 0))])
        .unwrap_or_default()
}

#[cfg(test)]
#[path = "assets_tests.rs"]
mod tests;
