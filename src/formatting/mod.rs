//! Built-in formatting with external tool override.
//!
//! PHPantom ships a built-in PHP formatter (mago-formatter) that works
//! out of the box.  Projects that depend on Laravel Pint, php-cs-fixer,
//! or PHP_CodeSniffer in their `composer.json` `require-dev`
//! automatically use those tools instead.  Users can also override tool
//! paths or disable formatting entirely via `.phpantom.toml`.
//!
//! ## Resolution strategy
//!
//! 1. **Explicit config wins.**  If the user sets a tool path in
//!    `.phpantom.toml`, use that tool.  If they set it to `""`, that
//!    tool is disabled.  `enabled = false` turns formatting off
//!    altogether, overriding every tool setting.
//! 2. **Composer `require-dev` wins over built-in.**  If
//!    `composer.json` lists `laravel/pint` or `friendsofphp/php-cs-fixer`
//!    in `require-dev`, resolve the binary via Composer's bin-dir and
//!    run it as a subprocess.  `squizlabs/php_codesniffer` does the same,
//!    or, if the project pulls it in only transitively (e.g. through
//!    `slevomat/coding-standard`), a `phpcs.xml`/`.phpcs.xml` config file
//!    at the workspace root certifies phpcbf just as well — except on a
//!    project whose `mago.toml` has a `[formatter]` table, which lints
//!    with PHPCS and formats with Mago.  A `.php-cs-fixer.php` or
//!    `.php-cs-fixer.dist.php` at the root certifies php-cs-fixer.  The
//!    binary comes from the bin-dir, else from `PATH`.  A certified tool
//!    that is installed nowhere formats nothing (unless `mago.toml` has a
//!    `[formatter]` table), since the built-in formatter would impose a
//!    style the project does not use.
//! 3. **Otherwise, use mago-formatter.**  No subprocess, no temp files,
//!    no external dependencies.  Uses PER-CS 2.0 defaults or if present `mago.toml`.
//!
//! ## Configuration (`.phpantom.toml`)
//!
//! ```toml
//! [formatting]
//! # Turn formatting off altogether, built-in formatter included.
//! # enabled = false
//!
//! # Explicit path: always use this tool, skip require-dev detection.
//! # pint = "/usr/local/bin/pint"
//! # php-cs-fixer = "/usr/local/bin/php-cs-fixer"
//!
//! # Empty string: disable this tool entirely.
//! # pint = ""
//! # php-cs-fixer = ""
//!
//! # Omitted (default): check require-dev, then fall back to
//! # mago-formatter.
//!
//! # Timeout applies to external tools only.
//! # timeout = 10000
//! ```
//!
//! ## Config file discovery
//!
//! External tools discover their project config by walking up from
//! the file being formatted.  File-based tools (php-cs-fixer, phpcbf)
//! run on a sibling temp file in the same directory as the original so
//! that config walkers (`.php-cs-fixer.php`, `.phpcs.xml`, etc.) find
//! the project rules.  Pint uses `--stdin-filename` to achieve the
//! same config discovery without temp files, and reads `pint.json`
//! from its working directory, so every tool runs with the workspace
//! root as its working directory.
//!
//! ## Blade templates
//!
//! A `.blade.php` file is resolved separately, see [`blade`]: Pint when
//! the project has its Blade rule on, blade-formatter when the project
//! uses it, the built-in reindenter otherwise.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use tower_lsp_server::gen_lsp_types::{Position, Range, TextEdit};

use crate::Backend;
use crate::composer::{self, ComposerPackage};
use crate::config::FormattingConfig;

pub(crate) mod external;
pub(crate) mod mago;
#[cfg(feature = "laravel")]
pub(crate) mod pint;
mod range;
#[cfg(test)]
pub(crate) mod tests;

pub(crate) use range::compute_range_edits;

const DEFAULT_TIMEOUT_MS: u64 = 10_000;

// ── Tool resolution ─────────────────────────────────────────────────

