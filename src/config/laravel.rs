//! `[laravel]` section: Laravel-specific analysis settings.

use serde::Deserialize;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct LaravelConfig {
    pub schema: LaravelSchemaConfig,
    pub migrations: LaravelMigrationsConfig,
    pub modules: LaravelModulesConfig,
    /// Show the startup notice about `barryvdh/laravel-ide-helper` when
    /// `composer.json` lists it. Defaults to enabled.
    #[serde(rename = "ide-helper-notice")]
    pub ide_helper_notice: Option<bool>,
}

impl LaravelConfig {
    pub fn ide_helper_notice(&self) -> bool {
        self.ide_helper_notice.unwrap_or(true)
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct LaravelSchemaConfig {
    /// Enable schema dump scanning. Defaults to enabled.
    pub enabled: Option<bool>,
    /// Optional files or directories to scan. Defaults to `database/schema`.
    pub paths: Vec<String>,
}

impl LaravelSchemaConfig {
    pub fn enabled(&self) -> bool {
        self.enabled.unwrap_or(true)
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct LaravelMigrationsConfig {
    /// Enable migration scanning. Defaults to enabled.
    pub enabled: Option<bool>,
    /// Optional files or directories to scan. Defaults to every direct
    /// `database/migrations/*.php` directory outside vendor.
    pub paths: Vec<String>,
}

impl LaravelMigrationsConfig {
    pub fn enabled(&self) -> bool {
        self.enabled.unwrap_or(true)
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct LaravelModulesConfig {
    /// Globs naming the directories of modules whose service providers the
    /// application registers at run time. Defaults to none.
    pub paths: Vec<String>,
}
