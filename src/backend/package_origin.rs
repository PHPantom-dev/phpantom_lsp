//! Which package a file belongs to, and so where a symbol a completion
//! offers comes from.

use std::collections::HashSet;
use std::path::Path;

use crate::Backend;
use crate::atom::{Atom, atom};
use crate::workspace_env::{LibraryClaim, LibraryClaimant};

/// Where a class, function or constant comes from, which decides how
/// completion ranks it: the project's own code first, then the standard
/// library, then the packages the project requires, then their
/// dependencies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ClassCompletionOrigin {
    #[default]
    Project,
    CoreStub,
    VendorExplicit,
    VendorTransitive,
}

impl ClassCompletionOrigin {
    pub(crate) fn sort_tier(self) -> char {
        match self {
            Self::Project => '0',
            Self::CoreStub => '1',
            Self::VendorExplicit => '2',
            Self::VendorTransitive => '3',
        }
    }
}

impl Backend {
    pub(crate) fn completion_origin_for_uri(&self, uri: &str) -> ClassCompletionOrigin {
        self.package_info_for_uri(uri).0
    }

    /// Return the completion origin **and** the name of where the given
    /// file comes from: the Composer package (e.g. `"laravel/framework"`),
    /// or for a library file no package claims, the workspace folder or
    /// configured path holding it.
    ///
    /// Returns `(ClassCompletionOrigin::Project, None)` for project files
    /// and `(origin, Some(name))` for library files.
    pub(crate) fn package_info_for_path(
        &self,
        path: &Path,
    ) -> (ClassCompletionOrigin, Option<String>) {
        let vendor_paths = self.workspace.vendor_dir_paths.lock();
        if vendor_paths.iter().any(|vp| path.starts_with(vp)) {
            let roots = self.workspace.vendor_package_origin_roots.read();
            if let Some((_, origin, pkg_name)) =
                crate::indexing::vendor_package_root_for_path(path, &vendor_paths, &roots)
            {
                return (*origin, Some(pkg_name.clone()));
            }
            drop(roots);
            // Released first: registering a location takes
            // `library_claims` before `vendor_dir_paths`.
            drop(vendor_paths);
            return self.library_location_info(path);
        }
        drop(vendor_paths);

        let roots = self.workspace.vendor_package_origin_roots.read();

        // Path is outside vendor/.  This is usually project code, but
        // it can also be a symlinked path-repository package whose
        // canonical path resolved outside vendor/.  Check whether any
        // vendor package root matches.  If so, treat it as project code
        // only when the root is inside the workspace (a local module);
        // otherwise show the package provenance.
        for (root, origin, pkg_name) in roots.iter() {
            if path.starts_with(root) {
                let ws = self.workspace.workspace_root.read();
                if let Some(ref workspace) = *ws {
                    let canonical_ws =
                        dunce::canonicalize(workspace).unwrap_or_else(|_| workspace.clone());
                    if root.starts_with(&canonical_ws) {
                        return (ClassCompletionOrigin::Project, None);
                    }
                }
                return (*origin, Some(pkg_name.clone()));
            }
        }

        (ClassCompletionOrigin::Project, None)
    }

    /// The name of the package Composer installed the file at `uri` with,
    /// wherever its installer placed it, when one is known.
    pub(crate) fn installed_package_name(&self, uri: &str) -> Option<Atom> {
        let path = crate::util::url_to_path(&crate::util::parse_url(uri)?)?;
        let vendor_paths = self.workspace.vendor_dir_paths.lock();
        let roots = self.workspace.vendor_package_origin_roots.read();
        crate::indexing::vendor_package_root_for_path(&path, &vendor_paths, &roots)
            .or_else(|| roots.iter().find(|(root, ..)| path.starts_with(root)))
            .map(|(_, _, name)| atom(name))
    }

    /// The installed packages whose code can reach `package`, by name; see
    /// [`composer::packages_reaching`](crate::composer::packages_reaching).
    pub(crate) fn packages_reaching(&self, package: Atom) -> HashSet<Atom> {
        let projects = self.workspace.composer_projects.read();
        let links = projects.iter().flat_map(|project| &project.package_links);
        crate::composer::packages_reaching(package, links)
    }

    /// Where a library file no Composer package claims comes from: another
    /// folder of the editor's workspace, named as the folder, or an
    /// `[indexing] include` path outside the project or a stub path, named
    /// by its path.
    ///
    /// Discovery indexes what these locations declare as direct
    /// dependencies, so that is their origin here too. The innermost
    /// location holding the file names it. A file under a vendor directory
    /// that no package claims is a transitive dependency.
    fn library_location_info(&self, path: &Path) -> (ClassCompletionOrigin, Option<String>) {
        let claims = self.workspace.library_claims.lock();
        let innermost = claims
            .iter()
            .filter_map(|claim| {
                let depth = claim
                    .paths
                    .iter()
                    .filter(|spelling| path.starts_with(spelling))
                    .map(|spelling| spelling.components().count())
                    .max()?;
                Some((depth, claim))
            })
            // A folder that is also an `include` path is named as the
            // folder, whichever registered it first.
            .max_by_key(|(depth, claim)| {
                (
                    *depth,
                    matches!(claim.claimant, LibraryClaimant::ExtraRoot(_)),
                )
            })
            .map(|(_, claim)| claim);
        let name = match innermost {
            Some(LibraryClaim {
                claimant: LibraryClaimant::ExtraRoot(folder),
                ..
            }) => folder.file_name().map_or_else(
                || folder.display().to_string(),
                |name| name.to_string_lossy().into_owned(),
            ),
            Some(LibraryClaim {
                claimant: LibraryClaimant::Include | LibraryClaimant::Stubs,
                paths,
                ..
            }) => {
                // The spelling it was registered under, with the claims
                // released before the workspace root is read.
                let spelling = paths[0].clone();
                drop(claims);
                self.workspace_relative_display(&spelling)
            }
            Some(LibraryClaim {
                claimant: LibraryClaimant::Composer,
                ..
            })
            | None => return (ClassCompletionOrigin::VendorTransitive, None),
        };
        (ClassCompletionOrigin::VendorExplicit, Some(name))
    }

    /// `path` relative to the workspace root when it lies below it, or as
    /// spelled otherwise.
    fn workspace_relative_display(&self, path: &Path) -> String {
        let root = self.workspace.workspace_root.read();
        root.as_deref()
            .and_then(|root| path.strip_prefix(root).ok())
            .filter(|relative| !relative.as_os_str().is_empty())
            .unwrap_or(path)
            .display()
            .to_string()
    }

    /// [`package_info_for_path`](Self::package_info_for_path) for a file
    /// URI, with `(ClassCompletionOrigin::CoreStub, None)` for PHP's
    /// embedded stubs.
    pub(crate) fn package_info_for_uri(
        &self,
        uri: &str,
    ) -> (ClassCompletionOrigin, Option<String>) {
        if crate::stubs::is_embedded_stub_uri(uri) {
            return (ClassCompletionOrigin::CoreStub, None);
        }
        if let Some(url) = crate::util::parse_url(uri)
            && let Some(path) = crate::util::url_to_path(&url)
        {
            return self.package_info_for_path(&path);
        }
        (ClassCompletionOrigin::Project, None)
    }
}