/// An external formatter PHPantom knows how to detect and drive.
///
/// Everything tool-specific hangs off this enum: the `.phpantom.toml`
/// key, the project metadata that certifies it, the binary name, and how
/// it is invoked.  Adding a formatter means adding a variant and filling
/// in each method; the resolution and execution code never lists tools
/// by name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Pint,
    PhpCsFixer,
    Phpcbf,
    /// shufo/blade-formatter, which formats Blade templates only and so
    /// is never part of the PHP pipeline ([`Tool::ALL`]); see [`blade`].
    BladeFormatter,
}

impl Tool {
    /// Every PHP formatter, in the order a pipeline runs them.
    pub const ALL: [Tool; 3] = [Tool::Pint, Tool::PhpCsFixer, Tool::Phpcbf];

    /// The binary's name, which is also the name used in logs.
    pub fn name(self) -> &'static str {
        match self {
            Tool::Pint => "pint",
            Tool::PhpCsFixer => "php-cs-fixer",
            Tool::Phpcbf => "phpcbf",
            Tool::BladeFormatter => "blade-formatter",
        }
    }

    /// The tool's `.phpantom.toml` entry: `None` when unset, `Some("")`
    /// when disabled, otherwise the command to run.
    pub fn configured(self, config: &FormattingConfig) -> Option<&str> {
        match self {
            Tool::Pint => config.pint.as_deref(),
            Tool::PhpCsFixer => config.php_cs_fixer.as_deref(),
            Tool::Phpcbf => config.phpcbf.as_deref(),
            Tool::BladeFormatter => config.blade_formatter.as_deref(),
        }
    }

    /// Whether the project's own metadata says it formats with this tool.
    pub(crate) fn detected(
        self,
        workspace_root: Option<&Path>,
        phpcs_standard: Option<&str>,
        composer_json: Option<&ComposerPackage>,
    ) -> bool {
        match self {
            // The same evidence that runs PHPCS diagnostics (including a
            // configured `[phpcs]` standard), so the linter
            // and its fixer never disagree about whether a project uses
            // PHP_CodeSniffer.
            //
            // Unless the project also says what it formats with.
            // PHP_CodeSniffer is a linter that happens to ship a fixer, so
            // its ruleset is evidence of linting first; a `[formatter]`
            // table in `mago.toml` is evidence of nothing else.  A project
            // carrying both lints with PHPCS and formats with Mago.
            Tool::Phpcbf => {
                (phpcs_standard.is_some()
                    || crate::phpcs::project_uses_phpcs(workspace_root, composer_json))
                    && !workspace_root.is_some_and(crate::mago::formats_with_mago)
            }
            Tool::Pint => composer_json
                .is_some_and(|package| composer::has_require_dev(package, "laravel/pint")),
            Tool::PhpCsFixer => {
                composer_json.is_some_and(|package| {
                    composer::has_require_dev(package, "friendsofphp/php-cs-fixer")
                }) || workspace_root.is_some_and(has_php_cs_fixer_config)
            }
            Tool::BladeFormatter => {
                workspace_root.is_some_and(crate::blade::formatting::uses_blade_formatter)
            }
        }
    }
}

/// A resolved formatting tool ready to invoke.
#[derive(Debug, Clone)]
pub struct ResolvedTool {
    pub tool: Tool,
    /// Absolute or relative path to the binary.
    pub path: PathBuf,
    /// The coding standard phpcbf fixes against: the `[phpcs]` standard,
    /// so the fixer applies the rules the linter reports.  Always `None`
    /// for the other tools.
    pub standard: Option<String>,
}

/// The resolved formatting strategy: external tools, built-in
/// formatter, or disabled.
#[derive(Debug)]
pub enum FormattingStrategy {
    /// Run one or more external tools in sequence.
    External(Vec<ResolvedTool>),
    /// Use the built-in mago-formatter with optional `mago.toml`
    BuiltIn(Option<PathBuf>),
    /// Formatting is explicitly disabled.
    Disabled,
    /// The project formats with this tool, but its binary is in neither
    /// the Composer bin-dir nor `PATH`.  Nothing is formatted: the
    /// built-in formatter would rewrite files in a style the project does
    /// not use.
    Unavailable(Tool),
}

