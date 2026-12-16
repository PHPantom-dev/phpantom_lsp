//! Document Link (`textDocument/documentLink`) support.
//!
//! Provides clickable links for `require` / `require_once` / `include` /
//! `include_once` paths that resolve to existing files on disk, and for the
//! arguments of Laravel's path helpers (`base_path('routes/web.php')`), and
//! for the paths Yii aliases name (`'@runtime/logs'`).

use std::path::{Path, PathBuf};

use mago_allocator::LocalArena;
use mago_span::HasSpan;
use mago_syntax::cst::*;
use tower_lsp_server::gen_lsp_types::{DocumentLink, Location, Position, Range};

use crate::Backend;
use crate::atom::{bytes_to_str, literal_bytes_to_str};
use crate::text_position::LineIndex;

/// A resolved include/require path with its source range in the document.
struct IncludeLink {
    /// Byte offset of the start of the linkable range (the entire
    /// include/require value expression).
    start_offset: usize,
    /// Byte offset of the end of the linkable range.
    end_offset: usize,
    /// The resolved absolute file path on disk.
    resolved_path: PathBuf,
}

impl Backend {
    /// Handle a `textDocument/documentLink` request.
    ///
    /// Parses the file and walks the AST for include/require expressions.
    pub fn handle_document_link(&self, uri: &str, content: &str) -> Option<Vec<DocumentLink>> {
        let file_path = crate::util::uri_to_path(uri);
        let file_dir = file_path.as_deref().and_then(|p| p.parent());

        let arena = LocalArena::new();
        let file_id = mago_database::file::FileId::new(b"input.php");
        let program = mago_syntax::parser::parse_file_content(&arena, file_id, content.as_bytes());

        let mut links: Vec<DocumentLink> = Vec::new();
        // Built on the first link, so a file without any pays no line scan.
        let mut line_index: Option<LineIndex> = None;
        let mut range = |start: usize, end: usize| {
            let index = line_index.get_or_insert_with(|| LineIndex::new(content));
            Range {
                start: index.position(start),
                end: index.position(end),
            }
        };

        if let Some(dir) = file_dir {
            let mut include_links = Vec::new();
            mago_syntax::walker::Walker::walk_program(
                &IncludeFinder { file_dir: dir },
                program,
                &mut include_links,
            );
            for il in include_links {
                if let Some(target_url) = crate::util::path_to_url(&il.resolved_path) {
                    links.push(DocumentLink {
                        range: range(il.start_offset, il.end_offset),
                        target: Some(target_url),
                        tooltip: Some(il.resolved_path.display().to_string()),
                        data: None,
                    });
                }
            }
        }

        for (start, end, target) in
            crate::laravel::collect_path_helper_links(self, content, program)
        {
            if let Some(target_url) = crate::util::path_to_url(&target) {
                links.push(DocumentLink {
                    range: range(start, end),
                    target: Some(target_url),
                    tooltip: Some(target.display().to_string()),
                    data: None,
                });
            }
        }

        for (start, end, target) in self.yii_alias_links(uri, content) {
            if let Some(target_url) = crate::util::path_to_url(&target) {
                links.push(DocumentLink {
                    range: range(start, end),
                    target: Some(target_url),
                    tooltip: Some(target.display().to_string()),
                    data: None,
                });
            }
        }

        if links.is_empty() { None } else { Some(links) }
    }

    /// Go-to-definition on a path a document link covers: the file it
    /// names.  Not every client follows document links, and the ones that
    /// do not leave the path a dead end otherwise.  A link to a directory
    /// has no location a client can open, so it gives none.
    pub(crate) fn document_link_definition(
        &self,
        uri: &str,
        content: &str,
        position: Position,
    ) -> Option<Location> {
        let in_range = |range: &Range| {
            (range.start.line, range.start.character) <= (position.line, position.character)
                && (position.line, position.character) <= (range.end.line, range.end.character)
        };
        let target = self
            .handle_document_link(uri, content)?
            .into_iter()
            .find(|link| in_range(&link.range))?
            .target?;
        crate::util::uri_to_path(target.as_str())
            .is_some_and(|path| path.is_file())
            .then(|| Location {
                uri: target,
                range: Range::default(),
            })
    }
}

// ─── AST walking for include/require ────────────────────────────────────────

/// Finds every include/require construct, wherever it is written: a
/// statement, a returned array (`'db' => require __DIR__ . '/db.php'`), or
/// a call's argument (`array_merge(require …, require …)`).
struct IncludeFinder<'a> {
    file_dir: &'a Path,
}

