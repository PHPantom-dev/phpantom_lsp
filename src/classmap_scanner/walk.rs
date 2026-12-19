//! `.gitignore`-aware walks of the workspace.
//!
//! [`walk_roots`] is the multi-root walk class discovery lists its files
//! with.  [`collect_workspace_files_gitignore`] walks one root for the
//! passes that read project files by path rather than through the symbol
//! index: the full workspace index, namespace rename, go-to-implementation,
//! the `analyze` file list, and the Laravel enumerations that find
//! `config/` and `lang/` files on disk.  Both run on the generic
//! [`walk_parallel`].

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::{FollowedLinks, IndexFilters, LinkClaims, workspace_walk_builder};

/// Recursively collect all `.php` files under a workspace root,
/// respecting `.gitignore` rules (including nested and global
/// gitignore files), sorted by path.
///
/// Like every walk here, this goes through the `ignore` crate's
/// [`ignore::WalkBuilder`], so generated/cached directories listed in
/// `.gitignore` (e.g. `storage/framework/views/`, `var/cache/`,
/// `node_modules/`) are automatically skipped.
///
/// All known vendor directories are always skipped regardless of
/// `.gitignore` content, since some projects commit their vendor
/// directory.  `vendor_dir_paths` contains absolute paths of all known
/// vendor directories (one per subproject in monorepo mode).
///
/// Hidden files and directories are skipped by default (handled by the
/// `ignore` crate).
pub(crate) fn collect_php_files_gitignore(
    root: &Path,
    vendor_dir_paths: &[PathBuf],
    filters: &Arc<IndexFilters>,
    followed: Option<&FollowedLinks>,
) -> Vec<PathBuf> {
    collect_workspace_files_gitignore(root, vendor_dir_paths, filters, followed, |path| {
        filters.is_php_file(path).then(|| path.to_path_buf())
    })
}

/// Collect the PHP and schema-free YAML/XML inputs used by the full workspace
/// index in one `.gitignore`-aware walk, with every file that can be a Twig
/// template.  Both lists are sorted by path.
///
/// The walk runs on `threads` workers.  The first index of a workspace
/// wants every core; a refresh of a finished index repeats the walk on
/// each request and passes a small number (see
/// [`REFRESH_WALK_THREADS`](crate::indexing::preload::REFRESH_WALK_THREADS)).
pub(crate) fn collect_workspace_index_files_gitignore(
    root: &Path,
    vendor_dir_paths: &[PathBuf],
    filters: &Arc<IndexFilters>,
    followed: Option<&FollowedLinks>,
    threads: usize,
) -> (Vec<PathBuf>, Vec<PathBuf>) {
    // `false` sorts first, so the PHP files come out as one run.
    let found =
        walk_workspace_files_on(threads, root, vendor_dir_paths, filters, followed, |path| {
            if filters.is_php_file(path) {
                Some((false, path.to_path_buf()))
            } else if crate::resource_navigation::is_resource_path(path)
                || crate::twig::is_template_candidate_path(path)
            {
                Some((true, path.to_path_buf()))
            } else {
                None
            }
        });
    let split = found.partition_point(|(is_resource, _)| !is_resource);
    let mut php_files: Vec<PathBuf> = found.into_iter().map(|(_, path)| path).collect();
    let resource_files = php_files.split_off(split);
    (php_files, resource_files)
}

/// Walk every file under `root` that the workspace walk reaches, across
/// all CPU cores, and return what `classify` keeps of them, sorted.
///
/// The walk is `.gitignore`-aware, skips hidden entries, `[indexing]
/// exclude` and the `vendor_dir_paths` trees, and follows links through
/// `followed`.  `classify` runs on the walk's workers, so it sees only
/// regular files (or links to them) and must be cheap and side-effect free.
pub(crate) fn collect_workspace_files_gitignore<T: Ord + Send>(
    root: &Path,
    vendor_dir_paths: &[PathBuf],
    filters: &Arc<IndexFilters>,
    followed: Option<&FollowedLinks>,
    classify: impl Fn(&Path) -> Option<T> + Sync,
) -> Vec<T> {
    walk_workspace_files_on(
        crate::parallel::available_cores(),
        root,
        vendor_dir_paths,
        filters,
        followed,
        classify,
    )
}