/// The config files php-cs-fixer reads from the project root.
const PHP_CS_FIXER_CONFIGS: [&str; 2] = [".php-cs-fixer.php", ".php-cs-fixer.dist.php"];

fn has_php_cs_fixer_config(root: &Path) -> bool {
    PHP_CS_FIXER_CONFIGS
        .iter()
        .any(|name| root.join(name).is_file())
}

/// Resolve the formatting strategy from config, Composer metadata, and
/// the workspace root.
///
/// Resolution rules:
/// - If `config.is_disabled()` (`enabled = false`) → `Disabled`.
/// - If any tool has an explicit non-empty path in config →
///   `External` with those tools.
/// - Otherwise every tool the project's metadata selects (see
///   [`Tool::detected`]) whose binary is in the Composer bin-dir or on
///   `PATH` → `External`.
/// - If the project selects tools but none of them is installed, and
///   `mago.toml` has no `[formatter]` table → `Unavailable`.
/// - Otherwise (including when every tool is set to `""`) → `BuiltIn`.
///
/// `phpcs_standard` is the `[phpcs]` standard, handed on to phpcbf.
pub fn resolve_strategy(
    workspace_root: Option<&Path>,
    config: &FormattingConfig,
    phpcs_standard: Option<&str>,
    composer_json: Option<&ComposerPackage>,
    bin_dir: Option<&str>,
) -> FormattingStrategy {
    resolve_strategy_with(
        workspace_root,
        config,
        phpcs_standard,
        composer_json,
        bin_dir,
        &|name| crate::process::which(name).ok(),
    )
}

/// [`resolve_strategy`] with the `PATH` lookup supplied, so tests do not
/// depend on what the machine running them has installed.
fn resolve_strategy_with(
    workspace_root: Option<&Path>,
    config: &FormattingConfig,
    phpcs_standard: Option<&str>,
    composer_json: Option<&ComposerPackage>,
    bin_dir: Option<&str>,
    find_on_path: &dyn Fn(&str) -> Option<PathBuf>,
) -> FormattingStrategy {
    if config.is_disabled() {
        return FormattingStrategy::Disabled;
    }

    let resolved = |tool: Tool, path: PathBuf| ResolvedTool {
        tool,
        path,
        standard: phpcs_standard
            .filter(|_| tool == Tool::Phpcbf)
            .map(str::to_string),
    };

    // Explicit config wins, and skips detection entirely.
    let explicit: Vec<ResolvedTool> = Tool::ALL
        .into_iter()
        .filter_map(|tool| {
            let command = tool.configured(config)?;
            (!command.is_empty()).then(|| resolved(tool, PathBuf::from(command)))
        })
        .collect();
    if !explicit.is_empty() {
        return FormattingStrategy::External(explicit);
    }

    // A tool set to `""` is disabled even when the project would select it.
    let bin = bin_dir.unwrap_or("vendor/bin");
    let detected: Vec<Tool> = Tool::ALL
        .into_iter()
        .filter(|tool| tool.configured(config) != Some(""))
        .filter(|tool| tool.detected(workspace_root, phpcs_standard, composer_json))
        .collect();
    let installed: Vec<ResolvedTool> = detected
        .iter()
        .filter_map(|&tool| {
            let path = resolve_from_bin_dir(tool, workspace_root, bin)
                .or_else(|| find_on_path(tool.name()))?;
            Some(resolved(tool, path))
        })
        .collect();
    if !installed.is_empty() {
        return FormattingStrategy::External(installed);
    }
    // A `[formatter]` table in `mago.toml` says just as plainly how the
    // project formats, and the built-in formatter honours it.
    if let Some(&tool) = detected.first()
        && !workspace_root.is_some_and(crate::mago::formats_with_mago)
    {
        return FormattingStrategy::Unavailable(tool);
    }

    let config_path = workspace_root
        .filter(|root| crate::mago::has_mago_config(root))
        .map(|root| root.join("mago.toml"));
    FormattingStrategy::BuiltIn(config_path)
}