impl<'ast, 'arena> mago_syntax::walker::Walker<'ast, 'arena, Vec<IncludeLink>>
    for IncludeFinder<'_>
{
    crate::ast_walk::iterative_binary_walk!(Vec<IncludeLink>);

    fn walk_in_construct(&self, construct: &'ast Construct<'arena>, links: &mut Vec<IncludeLink>) {
        let value = match construct {
            Construct::Include(c) => c.value,
            Construct::IncludeOnce(c) => c.value,
            Construct::Require(c) => c.value,
            Construct::RequireOnce(c) => c.value,
            _ => return,
        };
        try_resolve_include(value, self.file_dir, links);
    }
}

/// Try to resolve an include/require expression value to a file path.
///
/// Supports:
/// - String literals: `'path/to/file.php'`, whole or concatenated
/// - `__DIR__ . '/relative.php'`
/// - `dirname(__DIR__) . '/relative.php'`
/// - `dirname(__FILE__) . '/relative.php'`
/// - `dirname(__DIR__, 2) . '/relative.php'` (nested dirname)
fn try_resolve_include(expr: &Expression<'_>, file_dir: &Path, links: &mut Vec<IncludeLink>) {
    let span = expr.span();
    let start = span.start.offset as usize;
    let end = span.end.offset as usize;

    if let Some(path_str) = try_evaluate_path_expr(expr, file_dir) {
        let resolved = normalize_and_resolve(file_dir, &path_str);
        if resolved.exists() {
            links.push(IncludeLink {
                start_offset: start,
                end_offset: end,
                resolved_path: resolved,
            });
        }
    }
}

/// Try to statically evaluate an expression to the path it names, a
/// relative one being relative to `file_dir`.
///
/// Returns `None` for dynamic expressions that cannot be resolved.
pub(crate) fn try_evaluate_path_expr(expr: &Expression<'_>, file_dir: &Path) -> Option<String> {
    resolve_path_text(path_expr_text(expr, file_dir)?, file_dir)
}

/// The path `text` names in a file in `file_dir`, or `None` when it is
/// empty.
pub(crate) fn resolve_path_text(text: String, file_dir: &Path) -> Option<String> {
    if text.is_empty() {
        return None;
    }
    // A leading `/` is not absolute to `Path` on Windows, and joining it
    // there would add a drive.
    if text.starts_with('/') || Path::new(&text).is_absolute() {
        return Some(text);
    }
    Some(file_dir.join(text).to_string_lossy().into_owned())
}

/// The string a path expression evaluates to, exactly as PHP builds it.
///
/// A relative result is left relative, for callers that give one a meaning
/// of its own, such as an alias or a view name.  Returns `None` for dynamic
/// expressions.
pub(crate) fn path_expr_text(expr: &Expression<'_>, file_dir: &Path) -> Option<String> {
    match expr {
        Expression::Literal(literal::Literal::String(s)) => {
            // Prefer the parsed value, fall back to raw (which includes quotes).
            let value = match s.value {
                Some(v) => literal_bytes_to_str(v)?,
                None => strip_quotes(bytes_to_str(s.raw)),
            };
            Some(value.to_string())
        }
        Expression::MagicConstant(magic_constant::MagicConstant::Directory(_)) => {
            Some(file_dir.to_string_lossy().into_owned())
        }
        // `__FILE__` is only of use as the argument of `dirname()`, which
        // handles it itself.
        Expression::MagicConstant(magic_constant::MagicConstant::File(_)) => None,
        Expression::Binary(binary) if binary.operator.is_concatenation() => {
            let mut text = path_expr_text(binary.lhs, file_dir)?;
            text.push_str(&path_expr_text(binary.rhs, file_dir)?);
            Some(text)
        }
        Expression::Call(call::Call::Function(func_call)) => {
            try_evaluate_dirname_call(func_call, file_dir)
        }
        Expression::Parenthesized(p) => path_expr_text(p.expression, file_dir),
        _ => None,
    }
}