/// [`collect_workspace_files_gitignore`] on `threads` workers.
fn walk_workspace_files_on<T: Ord + Send>(
    threads: usize,
    root: &Path,
    vendor_dir_paths: &[PathBuf],
    filters: &Arc<IndexFilters>,
    followed: Option<&FollowedLinks>,
    classify: impl Fn(&Path) -> Option<T> + Sync,
) -> Vec<T> {
    let builder = workspace_walk_builder(
        root,
        Arc::new(vendor_dir_paths.to_vec()),
        Arc::clone(filters),
        false,
        LinkClaims::new([root.to_path_buf()], followed),
    );
    walk_on(threads, builder, |entry| {
        is_file_entry(entry)
            .then(|| classify(entry.path()))
            .flatten()
    })
}

/// Whether the walk entry `entry` is a regular file, or a link to one.
///
/// `ignore` reports the target's type for a symlink it followed, and the
/// symlink's own for one it did not (a claimed target, a broken link, any
/// link in a walk that follows none), so only those are stat'd.
pub(crate) fn is_file_entry(entry: &ignore::DirEntry) -> bool {
    match entry.file_type() {
        Some(ft) if ft.is_file() => true,
        Some(ft) if ft.is_dir() => false,
        _ => entry.path().is_file(),
    }
}

/// What a [`walk_roots`] call leaves out.
pub(super) struct WalkOptions<'a> {
    /// Directories that must never be entered: vendor trees scanned
    /// through `installed.json` instead, and monorepo subproject roots
    /// another pipeline already covered.  Shared behind an `Arc` because
    /// `ignore` requires the `filter_entry` closure to own its captures.
    skip_dirs: std::sync::Arc<Vec<PathBuf>>,
    /// Absolute file paths to leave out of the result, typically the ones
    /// Composer's generated classmap already covers.
    skip_paths: &'a HashSet<PathBuf>,
    /// Compiled `[indexing]` exclude globs and extra PHP extensions.
    filters: std::sync::Arc<IndexFilters>,
    /// Where to report the directory symlinks this walk descends
    /// through, so the client can be asked to watch the trees behind
    /// them. `None` for a walk whose caller has no watchers to register
    /// (the `analyze`, `fix`, and `format` pipelines).
    followed: Option<&'a FollowedLinks>,
}

impl<'a> WalkOptions<'a> {
    pub(super) fn new(
        skip_dirs: Vec<PathBuf>,
        skip_paths: &'a HashSet<PathBuf>,
        filters: std::sync::Arc<IndexFilters>,
        followed: Option<&'a FollowedLinks>,
    ) -> Self {
        Self {
            skip_dirs: std::sync::Arc::new(skip_dirs),
            skip_paths,
            filters,
            followed,
        }
    }
}

