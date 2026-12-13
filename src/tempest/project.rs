//! Whether the workspace is a Tempest project, and which files are its views.

/// Tempest discovers views by their `.view.php` suffix, independently of
/// whether its renderer is used standalone or through the full framework.
pub(crate) fn is_view(uri: &str) -> bool {
    uri.ends_with(".view.php")
}

use std::path::PathBuf;

use crate::composer;

impl crate::Backend {
    /// The Tempest application's root, where discovery and view paths
    /// start: the Tempest subproject a monorepo workspace holds, or the
    /// workspace root otherwise.
    pub(crate) fn tempest_root(&self) -> Option<PathBuf> {
        self.app_root(composer::AppFramework::Tempest)
    }

    /// Whether the project renders Tempest views; see
    /// [`Backend::is_tempest`](crate::Backend::is_tempest).
    pub(crate) fn is_tempest_project(&self) -> bool {
        self.is_tempest.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Record whether the project renders Tempest views, once the
    /// workspace's `composer.json` files have been read.
    pub(crate) fn set_is_tempest(&self, is_tempest: bool) {
        self.is_tempest
            .store(is_tempest, std::sync::atomic::Ordering::Relaxed);
    }

    /// Whether the project uses Tempest's database layer; see
    /// [`Backend::is_tempest_database`](crate::Backend::is_tempest_database).
    pub(crate) fn is_tempest_database_project(&self) -> bool {
        self.is_tempest_database
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Record whether the project uses Tempest's database layer, once the
    /// workspace's `composer.json` files have been read.
    pub(crate) fn set_is_tempest_database(&self, is_tempest_database: bool) {
        self.is_tempest_database
            .store(is_tempest_database, std::sync::atomic::Ordering::Relaxed);
    }

    /// Whether `uri` is a Tempest view.  Outside a Tempest project a
    /// `.view.php` file is ordinary PHP: other renderers use the suffix
    /// too, and their markup (an Alpine `:class` binding, say) is not PHP.
    pub(crate) fn is_tempest_view(&self, uri: &str) -> bool {
        is_view(uri) && self.is_tempest_project()
    }
}
