//! Where Inertia looks for the pages a render names, and the pages it
//! finds there. Like the asset paths, the pages are read from the filesystem
//! when they are asked for (no watched-file notification says when one is
//! created); only the page configuration is cached, since it is read from a
//! config file whose edits do invalidate it.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use mago_syntax::cst::*;

use crate::Backend;
use crate::atom::bytes_to_str;
use crate::document_links::normalize_path;
use crate::util::strip_fqn_prefix;

/// The page extensions `inertia-laravel` looks a page up with when
/// `config/inertia.php` names none.
const DEFAULT_PAGE_EXTENSIONS: [&str; 6] = ["js", "jsx", "svelte", "ts", "tsx", "vue"];

/// The page directories Inertia's starter kits use: the documented
/// `resources/js/Pages`, and the lowercase spelling the newer kits ship.
const DEFAULT_PAGE_DIRECTORIES: [&str; 2] = ["resources/js/Pages", "resources/js/pages"];

/// How many page files one walk of the page directories reads, so a page
/// directory pointed at something huge by mistake cannot stall completion.
const MAX_PAGE_FILES: usize = 10_000;

/// Where Inertia looks for the pages a render names, as `config/inertia.php`
/// configures it.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct InertiaPages {
    /// The page directories, configured or conventional.
    pub roots: Vec<PathBuf>,
    /// The extensions a page file may have, without the leading dot.
    pub extensions: Vec<String>,
}

impl InertiaPages {
    /// The page directories that exist.
    fn existing_roots(&self) -> impl Iterator<Item = &PathBuf> {
        self.roots.iter().filter(|root| root.is_dir())
    }

    /// The first file the page `name` resolves to.
    pub(crate) fn page_file(&self, name: &str) -> Option<PathBuf> {
        let name = page_name(name)?;
        self.existing_roots().find_map(|root| {
            self.extensions.iter().find_map(|extension| {
                let candidate = root.join(format!("{name}.{extension}"));
                candidate.is_file().then_some(candidate)
            })
        })
    }

    /// Whether `name` is a page, or `None` when no page directory exists to
    /// tell.
    pub(crate) fn has_page(&self, name: &str) -> Option<bool> {
        self.existing_roots().next()?;
        if name.trim_matches('/').is_empty() {
            return None;
        }
        // A name that leaves the page directories is never a page: the
        // client-side resolver looks pages up among the files under them.
        Some(page_name(name).is_some_and(|name| self.page_file(name).is_some()))
    }

    /// Every page name the page directories hold, sorted.
    pub(crate) fn page_names(&self) -> Vec<String> {
        let mut pages = Vec::new();
        let mut budget = MAX_PAGE_FILES;
        for root in self.existing_roots() {
            collect_pages(root, "", &self.extensions, &mut budget, &mut pages);
        }
        let mut names: Vec<String> = pages.into_iter().map(|(name, _)| name).collect();
        names.sort();
        names.dedup();
        names
    }

    /// The file a new page named `name` belongs in: under the first page
    /// directory that exists (else the first configured), with the
    /// extension most of the existing pages have, or `.vue` in a project
    /// that has none yet.
    pub(crate) fn new_page_file(&self, name: &str) -> Option<PathBuf> {
        let name = page_name(name)?;
        let root = self.existing_roots().next().or(self.roots.first())?;
        let mut pages = Vec::new();
        let mut budget = MAX_PAGE_FILES;
        for root in self.existing_roots() {
            collect_pages(root, "", &self.extensions, &mut budget, &mut pages);
        }
        let mut counts: Vec<(&str, usize)> = Vec::new();
        for (_, extension) in &pages {
            match counts.iter_mut().find(|(known, _)| known == extension) {
                Some((_, count)) => *count += 1,
                None => counts.push((extension, 1)),
            }
        }
        // The first-seen extension wins a tie, so the choice is stable.
        let extension = counts
            .iter()
            .fold(
                None::<(&str, usize)>,
                |best, &(extension, count)| match best {
                    Some((_, best_count)) if best_count >= count => best,
                    _ => Some((extension, count)),
                },
            )
            .map_or("vue", |(extension, _)| extension);
        Some(root.join(format!("{name}.{extension}")))
    }
}

/// A page name with any surrounding separators dropped, or `None` when
/// nothing is left or the name would leave the page directory it is
/// joined onto.
fn page_name(name: &str) -> Option<&str> {
    let name = name.trim_matches('/');
    (!name.is_empty() && crate::util::is_contained_relative_path(Path::new(name))).then_some(name)
}

/// Collect every page under `directory` as its name and extension.
fn collect_pages(
    directory: &Path,
    prefix: &str,
    extensions: &[String],
    budget: &mut usize,
    pages: &mut Vec<(String, String)>,
) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        if *budget == 0 {
            return;
        }
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            collect_pages(
                &entry.path(),
                &format!("{prefix}{name}/"),
                extensions,
                budget,
                pages,
            );
            continue;
        }
        *budget -= 1;
        if let Some((stem, extension)) = name.rsplit_once('.')
            && !stem.is_empty()
            && extensions.iter().any(|known| known == extension)
        {
            pages.push((format!("{prefix}{stem}"), extension.to_string()));
        }
    }
}