/// Resolve a tool binary from the Composer bin directory.
fn resolve_from_bin_dir(
    tool: Tool,
    workspace_root: Option<&Path>,
    bin_dir: &str,
) -> Option<PathBuf> {
    let candidate = workspace_root?.join(bin_dir).join(tool.name());
    candidate.is_file().then_some(candidate)
}

/// The workspace-level inputs every formatting entry point reads off the
/// `Backend`.
pub(super) struct FormattingInputs {
    pub(super) config: crate::config::Config,
    pub(super) workspace_root: Option<PathBuf>,
}

impl FormattingInputs {
    /// The root `composer.json` and the bin directory it declares.
    ///
    /// Reads from disk, so only the strategy resolvers call it (once per
    /// request, or once per run), never the per-file formatting path.
    pub(super) fn composer(&self) -> (Option<ComposerPackage>, Option<String>) {
        let composer_json = self
            .workspace_root
            .as_deref()
            .and_then(composer::read_composer_package);
        let bin_dir = composer_json.as_ref().map(composer::get_bin_dir);
        (composer_json, bin_dir)
    }
}

impl Backend {
    pub(super) fn formatting_inputs(&self) -> FormattingInputs {
        FormattingInputs {
            config: self.config(),
            workspace_root: self.workspace.workspace_root.read().clone(),
        }
    }

    /// Resolve the workspace's formatting strategy from `.phpantom.toml`,
    /// the root `composer.json`, and the workspace root.
    ///
    /// Reads `composer.json` from disk, so call it once per request (or
    /// once per run), not per file.
    ///
    /// A strategy that runs an external tool in a workspace that is not
    /// trusted resolves to `Disabled` rather than the built-in formatter,
    /// which would rewrite the file in a style the project does not use.
    pub(crate) fn resolve_formatting_strategy(&self) -> FormattingStrategy {
        let inputs = self.formatting_inputs();
        let (composer_json, bin_dir) = inputs.composer();
        let strategy = resolve_strategy(
            inputs.workspace_root.as_deref(),
            &inputs.config.formatting,
            inputs.config.phpcs.standard.as_deref(),
            composer_json.as_ref(),
            bin_dir.as_deref(),
        );
        match strategy {
            FormattingStrategy::External(_) if !self.may_run_project_tools() => {
                FormattingStrategy::Disabled
            }
            strategy => strategy,
        }
    }

    /// Format one file's `content` with `strategy`.
    ///
    /// `file_path` is the file's real location, which external tools use
    /// to discover their project config.  Returns the formatted text, or
    /// `None` when formatting is disabled or the content is already
    /// formatted.  `cancelled` aborts a running external tool when set.
    pub(crate) fn format_content(
        &self,
        strategy: &FormattingStrategy,
        file_path: &Path,
        content: &str,
        cancelled: &AtomicBool,
    ) -> Result<Option<String>, String> {
        if let FormattingStrategy::Unavailable(tool) = strategy {
            self.log_detached(
                tower_lsp_server::gen_lsp_types::MessageType::Warning,
                format!(
                    "Not formatting: this project formats with {0}, but {0} is not installed \
                     (looked in the Composer bin-dir and on PATH)",
                    tool.name()
                ),
            );
        }
        let inputs = self.formatting_inputs();
        format_content(
            strategy,
            content,
            file_path,
            inputs.workspace_root.as_deref(),
            &inputs.config.formatting,
            self.php_version(),
            cancelled,
        )
    }

