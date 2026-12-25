//! Workspace initialization and indexing.
//!
//! This module owns the "scan the workspace into symbol indexes" pipeline.
//! It has nothing to do with LSP dispatch (`server.rs`) or reference finding
//! (`references/`); those modules delegate here.
//!
//! - [`init`] — the three workspace-shape initializers (single Composer
//!   project, monorepo, no-Composer).
//! - [`scan`] — vendor registration, Composer-derived index (re)builds and
//!   autoload-file scanning.
//! - [`phar`] — indexing the classes inside the PHAR archives an autoload
//!   file loads.
//! - [`library_paths`] — the `[indexing] include` paths every pipeline
//!   indexes last.
//! - [`stub_paths`] — the `[stubs]` paths and the editor's stub
//!   directory, whose declarations win over every other.
//! - [`extra_roots`] — the editor's other workspace folders, indexed
//!   beside the project as library code.
//! - [`preload`] — autoload preloading and the `ensure_workspace_indexed*`
//!   pipeline.
//! - [`parse_batch`] — the parallel batch parser that pipeline and the
//!   reference search parse files with.
//! - [`batch_reads`] — keeping that parser from publishing a file as it was
//!   before it changed on disk.
//! - [`watch`] — applying `didChangeWatchedFiles` batches to the indexes.
//! - [`reconcile`] — realigning the indexes with the file filters when
//!   those change mid-session.
//! - [`reindex`] — re-scanning a batch of files that changed on disk, the
//!   step [`watch`] and [`reconcile`] share.
//! - [`dormant`] — letting go of the parse of an installed package's file
//!   once it is indexed, and parsing it again when a search reads it.

use std::path::{Path, PathBuf};

pub(crate) mod batch_reads;
mod dormant;
mod extra_roots;
mod init;
mod library_paths;
pub(crate) mod parse_batch;
mod phar;
pub(crate) mod preload;
mod reconcile;
mod reindex;
mod scan;
pub(crate) mod stub_paths;
mod watch;

/// Return the path as supplied plus its canonical spelling when the
/// filesystem exposes the same location through an alias.
pub(crate) fn path_aliases(path: &Path) -> Vec<PathBuf> {
    let mut paths = vec![path.to_path_buf()];
    if let Ok(canonical) = dunce::canonicalize(path)
        && canonical != path
    {
        paths.push(canonical);
    }
    paths
}

/// Find the vendor package root a file under the vendor directory belongs
/// to, or `None` when the file is outside every spelling in `vendor_paths`
/// or under no known package root.
///
/// Package roots are stored canonicalized while a file path can arrive in
/// either spelling (Composer's classmap keeps the raw one), so a root is
/// also matched by its position relative to the vendor directory.
pub(crate) fn vendor_package_root_for_path<'a>(
    path: &Path,
    vendor_paths: &[PathBuf],
    vendor_package_roots: &'a [(PathBuf, crate::ClassCompletionOrigin, String)],
) -> Option<&'a (PathBuf, crate::ClassCompletionOrigin, String)> {
    let relative = vendor_paths
        .iter()
        .find_map(|vendor| path.strip_prefix(vendor).ok())?;
    vendor_package_roots.iter().find(|(root, _, _)| {
        path.starts_with(root)
            || vendor_paths.iter().any(|vendor| {
                root.strip_prefix(vendor).is_ok_and(|root_relative| {
                    !root_relative.as_os_str().is_empty() && relative.starts_with(root_relative)
                })
            })
    })
}

/// Classify where a class file originates (project source, a direct vendor
/// dependency, or a transitive vendor dependency) for completion ranking.
pub(crate) fn classify_class_origin(
    path: &Path,
    vendor_paths: &[PathBuf],
    vendor_package_roots: &[(PathBuf, crate::ClassCompletionOrigin, String)],
) -> crate::ClassCompletionOrigin {
    if !vendor_paths.iter().any(|vendor| path.starts_with(vendor)) {
        return crate::ClassCompletionOrigin::Project;
    }
    vendor_package_root_for_path(path, vendor_paths, vendor_package_roots).map_or(
        crate::ClassCompletionOrigin::VendorTransitive,
        |(_, origin, _)| *origin,
    )
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn canonical_vendor_files_stay_vendor_through_an_aliased_path() {
        let dir = tempfile::tempdir().expect("tempdir");
        let canonical_vendor = dir.path().join("packages");
        let package_src = canonical_vendor.join("acme/package/src");
        std::fs::create_dir_all(&package_src).expect("create package directory");
        let aliased_vendor = dir.path().join("vendor");
        symlink(&canonical_vendor, &aliased_vendor).expect("create vendor alias");

        let vendor_paths = path_aliases(&aliased_vendor);
        let class_path = package_src.join("Service.php");
        std::fs::write(&class_path, "<?php").expect("write class file");
        let class_path = dunce::canonicalize(&class_path).expect("canonical class path");

        assert_eq!(
            classify_class_origin(&class_path, &vendor_paths, &[]),
            crate::ClassCompletionOrigin::VendorTransitive
        );
    }

    #[test]
    fn raw_vendor_files_match_a_canonical_package_root() {
        let dir = tempfile::tempdir().expect("tempdir");
        let canonical_vendor = dir.path().join("packages");
        let package_root = canonical_vendor.join("acme/package");
        std::fs::create_dir_all(package_root.join("src")).expect("create package directory");
        let aliased_vendor = dir.path().join("vendor");
        symlink(&canonical_vendor, &aliased_vendor).expect("create vendor alias");

        let vendor_paths = path_aliases(&aliased_vendor);
        let roots = vec![(
            dunce::canonicalize(&package_root).expect("canonical package root"),
            crate::ClassCompletionOrigin::VendorExplicit,
            "acme/package".to_string(),
        )];
        // The spelling Composer's classmap produces: through the alias.
        let class_path = aliased_vendor.join("acme/package/src/Service.php");

        assert_eq!(
            classify_class_origin(&class_path, &vendor_paths, &roots),
            crate::ClassCompletionOrigin::VendorExplicit
        );
    }
}