/// Read the page directories and extensions from `config/inertia.php`'s
/// contents, falling back to Inertia's conventions for whichever it does not
/// configure.
///
/// The keys are read the way the Laravel extension reads them:
/// `pages.paths` (inertia-laravel 2), then `page_paths`, then the
/// `testing.page_paths` older releases nest them under, and likewise for the
/// extensions.
pub(crate) fn inertia_pages_from_config(config: Option<&str>, root: &Path) -> InertiaPages {
    let (mut roots, mut extensions) = config
        .map(|content| read_inertia_config(content, root))
        .unwrap_or_default();
    if roots.is_empty() {
        roots = DEFAULT_PAGE_DIRECTORIES
            .iter()
            .map(|directory| root.join(directory))
            .collect();
    }
    if extensions.is_empty() {
        extensions = DEFAULT_PAGE_EXTENSIONS
            .iter()
            .map(|extension| (*extension).to_string())
            .collect();
    }
    InertiaPages { roots, extensions }
}

fn read_inertia_config(content: &str, root: &Path) -> (Vec<PathBuf>, Vec<String>) {
    crate::parser::with_parsed_program(content, "read_inertia_config", |program, content| {
        // Indexed by precedence: the first slot a key fills wins.
        let mut paths: [Option<Vec<PathBuf>>; 3] = Default::default();
        let mut extensions: [Option<Vec<String>>; 3] = Default::default();
        for expr in crate::array_file::returned_exprs(program) {
            crate::array_file::for_each_entry(expr, content, &mut |path, _, _, value| {
                let keys: Vec<&str> = path.iter().map(String::as_str).collect();
                let rank = match keys.as_slice() {
                    ["pages", "paths" | "extensions"] => 0,
                    ["page_paths" | "page_extensions"] => 1,
                    ["testing", "page_paths" | "page_extensions"] => 2,
                    _ => return,
                };
                let Some(elements) = crate::parser::array_literal_elements(value) else {
                    return;
                };
                let values = elements.iter().filter_map(|element| match element {
                    ArrayElement::Value(element) => Some(element.value),
                    _ => None,
                });
                if keys.last().is_some_and(|key| key.ends_with("extensions")) {
                    extensions[rank] = Some(
                        values
                            .filter_map(|value| {
                                let (text, _, _) =
                                    crate::parser::resolved_string_literal(value, content)?;
                                let text = text.trim_start_matches('.');
                                (!text.is_empty()).then(|| text.to_string())
                            })
                            .collect(),
                    );
                } else {
                    paths[rank] = Some(
                        values
                            .filter_map(|value| config_path(value, content, root))
                            .collect(),
                    );
                }
            });
        }
        fn first<T>(slots: [Option<Vec<T>>; 3]) -> Vec<T> {
            slots
                .into_iter()
                .flatten()
                .find(|values| !values.is_empty())
                .unwrap_or_default()
        }
        (first(paths), first(extensions))
    })
}

/// The directory a config value names: a string literal, a path helper
/// called with one (`resource_path('js/Pages')`), or either wrapped in
/// `realpath()`.
fn config_path(expr: &Expression<'_>, content: &str, root: &Path) -> Option<PathBuf> {
    if let Some((text, _, _)) = crate::parser::resolved_string_literal(expr, content) {
        let path = Path::new(text);
        return Some(if path.is_absolute() {
            path.to_path_buf()
        } else {
            normalize_path(&root.join(path))
        });
    }
    let Expression::Call(Call::Function(call)) = expr else {
        return None;
    };
    let Expression::Identifier(ident) = call.function else {
        return None;
    };
    let name = strip_fqn_prefix(bytes_to_str(ident.value()));
    let argument = call.argument_list.arguments.iter().next();
    if name.eq_ignore_ascii_case("realpath") {
        return config_path(argument?.value(), content, root);
    }
    let base = crate::laravel::virtual_members::path_helper_base(root, name)?;
    let Some(argument) = argument else {
        return Some(base);
    };
    let (text, _, _) = crate::parser::resolved_string_literal(argument.value(), content)?;
    Some(normalize_path(
        &base.join(text.trim_start_matches(['/', '\\'])),
    ))
}

impl Backend {
    /// Where Inertia looks for pages, cached until `config/inertia.php`
    /// changes.
    pub(crate) fn inertia_pages(&self) -> Arc<InertiaPages> {
        let Some(root) = self.laravel_root() else {
            return Arc::default();
        };
        self.cached_laravel_enumeration(
            &self.laravel.string_key_build_locks.inertia_pages,
            |cache| &cache.inertia_pages,
            |cache| &mut cache.inertia_pages,
            |_, _| {},
            || {
                let config_uri = crate::util::path_to_uri(&root.join("config/inertia.php"));
                let config = self.get_file_content_arc(&config_uri);
                Arc::new(inertia_pages_from_config(
                    config.as_deref().map(String::as_str),
                    &root,
                ))
            },
        )
    }
}

#[cfg(test)]
#[path = "pages_tests.rs"]
mod tests;