    /// Format the part of `content` that `range` selects with `strategy`
    /// and return the whole text with that part formatted, or `None` when
    /// formatting is disabled or nothing changed.
    ///
    /// The built-in formatter formats only the smallest construct
    /// enclosing the range, so changes elsewhere in the file (an import
    /// sorted, a distant method reindented) never come along.  External
    /// tools only format whole files, so they format the whole document.
    /// Either way the caller still narrows the result to the selected
    /// lines with [`compute_range_edits`], since the enclosing construct
    /// can be larger than the selection.
    pub(crate) fn format_range_content(
        &self,
        strategy: &FormattingStrategy,
        file_path: &Path,
        content: &str,
        range: Range,
        cancelled: &AtomicBool,
    ) -> Result<Option<String>, String> {
        let FormattingStrategy::BuiltIn(config_path) = strategy else {
            return self.format_content(strategy, file_path, content, cancelled);
        };
        let start = crate::text_position::position_to_offset(content, range.start);
        let end = crate::text_position::position_to_offset(content, range.end);
        let formatted = mago::format_range_with_mago(
            content,
            start..end,
            mago::to_mago_php_version(self.php_version()),
            builtin_settings(config_path.as_deref())?,
        )?;
        Ok(formatted.filter(|formatted| formatted != content))
    }
}

// ── Execution ───────────────────────────────────────────────────────

/// Run `strategy` on `content` and return the formatted text, or `None`
/// when formatting is disabled or nothing changed.
///
/// External tools run with `workspace_root` as their working directory,
/// which is where Pint looks for `pint.json`.
pub fn format_content(
    strategy: &FormattingStrategy,
    content: &str,
    file_path: &Path,
    workspace_root: Option<&Path>,
    config: &FormattingConfig,
    php_version: crate::types::PhpVersion,
    cancelled: &AtomicBool,
) -> Result<Option<String>, String> {
    let formatted = match strategy {
        FormattingStrategy::Disabled | FormattingStrategy::Unavailable(_) => return Ok(None),
        FormattingStrategy::External(tools) => external::run_external_pipeline(
            tools,
            content,
            file_path,
            workspace_root,
            config,
            cancelled,
        )?,
        FormattingStrategy::BuiltIn(config_path) => mago::format_with_mago(
            content,
            mago::to_mago_php_version(php_version),
            builtin_settings(config_path.as_deref())?,
        )?,
    };
    Ok((formatted != content).then_some(formatted))
}

/// The built-in formatter's settings: the `[formatter]` table of
/// `mago.toml` when the workspace has one, PER-CS defaults otherwise.
fn builtin_settings(
    config_path: Option<&Path>,
) -> Result<mago_formatter::settings::FormatSettings, String> {
    match config_path {
        Some(config_path) => mago::load_mago_format_settings(config_path),
        None => Ok(mago_formatter::settings::FormatSettings::default()),
    }
}

/// Run `strategy` on `content` and return the `TextEdit`s that turn it
/// into the formatted text, or `None` when there is nothing to change.
pub fn execute_strategy(
    strategy: &FormattingStrategy,
    content: &str,
    file_path: &Path,
    workspace_root: Option<&Path>,
    config: &FormattingConfig,
    php_version: crate::types::PhpVersion,
    cancelled: &AtomicBool,
) -> Result<Option<Vec<TextEdit>>, String> {
    let formatted = format_content(
        strategy,
        content,
        file_path,
        workspace_root,
        config,
        php_version,
        cancelled,
    )?;
    Ok(formatted.map(|formatted| compute_edits(content, &formatted)))
}

/// Compute the `TextEdit`s needed to transform `original` into `formatted`.
///
/// Returns a single `TextEdit` that replaces the entire document.  Only
/// returns edits if the content actually changed.
pub(crate) fn compute_edits(original: &str, formatted: &str) -> Vec<TextEdit> {
    if original == formatted {
        return Vec::new();
    }

    vec![TextEdit {
        range: Range {
            start: Position {
                line: 0,
                character: 0,
            },
            end: crate::text_position::offset_to_position(original, original.len()),
        },
        new_text: formatted.to_string(),
    }]
}
