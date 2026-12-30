//! External formatter runners: php-cs-fixer, Laravel Pint, phpcbf,
//! blade-formatter and twig-cs-fixer.
//!
//! Every tool runs through [`crate::process::run_command_with_timeout`],
//! which never inherits the server's stdin (so a child cannot steal bytes
//! from the JSON-RPC pipe) and drains stdout/stderr while the child is
//! alive.  A tool that rewrites its argument in place (php-cs-fixer,
//! phpcbf, twig-cs-fixer) works on a sibling temp file so its config
//! discovery finds the project rules; a tool that formats stdin (Pint) is
//! told the real path with `--stdin-filename` for the same reason.  Every
//! tool runs with the workspace root as its working directory: Pint reads
//! `pint.json` from there (and, for Blade, the project's `node_modules`),
//! twig-cs-fixer its `.twig-cs-fixer.php`, and blade-formatter, given
//! stdin, looks for its `.bladeformatterrc` from there, not from the
//! directory the language server happened to be started in.

use std::ffi::OsString;
use std::io::Write;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use tempfile::NamedTempFile;

use crate::config::FormattingConfig;

use super::{DEFAULT_TIMEOUT_MS, ResolvedTool, Tool};

/// How a tool takes its input and hands back the result.
enum Invocation {
    /// Reads the content from stdin and writes the formatted result to
    /// stdout.
    Stdin,
    /// Rewrites the file it is given in place, so it runs on a sibling
    /// temp file that is read back afterwards.
    SiblingFile,
}

impl Tool {
    fn invocation(self) -> Invocation {
        match self {
            Tool::Pint | Tool::BladeFormatter => Invocation::Stdin,
            Tool::PhpCsFixer | Tool::Phpcbf | Tool::TwigCsFixer => Invocation::SiblingFile,
        }
    }

    /// The command-line arguments, given the path of the file being
    /// formatted: the real path for a stdin tool, the sibling temp file
    /// for one that rewrites in place.
    fn arguments(self, file_path: &Path) -> Vec<OsString> {
        match self {
            Tool::Pint => vec![format!("--stdin-filename={}", file_path.display()).into()],
            Tool::PhpCsFixer => vec![
                "fix".into(),
                "--using-cache=no".into(),
                "--quiet".into(),
                "--no-interaction".into(),
                file_path.into(),
            ],
            Tool::Phpcbf => {
                let mut arguments: Vec<OsString> = vec!["--no-colors".into(), "-q".into()];
                // phpcbf skips a file whose extension its configuration
                // does not list, even one named on the command line, and
                // reports success.
                if let Some(extension) = file_path.extension()
                    && extension != "php"
                {
                    let mut argument = OsString::from("--extensions=");
                    argument.push(extension);
                    arguments.push(argument);
                }
                arguments.push(file_path.into());
                arguments
            }
            Tool::BladeFormatter => vec!["--stdin".into()],
            // Not `--quiet`, which hides why a run failed.
            Tool::TwigCsFixer => vec![
                "lint".into(),
                "--fix".into(),
                "--no-cache".into(),
                "--no-interaction".into(),
                file_path.into(),
            ],
        }
    }

    /// Whether `code` is an exit code the tool uses for a successful run.
    fn succeeded(self, code: i32) -> bool {
        match self {
            Tool::Pint | Tool::BladeFormatter => code == 0,
            // php-cs-fixer exit codes (bitmask):
            //   0 = OK
            //   1 = general error / PHP version issue
            //  16 = configuration error
            //  32 = fixer configuration error
            //  64 = exception
            Tool::PhpCsFixer => code == 0,
            // phpcbf exit codes (bitmask):
            //   0 = no issues
            //   1 = auto-fixable issues found (and fixed)
            //   2 = non-fixable issues found
            //   4 = fixer conflict (file failed to fix)
            //  16 = processing error
            //  64 = requirements not met
            Tool::Phpcbf => code >= 0 && code & (16 | 64) == 0,
            // twig-cs-fixer exit codes:
            //   0 = OK
            //   1 = violations it cannot fix remain
            //   2 = the run failed
            Tool::TwigCsFixer => matches!(code, 0 | 1),
        }
    }
}

impl ResolvedTool {
    /// The tool's arguments plus the standard it was resolved with.
    fn arguments(&self, file_path: &Path) -> Vec<OsString> {
        let mut arguments = self.tool.arguments(file_path);
        if let Some(standard) = &self.standard {
            arguments.insert(0, format!("--standard={}", standard).into());
        }
        arguments
    }
}

/// Where and how long a tool runs.
struct Run<'a> {
    workspace_root: Option<&'a Path>,
    timeout: Duration,
    cancelled: &'a AtomicBool,
}

impl<'a> Run<'a> {
    fn new(
        workspace_root: Option<&'a Path>,
        config: &FormattingConfig,
        cancelled: &'a AtomicBool,
    ) -> Self {
        Self {
            workspace_root,
            timeout: Duration::from_millis(config.timeout.unwrap_or(DEFAULT_TIMEOUT_MS)),
            cancelled,
        }
    }
}

/// Run the external tool pipeline on `content` and return the result.
///
/// Each tool in the pipeline runs in sequence.  The output of one tool
/// becomes the input for the next.
///
/// `file_path` is the real path of the file on disk, used so that
/// sibling temp files land in the correct directory for tool config
/// discovery.
pub(crate) fn run_external_pipeline(
    tools: &[ResolvedTool],
    content: &str,
    file_path: &Path,
    workspace_root: Option<&Path>,
    config: &FormattingConfig,
    cancelled: &AtomicBool,
) -> Result<String, String> {
    let run = Run::new(workspace_root, config, cancelled);
    let mut current = content.to_string();
    for tool in tools {
        current = run_tool(tool, &current, file_path, &run)?;
    }
    Ok(current)
}

