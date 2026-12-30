//! Formatting for Twig templates.
//!
//! What formats a project's templates is resolved the way it is for its PHP
//! files (see [`crate::formatting`]): twig-cs-fixer when the project uses
//! it, the built-in formatter otherwise. The built-in one does two things:
//!
//! - it writes every tag the way Twig's coding standards ask for
//!   ([`spacing`]);
//! - it indents the lines by the nesting of the HTML elements and the Twig
//!   blocks around them ([`layout`]), in a template that writes markup
//!   ([`writes_markup`]).
//!
//! Neither breaks a line or joins two. Mago's Twig formatter does, in the
//! tags, so a project that has set it up in its `mago.toml` gets that here
//! as well.

use std::borrow::Cow;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use mago_twig_formatter::settings::FormatSettings;
use serde::Deserialize;

use crate::Backend;
use crate::config::FormattingConfig;
use crate::formatting::{FormattingStrategy, Language, external};
use crate::template::TemplateFormatOptions;

mod layout;
mod spacing;
mod tags;
#[cfg(test)]
mod tests;

use tags::TemplateTags;

/// Run `strategy` on a Twig template and return the formatted text, or
/// `None` when formatting is disabled or nothing changed.
pub(crate) fn format_twig_content(
    strategy: &FormattingStrategy,
    content: &str,
    file_path: &Path,
    workspace_root: Option<&Path>,
    config: &FormattingConfig,
    options: &TemplateFormatOptions,
    cancelled: &AtomicBool,
) -> Result<Option<String>, String> {
    let formatted = match strategy {
        FormattingStrategy::Disabled | FormattingStrategy::Unavailable(_) => None,
        FormattingStrategy::External(tools) => Some(external::run_external_pipeline(
            tools,
            content,
            file_path,
            workspace_root,
            config,
            cancelled,
        )?),
        FormattingStrategy::BuiltIn(mago_config) => {
            let mago = match mago_config {
                Some(path) => mago_twig_formatter_table(path)?,
                None => None,
            };
            match mago {
                None => format_template(content, file_path, options, None),
                Some(mago) => {
                    let options = mago.indentation(options);
                    format_template(content, file_path, &options, Some(mago.settings()))
                }
            }
        }
    };
    Ok(formatted.filter(|formatted| formatted != content))
}

/// Format `content`, the template at `file_path`, with the built-in
/// formatter. `mago` is how the project asks Mago to write its tags.
/// `None` for a template that is not to be formatted.
fn format_template(
    content: &str,
    file_path: &Path,
    options: &TemplateFormatOptions,
    mago: Option<FormatSettings>,
) -> Option<String> {
    let mut tags = TemplateTags::read(content)?;
    let is_laid_out = writes_markup(content, file_path, &tags);

    if let Some(settings) = mago {
        // How a tag is wrapped depends on where it stands, so the lines
        // come first.
        let content = if is_laid_out {
            layout::lay_out(content, tags, options)
        } else {
            content.to_string()
        };
        return Some(spacing::format_tags(&content, settings).unwrap_or(content));
    }

    let mut content = content.to_string();
    if let Some(spaced) = spacing::respace(&content, &tags) {
        tags = TemplateTags::read(&spaced)?;
        content = spaced;
    }
    Some(if is_laid_out {
        layout::lay_out(&content, tags, options)
    } else {
        content
    })
}

/// Whether the template at `file_path` writes markup, whose indentation is
/// there for whoever reads the template. In one that writes anything else
/// (YAML, PHP, an e-mail in plain text) it is part of what comes out.
///
/// `page.html.twig` says what it writes. A template that does not is told
/// by the first thing it writes itself, if it writes anything.
fn writes_markup(content: &str, file_path: &Path, tags: &TemplateTags) -> bool {
    let name = file_path
        .file_name()
        .and_then(OsStr::to_str)
        .unwrap_or_default()
        .to_ascii_lowercase();
    let name = name.strip_suffix(".twig").unwrap_or(&name);
    match name.rsplit_once('.').map(|(_, extension)| extension) {
        Some("html" | "htm" | "xhtml" | "svg") => true,
        // These may start like markup without being indented like it.
        Some("txt" | "md" | "markdown" | "xml" | "rss" | "atom" | "xlf" | "xliff" | "xsl") => false,
        _ => tags
            .texts(content)
            .map(str::trim_start)
            .find(|text| !text.is_empty())
            .is_none_or(|text| text.starts_with('<') && !text.starts_with("<?")),
    }
}

