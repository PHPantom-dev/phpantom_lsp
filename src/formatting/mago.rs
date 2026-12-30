//! Built-in formatting through the embedded mago-formatter, including
//! loading the `[formatter]` table of a workspace `mago.toml`.

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use serde::Deserialize;

use super::Language;
use crate::atom::bytes_to_str;
use crate::util::canonical_path_for_comparison;

/// Format PHP source code using the built-in mago-formatter.
///
/// Returns the formatted source string, or an error if parsing fails.
/// The caller supplies the effective formatter settings.
pub(super) fn format_with_mago(
    content: &str,
    php_version: mago_php_version::PHPVersion,
    settings: mago_formatter::settings::FormatSettings,
) -> Result<String, String> {
    let arena = mago_allocator::LocalArena::new();
    let formatter = mago_formatter::Formatter::new(&arena, php_version, settings);

    let formatted = formatter
        .format_code(
            Cow::Borrowed(b"phpantom-fmt"),
            Cow::Owned(content.as_bytes().to_vec()),
        )
        .map_err(|e| format!("Built-in formatter failed to parse PHP: {}", e))?;

    Ok(bytes_to_str(formatted).to_string())
}

/// Format the smallest statement, class member, or import group that
/// encloses the byte range `range` using the built-in mago-formatter.
///
/// Returns `content` with that construct replaced by its formatted text,
/// or `None` when the range selects nothing mago formats (inline HTML,
/// an ignored region) or the construct is already formatted.
pub(super) fn format_range_with_mago(
    content: &str,
    range: std::ops::Range<u32>,
    php_version: mago_php_version::PHPVersion,
    settings: mago_formatter::settings::FormatSettings,
) -> Result<Option<String>, String> {
    let arena = mago_allocator::LocalArena::new();
    let formatter = mago_formatter::Formatter::new(&arena, php_version, settings);
    let file = mago_database::file::File::ephemeral(
        Cow::Borrowed(b"phpantom-fmt"),
        Cow::Owned(content.as_bytes().to_vec()),
    );

    let Some(formatted) = formatter
        .format_range(&file, range)
        .map_err(|e| format!("Built-in formatter failed to parse PHP: {}", e))?
    else {
        return Ok(None);
    };

    let (start, end) = (formatted.range.start as usize, formatted.range.end as usize);
    let new_text = bytes_to_str(formatted.new_text);
    let mut spliced = String::with_capacity(content.len() - (end - start) + new_text.len());
    spliced.push_str(&content[..start]);
    spliced.push_str(new_text);
    spliced.push_str(&content[end..]);
    Ok(Some(spliced))
}

#[derive(Deserialize)]
struct MagoToml {
    formatter: Option<MagoFormatterToml>,
}

#[derive(Deserialize)]
struct MagoFormatterToml {
    preset: Option<mago_formatter::presets::FormatterPreset>,
    #[serde(flatten)]
    settings: mago_formatter::settings::RawFormatSettings,
}

/// Load the `[formatter]` table from a workspace `mago.toml`.
///
/// `RawFormatSettings` is Mago's own deserialization type, so settings added
/// by the embedded formatter are accepted without duplicating its schema.
pub(crate) fn load_mago_format_settings(
    config_path: &Path,
) -> Result<mago_formatter::settings::FormatSettings, String> {
    let source = crate::util::read_file_to_string(config_path)
        .map_err(|e| format!("Failed to read {}: {}", config_path.display(), e))?;
    let config: MagoToml = toml::from_str(&source)
        .map_err(|e| format!("Failed to parse {}: {}", config_path.display(), e))?;

    let Some(formatter) = config.formatter else {
        return Ok(mago_formatter::settings::FormatSettings::default());
    };

    let base = formatter.preset.unwrap_or_default().settings();
    Ok(formatter.settings.merge_with(base))
}