/// Format a Blade template through Pint's `Pint/laravel_blade` rule.
///
/// `blade_flag` passes `--blade`, which turns the rule on for the run
/// when the project's `pint.json` does not.  Pint refuses the run (exit
/// code 1, nothing written) when the Node dependencies the rule needs
/// are not installed, which surfaces as an error rather than as output.
#[cfg(feature = "laravel")]
pub(crate) fn run_pint_on_blade(
    tool: &ResolvedTool,
    content: &str,
    file_path: &Path,
    workspace_root: Option<&Path>,
    blade_flag: bool,
    config: &FormattingConfig,
    cancelled: &AtomicBool,
) -> Result<String, String> {
    let mut arguments = Tool::Pint.arguments(file_path);
    if blade_flag {
        arguments.push("--blade".into());
    }
    let run = Run::new(workspace_root, config, cancelled);
    let output = execute(tool, &arguments, Some(content), &run)?;
    reject_empty_result(tool.tool, content, output.stdout)
}

fn run_tool(
    tool: &ResolvedTool,
    content: &str,
    file_path: &Path,
    run: &Run<'_>,
) -> Result<String, String> {
    match tool.tool.invocation() {
        Invocation::Stdin => {
            let output = execute(tool, &tool.arguments(file_path), Some(content), run)?;
            reject_empty_result(tool.tool, content, output.stdout)
        }
        Invocation::SiblingFile => {
            let temp = write_sibling_temp_file(file_path, content)?;
            let result = execute(tool, &tool.arguments(temp.path()), None, run);
            // Read back before checking the outcome: phpcbf reports partial
            // fixes through a non-zero code and the file is what it wrote.
            let formatted = std::fs::read_to_string(temp.path())
                .map_err(|e| format!("Failed to read formatted output: {}", e))?;
            result.map(|_| formatted)
        }
    }
}

/// Guard against a stdin-driven tool that reports success but produced no
/// output: returning that empty string as the formatted content would
/// delete the document. A tool given empty input is allowed to return
/// empty output.
fn reject_empty_result(tool: Tool, input: &str, output: String) -> Result<String, String> {
    if output.is_empty() && !input.is_empty() {
        return Err(format!(
            "{} produced no output for non-empty input",
            tool.name()
        ));
    }
    Ok(output)
}

/// Run one tool and check its exit code.
fn execute(
    tool: &ResolvedTool,
    arguments: &[OsString],
    stdin: Option<&str>,
    run: &Run<'_>,
) -> Result<crate::process::CommandOutput, String> {
    // A relative path with a directory in it (`./tools/pint`) is relative
    // to the server's own working directory, which changing the child's
    // working directory must not move.
    let program = if tool.path.is_relative() && tool.path.components().count() > 1 {
        std::path::absolute(&tool.path).unwrap_or_else(|_| tool.path.clone())
    } else {
        tool.path.clone()
    };
    let mut command = Command::new(program);
    command.args(arguments);
    if let Some(root) = run.workspace_root {
        command.current_dir(root);
    }
    let output = crate::process::run_command_with_timeout(
        &mut command,
        run.timeout,
        run.cancelled,
        tool.tool.name(),
        stdin,
    )?;
    if tool.tool.succeeded(output.code) {
        return Ok(output);
    }
    // blade-formatter reports a template it cannot parse on stdout, and
    // twig-cs-fixer everything.
    let (stream, detail) = match output.stderr.trim() {
        "" => ("stdout", output.stdout.trim()),
        stderr => ("stderr", stderr),
    };
    Err(format!(
        "{} exited with code {} ({}: {})",
        tool.tool.name(),
        output.code,
        stream,
        detail
    ))
}

/// Write content to a temporary file in the same directory as `original`
/// so that tool config discovery (which walks up from the file) works,
/// and with the same extension so that rules a config limits to some
/// extensions apply as they do to the original.
///
/// Returns a `NamedTempFile` whose destructor automatically removes the
/// file on drop.  The caller must keep it alive until after reading back
/// the formatted content.
pub(super) fn write_sibling_temp_file(
    original: &Path,
    content: &str,
) -> Result<NamedTempFile, String> {
    let parent = original
        .parent()
        .ok_or_else(|| "Cannot determine parent directory of file".to_string())?;

    let mut temp = tempfile::Builder::new()
        .prefix("phpantom-fmt-")
        .suffix(temp_file_suffix(original))
        .tempfile_in(parent)
        .map_err(|e| format!("Failed to create temp file in {}: {}", parent.display(), e))?;

    temp.write_all(content.as_bytes())
        .map_err(|e| format!("Failed to write temp file: {}", e))?;

    temp.flush()
        .map_err(|e| format!("Failed to flush temp file: {}", e))?;

    Ok(temp)
}

/// Everything from the first dot of the file name (`.phtml`, `.php.dist`),
/// not counting the dot that starts a hidden file's name.  A name without
/// an extension gets `.php`, since phpcbf never reads a file without one.
fn temp_file_suffix(original: &Path) -> &str {
    original
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| {
            let start = name.char_indices().skip(1).find(|&(_, c)| c == '.')?.0;
            Some(&name[start..])
        })
        .filter(|suffix| !suffix.ends_with('.'))
        .unwrap_or(".php")
}