/// The templates a `format` run works on: every `.twig` file of the project,
/// or those among and under the `path_filters`.  The same ignore rules and
/// excludes hold as for its PHP files (see
/// [`crate::analyse::discover_user_files`]), but not the source directories,
/// since no autoload rule says where a project keeps its templates.
pub(crate) fn discover_twig_templates(
    backend: &Backend,
    workspace_root: &Path,
    path_filters: &[PathBuf],
) -> Vec<PathBuf> {
    crate::analyse::discover_files(
        backend,
        workspace_root,
        path_filters,
        || vec![workspace_root.to_path_buf()],
        &[],
        crate::twig::is_twig_path,
    )
}

/// The parts of a `mago.toml` that are about formatting Twig.
#[derive(Deserialize)]
struct MagoToml {
    twig: Option<MagoTwigToml>,
}

#[derive(Deserialize)]
struct MagoTwigToml {
    formatter: Option<MagoTwigFormatterToml>,
}

/// The `[twig.formatter]` table.
#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
struct MagoTwigFormatterToml {
    tab_width: Option<usize>,
    use_tabs: Option<bool>,
    #[serde(flatten)]
    other_settings: FormatSettings,
}

impl MagoTwigFormatterToml {
    /// The settings Mago writes the tags with.
    fn settings(&self) -> FormatSettings {
        FormatSettings {
            tab_width: self.tab_width.unwrap_or(self.other_settings.tab_width),
            use_tabs: self.use_tabs.unwrap_or(self.other_settings.use_tabs),
            ..self.other_settings
        }
    }

    /// What the lines of a template are indented with: the same as the
    /// lines of a tag where the project says so, `options` otherwise.
    fn indentation<'a>(
        &self,
        options: &'a TemplateFormatOptions,
    ) -> Cow<'a, TemplateFormatOptions> {
        if self.tab_width.is_none() && self.use_tabs.is_none() {
            return Cow::Borrowed(options);
        }
        let settings = self.settings();
        Cow::Owned(
            options
                .clone()
                .indented_by(settings.tab_width, settings.use_tabs),
        )
    }
}

/// The `[twig.formatter]` table of the `mago.toml` at `config_path`, when
/// it has one.
fn mago_twig_formatter_table(config_path: &Path) -> Result<Option<MagoTwigFormatterToml>, String> {
    let source = crate::util::read_file_to_string(config_path)
        .map_err(|e| format!("Failed to read {}: {}", config_path.display(), e))?;
    let config: MagoToml = toml::from_str(&source)
        .map_err(|e| format!("Failed to parse {}: {}", config_path.display(), e))?;
    Ok(config.twig.and_then(|twig| twig.formatter))
}

impl Backend {
    /// Format one Twig template's `content` with `strategy`, unless the
    /// project excludes it; see [`format_twig_content`].
    pub(crate) fn format_twig_content(
        &self,
        strategy: &FormattingStrategy,
        file_path: &Path,
        content: &str,
        options: &TemplateFormatOptions,
        cancelled: &AtomicBool,
    ) -> Result<Option<String>, String> {
        self.warn_unavailable(strategy);
        if strategy.is_excluded(Language::Twig, file_path)? {
            return Ok(None);
        }
        let inputs = self.formatting_inputs();
        format_twig_content(
            strategy,
            content,
            file_path,
            inputs.workspace_root.as_deref(),
            &inputs.config.formatting,
            options,
            cancelled,
        )
    }
}