/// Walk a set of directory roots across all CPU cores and return the
/// matching files of each.
///
/// All the roots go into a *single* `ignore` walk, which matters twice
/// over.  `ignore` then reads the global gitignore and compiles each
/// shared ancestor `.gitignore` once for the whole set instead of once
/// per root: a vendor tree has thousands of autoload roots sharing the
/// same ancestors, and that setup cost used to be most of the scan's CPU
/// time.  And its worker pool splits the work by *directory* over a
/// work-stealing deque, so one enormous package (`aws/aws-sdk-php` has
/// 2900 files under a single PSR-4 root) no longer runs on one core while
/// the rest of the scan waits for it.
///
/// The result has one entry per input root, in root order, so callers
/// keep control over the concatenation order their duplicate-symbol
/// tie-break depends on.  Roots that are not directories yield an empty
/// entry, and a file below two overlapping roots is reported for both.
///
/// Each root's files are sorted by path.  A parallel walk reaches files
/// in whatever order the workers happen to get to them, and a first-wins
/// classmap must not depend on that; sorting also makes the result
/// reproducible across runs, which the readdir order it replaces was not.
pub(super) fn walk_roots(roots: &[PathBuf], opts: &WalkOptions) -> Vec<Vec<PathBuf>> {
    // Two PSR-4 prefixes can map to the same directory, so the walk is
    // over the distinct roots; the attribution below still hands the
    // files to every root that named them.
    let mut roots_by_path: HashMap<&Path, Vec<usize>> = HashMap::new();
    let mut distinct_roots: Vec<&Path> = Vec::new();
    for (index, dir) in roots.iter().enumerate() {
        if !dir.is_dir() {
            continue;
        }
        match roots_by_path.entry(dir.as_path()) {
            std::collections::hash_map::Entry::Occupied(mut e) => e.get_mut().push(index),
            std::collections::hash_map::Entry::Vacant(e) => {
                e.insert(vec![index]);
                distinct_roots.push(dir);
            }
        }
    }

    let mut out: Vec<Vec<PathBuf>> = vec![Vec::new(); roots.len()];
    let Some((first_root, other_roots)) = distinct_roots.split_first() else {
        return out;
    };

    // Every root is claimed up front, so a link inside one root pointing
    // into another is skipped in favour of that root's own walk.
    let mut builder = workspace_walk_builder(
        first_root,
        std::sync::Arc::clone(&opts.skip_dirs),
        std::sync::Arc::clone(&opts.filters),
        false,
        LinkClaims::new(
            distinct_roots.iter().map(|r| r.to_path_buf()),
            opts.followed,
        ),
    );
    for dir in other_roots {
        builder.add(dir);
    }

    let skip_paths = opts.skip_paths;
    let filters = &opts.filters;
    let roots_by_path = &roots_by_path;
    let found = walk_parallel(builder, |entry| {
        let path = entry.path();
        if entry.file_type().is_some_and(|ft| ft.is_dir())
            || !filters.is_php_file(path)
            || skip_paths.contains(path)
            // The tests above keep this one's stat off the common path.
            || !is_file_entry(entry)
        {
            return None;
        }
        // The root this entry came from is its `depth`-th ancestor.
        // Overlapping roots (Laravel maps both `src/Illuminate` and
        // `src/Illuminate/Collections`) are walked once each, so
        // attributing by depth gives every root exactly the files its
        // own walk produced.
        let (root, _) = roots_by_path.get_key_value(path.ancestors().nth(entry.depth())?)?;
        Some((*root, path.to_path_buf()))
    });

    // Sorted by root and then by path, so each root's files arrive in
    // path order.
    for (root, path) in found {
        if let Some((&last, rest)) = roots_by_path.get(root).and_then(|i| i.split_last()) {
            for &index in rest {
                out[index].push(path.clone());
            }
            out[last].push(path);
        }
    }
    out
}

/// Run `builder` across all CPU cores, hand each entry it reaches to
/// `classify`, and return what `classify` keeps, sorted.
///
/// The workers reach entries in whatever order they happen to get to
/// them, so the sort is what makes the result deterministic.  `classify`
/// receives the entry rather than its path so it can read
/// [`ignore::DirEntry::file_type`] instead of stating the path again.
/// Entries the walk fails to read are skipped.
pub(crate) fn walk_parallel<T: Ord + Send>(
    builder: ignore::WalkBuilder,
    classify: impl Fn(&ignore::DirEntry) -> Option<T> + Sync,
) -> Vec<T> {
    walk_on(crate::parallel::available_cores(), builder, classify)
}

/// [`walk_parallel`] on `threads` workers instead of one per core.
///
/// The workers of a walk mostly wait on the kernel to open directories,
/// and past a few of them they contend for the same ones: the walk
/// finishes no sooner and spends more CPU.  A walk that repeats often
/// asks for fewer.
fn walk_on<T: Ord + Send>(
    threads: usize,
    mut builder: ignore::WalkBuilder,
    classify: impl Fn(&ignore::DirEntry) -> Option<T> + Sync,
) -> Vec<T> {
    use ignore::WalkState;

    builder.threads(threads);

    let (tx, rx) = std::sync::mpsc::channel::<T>();
    let classify = &classify;
    builder.build_parallel().run(|| {
        let tx = tx.clone();
        Box::new(move |entry| {
            if let Ok(entry) = entry
                && let Some(item) = classify(&entry)
            {
                let _ = tx.send(item);
            }
            WalkState::Continue
        })
    });
    drop(tx);

    let mut found: Vec<T> = rx.into_iter().collect();
    found.sort_unstable();
    found
}

#[cfg(test)]
#[path = "walk_tests.rs"]
mod tests;