/// The parts of a `mago.toml` that say which files Mago's formatters skip.
#[derive(Default, Deserialize)]
#[serde(default)]
struct MagoExcludesToml {
    source: MagoSourceToml,
    formatter: MagoToolToml,
    twig: MagoTwigToml,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct MagoSourceToml {
    workspace: PathBuf,
    paths: Vec<String>,
    /// Code Mago reads for its types only, which its formatters skip.
    includes: Vec<String>,
    excludes: Vec<String>,
    glob: MagoGlobToml,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct MagoToolToml {
    excludes: Vec<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct MagoTwigToml {
    formatter: MagoToolToml,
}

/// The `[source.glob]` table, with Mago's defaults.
#[derive(Deserialize)]
#[serde(default, rename_all = "kebab-case")]
struct MagoGlobToml {
    case_insensitive: bool,
    literal_separator: bool,
    backslash_escape: bool,
    empty_alternates: bool,
}

impl Default for MagoGlobToml {
    fn default() -> Self {
        Self {
            case_insensitive: false,
            literal_separator: false,
            backslash_escape: true,
            empty_alternates: false,
        }
    }
}

impl MagoGlobToml {
    fn compile<'a>(
        &self,
        patterns: impl Iterator<Item = &'a str>,
    ) -> Result<GlobSet, globset::Error> {
        let mut set = GlobSetBuilder::new();
        for pattern in patterns {
            set.add(
                GlobBuilder::new(pattern)
                    .case_insensitive(self.case_insensitive)
                    .literal_separator(self.literal_separator)
                    .backslash_escape(self.backslash_escape)
                    .empty_alternates(self.empty_alternates)
                    .build()?,
            );
        }
        set.build()
    }
}

/// The files a `mago.toml` keeps out of formatting, matched the way Mago
/// matches them: an entry with a `*` is a glob, held against both the
/// absolute path and the one relative to the workspace, and any other entry
/// is a file or a directory.
pub(crate) struct MagoExcludes {
    workspace: PathBuf,
    /// The `[source] paths`, which are walked even when a glob names them.
    sources: Vec<PathBuf>,
    paths: Vec<PathBuf>,
    globs: GlobSet,
    /// The directories whose contents a glob such as `cache/*` names. Mago
    /// does not walk into them, so everything below is excluded, also where
    /// `literal-separator` keeps the glob itself from matching that deep.
    directories: GlobSet,
}

impl MagoExcludes {
    /// Read what the `mago.toml` at `config_path` excludes from the
    /// formatting of `language`, or `None` when that is nothing.
    pub(crate) fn load(config_path: &Path, language: Language) -> Result<Option<Self>, String> {
        let source = crate::util::read_file_to_string(config_path)
            .map_err(|e| format!("Failed to read {}: {}", config_path.display(), e))?;
        let config: MagoExcludesToml = toml::from_str(&source)
            .map_err(|e| format!("Failed to parse {}: {}", config_path.display(), e))?;

        let tool = match language {
            Language::Php => config.formatter,
            Language::Twig => config.twig.formatter,
        };
        let source = config.source;
        let entries = || {
            [&source.excludes, &source.includes, &tool.excludes]
                .into_iter()
                .flatten()
        };
        if entries().next().is_none() {
            return Ok(None);
        }

        let root = config_path.parent().unwrap_or(Path::new(""));
        let workspace = canonical_path_for_comparison(&root.join(&source.workspace));
        let resolve = |path: &String| canonical_path_for_comparison(&workspace.join(path));
        let patterns: Vec<Cow<'_, str>> = entries()
            .filter(|entry| entry.contains('*'))
            .map(|entry| match entry.strip_prefix("./") {
                Some(rest) => Cow::Owned(workspace.join(rest).to_string_lossy().into_owned()),
                None => Cow::Borrowed(entry.as_str()),
            })
            .collect();
        let directories = patterns.iter().filter_map(|pattern| {
            ["/**/*", "/**", "/*"]
                .iter()
                .find_map(|suffix| pattern.strip_suffix(suffix))
                .filter(|directory| !matches!(*directory, "" | "*" | "**"))
        });
        let invalid = |e| format!("Invalid exclude in {}: {}", config_path.display(), e);

        Ok(Some(Self {
            globs: source
                .glob
                .compile(patterns.iter().map(AsRef::as_ref))
                .map_err(invalid)?,
            directories: source.glob.compile(directories).map_err(invalid)?,
            paths: entries()
                .filter(|entry| !entry.contains('*'))
                .map(resolve)
                .collect(),
            sources: source.paths.iter().map(resolve).collect(),
            workspace,
        }))
    }

    /// Whether the file at `path` is left alone.
    pub(crate) fn contains(&self, path: &Path) -> bool {
        let canonical = canonical_path_for_comparison(path);
        // A symlink can be excluded by its own name or by what it leads to.
        self.matches(&canonical) || (canonical != path && self.matches(path))
    }

    fn matches(&self, path: &Path) -> bool {
        self.paths.iter().any(|excluded| path.starts_with(excluded))
            || self.glob_matches(&self.globs, path)
            || (!self.directories.is_empty()
                && path
                    .ancestors()
                    .skip(1)
                    .take_while(|directory| {
                        directory.starts_with(&self.workspace)
                            && *directory != self.workspace
                            && !self.sources.iter().any(|source| source == directory)
                    })
                    .any(|directory| self.glob_matches(&self.directories, directory)))
    }

    fn glob_matches(&self, globs: &GlobSet, path: &Path) -> bool {
        globs.is_match(path)
            || path
                .strip_prefix(&self.workspace)
                .is_ok_and(|relative| globs.is_match(relative))
    }
}

/// Convert a project [`PhpVersion`](crate::types::PhpVersion) into the
/// mago-formatter's [`PHPVersion`](mago_php_version::PHPVersion).
pub(crate) fn to_mago_php_version(v: crate::types::PhpVersion) -> mago_php_version::PHPVersion {
    mago_php_version::PHPVersion::new(v.major as u32, v.minor as u32, 0)
}