/// Try to evaluate a `dirname(...)` function call.
///
/// Supports:
/// - `dirname(__DIR__)` → parent of file_dir
/// - `dirname(__FILE__)` → file_dir (dirname of the file)
/// - `dirname(__DIR__, 2)` → grandparent of file_dir
/// - `dirname(dirname(__DIR__))` → grandparent via nesting
fn try_evaluate_dirname_call(call: &call::FunctionCall<'_>, file_dir: &Path) -> Option<String> {
    // Check that the function name is `dirname`.
    match call.function {
        Expression::Identifier(ident) => {
            let name = bytes_to_str(ident.value()).trim_start_matches('\\');
            if !name.eq_ignore_ascii_case("dirname") {
                return None;
            }
        }
        _ => return None,
    };

    let args: Vec<_> = call.argument_list.arguments.iter().collect();
    if args.is_empty() {
        return None;
    }

    // First argument: the path expression.
    // Special-case __FILE__: dirname(__FILE__) == __DIR__ == file_dir,
    // but path_expr_text returns None for __FILE__ on its own.
    let first_arg = args[0].value();
    let is_file_magic = matches!(
        first_arg,
        Expression::MagicConstant(magic_constant::MagicConstant::File(_))
    );
    let path_value = if is_file_magic {
        // __FILE__ is /path/to/dir/file.php, so we fabricate a child
        // path under file_dir so that dirname() strips it back to file_dir.
        file_dir.join("__file__").to_string_lossy().to_string()
    } else {
        path_expr_text(first_arg, file_dir)?
    };

    // Second argument (optional): levels to go up (default 1).
    let levels = if args.len() >= 2 {
        match args[1].value() {
            Expression::Literal(literal::Literal::Integer(int_lit)) => {
                int_lit.value.unwrap_or(1) as usize
            }
            _ => 1,
        }
    } else {
        1
    };

    let mut result = PathBuf::from(&path_value);
    for _ in 0..levels {
        match parent_directory(&result, file_dir) {
            Some(parent) => result = parent,
            None => break,
        }
    }

    Some(result.to_string_lossy().into_owned())
}

/// What one level of `dirname()` makes of `path`, or `None` when it stays
/// as it is.
fn parent_directory(path: &Path, file_dir: &Path) -> Option<PathBuf> {
    // A caller that does not know the file's directory passes `.` for it,
    // and the directory above that is `..`, where PHP's `dirname('.')` is
    // `.` again.
    if file_dir.is_relative() {
        if path.as_os_str() == "." {
            return Some(PathBuf::from(".."));
        }
        if path.components().next().is_some()
            && path
                .components()
                .all(|component| component == std::path::Component::ParentDir)
        {
            return Some(path.join(".."));
        }
    }
    let parent = path.parent()?;
    if !parent.as_os_str().is_empty() {
        return Some(parent.to_path_buf());
    }
    (path.as_os_str() != ".").then(|| PathBuf::from("."))
}

fn normalize_and_resolve(file_dir: &Path, path_str: &str) -> PathBuf {
    let path = PathBuf::from(path_str);
    if path.is_absolute() {
        // Canonicalize to resolve `..` and `.` components.
        // If canonicalize fails (path doesn't exist yet), use
        // a manual normalization.
        dunce::canonicalize(&path).unwrap_or_else(|_| normalize_path(&path))
    } else {
        let abs = file_dir.join(&path);
        dunce::canonicalize(&abs).unwrap_or_else(|_| normalize_path(&abs))
    }
}

/// Manually normalize a path by resolving `.` and `..` components.
pub(crate) fn normalize_path(path: &Path) -> PathBuf {
    let mut components = Vec::new();
    for component in path.components() {
        match component {
            std::path::Component::ParentDir => {
                components.pop();
            }
            std::path::Component::CurDir => {}
            other => components.push(other),
        }
    }
    components.iter().collect()
}

fn strip_quotes(s: &str) -> &str {
    if s.len() >= 2
        && ((s.starts_with('\'') && s.ends_with('\'')) || (s.starts_with('"') && s.ends_with('"')))
    {
        &s[1..s.len() - 1]
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_strip_quotes_single() {
        assert_eq!(strip_quotes("'hello.php'"), "hello.php");
    }

    #[test]
    fn test_strip_quotes_double() {
        assert_eq!(strip_quotes("\"hello.php\""), "hello.php");
    }

    #[test]
    fn test_strip_quotes_no_quotes() {
        assert_eq!(strip_quotes("hello.php"), "hello.php");
    }

    #[test]
    fn test_normalize_path() {
        let p = PathBuf::from("/home/user/project/src/../vendor/file.php");
        let normalized = normalize_path(&p);
        assert_eq!(
            normalized,
            PathBuf::from("/home/user/project/vendor/file.php")
        );
    }

    #[test]
    fn test_normalize_path_current_dir() {
        let p = PathBuf::from("/home/user/./project/./file.php");
        let normalized = normalize_path(&p);
        assert_eq!(normalized, PathBuf::from("/home/user/project/file.php"));
    }
}
