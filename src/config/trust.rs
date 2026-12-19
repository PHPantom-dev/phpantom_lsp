//! `[trust]` section: which workspaces may run the project's own tooling,
//! and what that tooling may start.
//!
//! Only the global config is read for this section.  A project cannot
//! vouch for itself, so `load_config_with_warnings` drops a `[trust]`
//! table found in a project's `.phpantom.toml` with a warning.

use serde::Deserialize;

/// `[trust]` section.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct TrustConfig {
    /// Treat every workspace as trusted, so PHPantom runs PHPStan,
    /// PHPCS, PHPMD, Mago and the external formatters without asking.
    ///
    /// - `None` / `false` (default) — ask the first time a workspace
    ///   the editor has not vouched for would run one of them.
    /// - `true` — never ask.
    #[serde(rename = "all-workspaces")]
    pub all_workspaces: Option<bool>,

    /// Let Mago start the extension hosts a project's `mago.toml`
    /// declares.  A host is a program of the project's choosing, run
    /// with the environment it asks for, so it can execute anything.
    ///
    /// - `None` / `true` (default) — Mago runs the project's extensions.
    /// - `false` — every Mago command PHPantom starts gets
    ///   `--no-extensions`.
    #[serde(rename = "mago-extensions")]
    pub mago_extensions: Option<bool>,
}

impl TrustConfig {
    /// Whether every workspace is trusted.
    pub fn trusts_all_workspaces(&self) -> bool {
        self.all_workspaces == Some(true)
    }

    /// Whether Mago may start the project's extension hosts.
    pub fn allows_mago_extensions(&self) -> bool {
        self.mago_extensions != Some(false)
    }
}
