//! The type a global variable holds, which a `global $x;` with no type of
//! its own takes: what the `@global` tags of library and project code
//! declare, or else what the global is assigned.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mago_span::HasSpan;
use mago_syntax::cst::Statement;

use crate::Backend;
use crate::names::qualify_written_type_names;
use crate::php_type::PhpType;
use crate::symbol_index::{AssignedGlobal, GlobalWriteScope};
use crate::text_scan::NamespaceDecls;
use crate::types::ResolvedType;

/// How many files that assign a global are worth reading for its type.
///
/// What they assign is joined, and the join only widens as more files are
/// read, so stopping early would claim a type that an unread file does not
/// assign.  A global with more writers than this (a request or settings
/// variable that every entry script of a legacy application sets up)
/// therefore takes no type from its assignments, which is what it had
/// before they were read at all, while its `@global` tags still count.  A
/// global written to be shared through `global` is set up in a handful of
/// places, not in hundreds.
const MAX_GLOBAL_WRITERS: usize = 24;

/// How many assignments of a global, over every file that writes it, are
/// worth reading for its type.
///
/// Each one is read by a walk of its file's top level or of its function
/// up to it, so a script that assigns the global over and over costs as
/// many walks.  A global assigned more often than this takes no type from
/// its assignments, for the same reason as one with more than
/// [`MAX_GLOBAL_WRITERS`] writers.  The files are read in turn until their
/// assignments no longer fit, so no read walks to more than this many.
const MAX_GLOBAL_ASSIGNMENTS: usize = 64;

thread_local! {
    /// The globals whose assignments are being read on this thread,
    /// outermost first.  Reading one walks code that may import another,
    /// or itself.
    static READING: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };

    /// What each global read inside the outermost one on this thread was
    /// found assigned.  They are cached together once the outermost is
    /// done, so a global that cycles back to one being read is read once,
    /// not once per path that reaches it.
    static READ: RefCell<Vec<(String, AssignedGlobal)>> = const { RefCell::new(Vec::new()) };
}

/// Pops a global off [`READING`] when its read ends, even by a panic.
struct Reading;

impl Drop for Reading {
    fn drop(&mut self) {
        let outermost = READING.with(|reading| {
            let mut reading = reading.borrow_mut();
            reading.pop();
            reading.is_empty()
        });
        if outermost {
            READ.with(|read| read.borrow_mut().clear());
        }
    }
}

/// What a read inside the outermost one on this thread found the global
/// `name` assigned, when that answer covers `scope` (see [`READ`]).
fn already_read(name: &str, scope: GlobalWriteScope) -> Option<AssignedGlobal> {
    READ.with(|read| {
        read.borrow()
            .iter()
            .rev()
            .find(|(read_name, assigned)| read_name == name && assigned.covers(scope))
            .map(|(_, assigned)| assigned.clone())
    })
}

impl Backend {
    /// The type the global variable `name` (with its `$`) holds where a
    /// function or method imports it: what its `@global` tags declare, or
    /// when none does, what it is assigned anywhere (see
    /// [`load_assigned_global`](Self::load_assigned_global)).
    ///
    /// A tag wins because it is a declaration, where an assignment is only
    /// evidence, and an assignment can be less precise than the tag.
    pub(crate) fn load_global_type(&self, name: &str) -> Option<PhpType> {
        self.load_global_tag_type(name)
            .or_else(|| self.load_assigned_global(name).everywhere)
    }

    /// The type the global variable `name` (with its `$`) holds when a
    /// file's top level starts: what its tags declare, or when none does,
    /// what functions and methods assign it.  Another file's top level is
    /// not code that ran before this one, unless this one includes it,
    /// which the walk follows on its own.
    fn load_top_level_global_type(&self, name: &str) -> Option<PhpType> {
        self.load_global_tag_type(name).or_else(|| {
            self.global_assignments(name, GlobalWriteScope::Functions)
                .in_functions
        })
    }

    /// What the global variable `name` (with its `$`) is assigned where
    /// the global itself is written: at the top level of a file, or in a
    /// function or method that imports it with `global`, each read just
    /// after the assignment and joined over every file that assigns it.
    ///
    /// Only a global some `global` statement imports is looked up, so a
    /// project's ordinary top-level variables are not, and none with more
    /// writers or assignments than are worth reading (see
    /// [`MAX_GLOBAL_WRITERS`]).
    pub(crate) fn load_assigned_global(&self, name: &str) -> AssignedGlobal {
        self.global_assignments(name, GlobalWriteScope::All)
    }

    fn global_assignments(&self, name: &str, scope: GlobalWriteScope) -> AssignedGlobal {
        if READING.with(|reading| reading.borrow().iter().any(|current| current == name)) {
            return AssignedGlobal::default();
        }
        if let Some(found) = self.cached_assigned_global(name, scope) {
            return found;
        }
        // The first lookups of a pass come from every worker at once.  One
        // reads the files while the others wait for what it caches.  The
        // reader itself comes back here for the globals the code it walks
        // imports, so the lock is re-entrant.
        let _load = self.symbols.global_assigned_load.lock();
        if let Some(found) = self.cached_assigned_global(name, scope) {
            return found;
        }
        if let Some(read) = already_read(name, scope) {
            return read;
        }
        let outermost = READING.with(|reading| {
            let mut reading = reading.borrow_mut();
            reading.push(name.to_owned());
            reading.len() == 1
        });
        let _reading = Reading;

        let (paths, generation) = {
            let globals = self.symbols.global_tags.read();
            let mut paths = Vec::new();
            globals.for_each_writer(name, scope, |path| paths.push(path.clone()));
            (paths, globals.generation())
        };
        let read = |scope, paths: &[PathBuf]| {
            crate::type_engine::variable::forward_walk::assigned_global_types(
                self,
                paths,
                name,
                scope,
                MAX_GLOBAL_ASSIGNMENTS,
            )
        };
        let assigned = match read(scope, &paths) {
            Some(found) => {
                let (mut top_level, in_functions) = (found.top_level, found.in_functions);
                AssignedGlobal {
                    scope,
                    everywhere: if scope == GlobalWriteScope::All {
                        top_level.extend_from_slice(&in_functions);
                        joined(top_level)
                    } else {
                        None
                    },
                    in_functions: joined(in_functions),
                    unread: false,
                }
            }
            // The answer covers the top of a file too, which reads only the
            // writes in functions, so too many top-level writes must not
            // hide those.
            None if scope == GlobalWriteScope::All => {
                let mut importing = Vec::new();
                self.symbols.global_tags.read().for_each_writer(
                    name,
                    GlobalWriteScope::Functions,
                    |path| importing.push(path.clone()),
                );
                AssignedGlobal {
                    scope,
                    everywhere: None,
                    in_functions: read(GlobalWriteScope::Functions, &importing)
                        .and_then(|found| joined(found.in_functions)),
                    unread: true,
                }
            }
            None => AssignedGlobal {
                scope,
                unread: true,
                ..AssignedGlobal::default()
            },
        };

        if outermost {
            let read = READ.with(|read| std::mem::take(&mut *read.borrow_mut()));
            let mut globals = self.symbols.global_tags.write();
            for (read_name, read_assigned) in read {
                globals.cache_assigned_type(read_name, read_assigned, generation);
            }
            globals.cache_assigned_type(name.to_owned(), assigned.clone(), generation);
        } else {
            READ.with(|read| read.borrow_mut().push((name.to_owned(), assigned.clone())));
        }
        assigned
    }

    /// What an earlier lookup found the global `name` assigned, or nothing
    /// for a global no `global` statement imports, no file assigns, or more
    /// files assign than [`MAX_GLOBAL_WRITERS`]; `None` when it has to be
    /// read.
    fn cached_assigned_global(
        &self,
        name: &str,
        scope: GlobalWriteScope,
    ) -> Option<AssignedGlobal> {
        let globals = self.symbols.global_tags.read();
        let Some(writers) = globals.writers(name) else {
            return Some(AssignedGlobal::default());
        };
        let writer_count = match scope {
            GlobalWriteScope::All => writers.len(),
            GlobalWriteScope::Functions => {
                let mut count = 0;
                globals.for_each_writer(name, scope, |_| count += 1);
                count
            }
        };
        // None of them is read, so no diagnostic depends on what they hold.
        if writer_count > MAX_GLOBAL_WRITERS {
            return Some(AssignedGlobal {
                unread: true,
                ..AssignedGlobal::default()
            });
        }
        // Diagnostics that use the type depend on every file it came from,
        // whether it is read now or was read before.
        if crate::type_engine::body_reads::is_recording() {
            globals.for_each_writer(name, scope, |path| {
                crate::type_engine::body_reads::record(&crate::util::path_to_uri(path), 0);
            });
        }
        globals
            .cached_assigned_type(name)
            .filter(|found| found.covers(scope))
            .cloned()
    }

    /// The type the `@global` tags the discovery scans found give the
    /// global variable `name` (with its `$`), joined over every tag that
    /// documents it, or `None` when none does.
    ///
    /// A tag documents what a function reads from the global, which is
    /// what the global holds wherever it is imported, so a tag on one
    /// function counts for every other.  When a stub path documents the
    /// global, only its tags count, the way its declarations win over
    /// every other.  Each type is read with the namespace and imports of
    /// the file it is written in.
    pub(crate) fn load_global_tag_type(&self, name: &str) -> Option<PhpType> {
        if let Some(cached) = self.symbols.global_tags.read().cached_type(name) {
            return cached.clone();
        }
        let _load = self.symbols.global_tags_load.lock();
        let (mut paths, generation) = {
            let tags = self.symbols.global_tags.read();
            // Another worker may have looked it up while this one waited.
            if let Some(cached) = tags.cached_type(name) {
                return cached.clone();
            }
            let paths: Vec<PathBuf> = tags.files(name)?.iter().cloned().collect();
            (paths, tags.generation())
        };
        if self.has_external_stubs() {
            let stubs = self.external_stubs();
            if paths.iter().any(|path| stubs.contains_path(path)) {
                paths.retain(|path| stubs.contains_path(path));
            }
        }

        let mut members: Vec<PhpType> = Vec::new();
        for path in &paths {
            for (tag_name, php_type) in self.global_tags_of_file(path, generation).iter() {
                if tag_name == name {
                    members.extend(php_type.union_members().into_iter().cloned());
                }
            }
        }
        let php_type = (!members.is_empty()).then(|| PhpType::union(members));
        self.symbols
            .global_tags
            .write()
            .cache_type(name, php_type.clone(), generation);
        php_type
    }

    /// Every `@global` tag of the file at `path`, each type read with the
    /// file's own namespace and imports.  A file documents many globals
    /// (WordPress's stubs are one file), so it is read once for all of
    /// them.
    fn global_tags_of_file(&self, path: &Path, generation: u64) -> Arc<[(String, PhpType)]> {
        if let Some(cached) = self.symbols.global_tags.read().cached_file_tags(path) {
            return Arc::clone(cached);
        }
        let mut found: Vec<(String, PhpType)> = Vec::new();
        if let Some(content) = crate::util::read_php_source(path) {
            let tagged = crate::docblock::docblocks_with_global_tags(&content);
            let namespaces = NamespaceDecls::scan(&content);
            // The file is only parsed for its imports when it may have some.
            let imports = if has_use_statement(&content) {
                self.parse_use_statements(&content)
            } else {
                Default::default()
            };
            for (start, doc) in tagged {
                let namespace = namespaces.at(&content, start);
                for (tag_name, php_type) in crate::docblock::extract_global_tags(doc) {
                    let qualified = qualify_written_type_names(&php_type, namespace, &imports);
                    found.push((tag_name, qualified));
                }
            }
        }
        let found: Arc<[(String, PhpType)]> = found.into();
        self.symbols
            .global_tags
            .write()
            .cache_file_tags(path, Arc::clone(&found), generation);
        found
    }

    /// The type of every global the top-level `statements` of `content`
    /// name that a tag documents or a function assigns (see
    /// [`load_top_level_global_type`](Self::load_top_level_global_type)),
    /// each once, for a file's top level, which is global scope.
    ///
    /// Only names a tag documents or a `global` statement imports are
    /// looked up, so a project without globals pays one check of an empty
    /// index.  The bodies of the file's classes and functions have scopes
    /// of their own, so a variable they name is not looked up.
    pub(crate) fn top_level_global_types(
        &self,
        statements: &[&Statement<'_>],
        content: &str,
    ) -> Vec<(String, PhpType)> {
        let names: Vec<String> = {
            let globals = self.symbols.global_tags.read();
            if globals.is_empty() {
                return Vec::new();
            }
            let mut names: Vec<String> = Vec::new();
            for_each_top_level_code(statements.iter().copied(), &mut |start, end| {
                let Some(code) = content.get(start as usize..end as usize) else {
                    return;
                };
                for name in variable_names(code) {
                    if (globals.files(name).is_some() || globals.writers(name).is_some())
                        && !names.iter().any(|seen| seen == name)
                    {
                        names.push(name.to_owned());
                    }
                }
            });
            names
        };
        names
            .into_iter()
            .filter_map(|name| {
                let php_type = self.load_top_level_global_type(&name)?;
                Some((name, php_type))
            })
            .collect()
    }
}

/// `types` joined, leaving out the ones that say nothing.  A path on
/// which the global holds nothing known is one where it still holds its
/// own value, which the other paths describe.
fn joined(mut types: Vec<ResolvedType>) -> Option<PhpType> {
    types.retain(|ty| !ty.type_string.is_untyped() && !ty.type_string.is_mixed());
    (!types.is_empty()).then(|| ResolvedType::types_joined(&types))
}

/// The byte range of each of `statements` that runs at the top level,
/// leaving out class-like and function declarations, and looking inside
/// `namespace` blocks, which share the file's global scope.
fn for_each_top_level_code<'b>(
    statements: impl Iterator<Item = &'b Statement<'b>>,
    on_code: &mut impl FnMut(u32, u32),
) {
    for statement in statements {
        match statement {
            Statement::Namespace(namespace) => {
                for_each_top_level_code(namespace.statements().iter(), on_code);
            }
            Statement::Class(_)
            | Statement::Interface(_)
            | Statement::Trait(_)
            | Statement::Enum(_)
            | Statement::Function(_) => {}
            _ => {
                let span = statement.span();
                on_code(span.start.offset, span.end.offset);
            }
        }
    }
}

/// Every `$name` written in `content`, with its `$`, in order and with
/// repeats.  A variable variable's `$$` names nothing.
fn variable_names(content: &str) -> impl Iterator<Item = &str> {
    let bytes = content.as_bytes();
    memchr::memchr_iter(b'$', bytes).filter_map(move |start| {
        let is_name_byte = |b: u8| b == b'_' || b.is_ascii_alphanumeric() || b >= 0x80;
        let first = *bytes.get(start + 1)?;
        if first.is_ascii_digit() || !is_name_byte(first) {
            return None;
        }
        let len = bytes[start + 1..]
            .iter()
            .position(|&b| !is_name_byte(b))
            .unwrap_or(bytes.len() - start - 1);
        // The name ends at an ASCII byte or the end, so the slice falls on
        // character boundaries.
        Some(&content[start..start + 1 + len])
    })
}

/// Whether a line of `content` starts with the `use` keyword, which an
/// import does and the prose of a docblock does not.  A trait's `use`
/// inside a class body passes too, which only costs a parse.
fn has_use_statement(content: &str) -> bool {
    content.lines().any(|line| {
        line.trim_start()
            .strip_prefix("use")
            .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_whitespace()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::{write_file, write_file_at};
    use crate::type_engine::body_reads::record_body_reads;

    #[test]
    fn top_level_inference_skips_unrelated_script_assignments() {
        let dir = tempfile::tempdir().unwrap();
        let boot = dir.path().join("boot.php");
        let script = dir.path().join("script.php");
        write_file(
            &boot,
            "<?php function boot() { global $value; $value = new Seed(); }",
        );
        write_file(&script, "<?php $value = new LocalValue();");
        let backend = Backend::new_test_with_workspace(dir.path().to_owned(), Vec::new());
        backend
            .symbols
            .rescan_global_tags(&[boot.clone(), script.clone()]);
        for _ in 0..2 {
            let reads = record_body_reads();
            let ty = backend.load_top_level_global_type("$value").unwrap();
            assert_eq!(ty.to_string(), "Seed");
            let dependencies = reads.files_other_than("");
            assert!(dependencies.contains(&crate::util::path_to_uri(&boot)));
            assert!(!dependencies.contains(&crate::util::path_to_uri(&script)));
        }
        let ty = backend.load_global_type("$value").unwrap().to_string();
        assert!(ty.contains("LocalValue") && ty.contains("Seed"), "{ty}");
    }

    #[test]
    fn a_mixed_file_keeps_both_scopes_distinct_in_either_lookup_order() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("both.php");
        write_file(
            &file,
            "<?php $db = new ScriptDb(); function boot() { global $db; $db = new AppDb(); }",
        );
        for first in [GlobalWriteScope::All, GlobalWriteScope::Functions] {
            let backend = Backend::new_test_with_workspace(dir.path().to_owned(), Vec::new());
            backend
                .symbols
                .rescan_global_tags(std::slice::from_ref(&file));
            backend.global_assignments("$db", first);
            assert_eq!(
                backend
                    .load_top_level_global_type("$db")
                    .unwrap()
                    .to_string(),
                "AppDb"
            );
            let ty = backend.load_global_type("$db").unwrap().to_string();
            assert!(ty.contains("ScriptDb") && ty.contains("AppDb"), "{ty}");
        }
    }

    #[test]
    fn rescanning_a_writer_invalidates_both_the_type_and_its_absence() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("boot.php");
        let backend = Backend::new_test_with_workspace(dir.path().to_owned(), Vec::new());
        for (body, expected) in [
            ("", None),
            ("$db = new FirstDb();", Some("FirstDb")),
            ("$db = new SecondDb();", Some("SecondDb")),
            ("", None),
        ] {
            write_file(
                &file,
                &format!("<?php $db = new LocalDb(); function boot() {{ global $db; {body} }}"),
            );
            backend
                .symbols
                .rescan_global_tags(std::slice::from_ref(&file));
            let ty = backend
                .load_top_level_global_type("$db")
                .map(|ty| ty.to_string());
            assert_eq!(ty.as_deref(), expected);
        }
    }

    /// `count` scripts in `dir` that require `setup.php`, then assign
    /// `$config` at their top level.
    fn script_writers(dir: &Path, count: usize) -> Vec<PathBuf> {
        (0..count)
            .map(|i| {
                write_file_at(
                    dir,
                    &format!("script{i}.php"),
                    "<?php require __DIR__ . '/setup.php'; $config = new Config();",
                )
            })
            .collect()
    }

    #[test]
    fn a_global_with_more_writers_than_the_cap_is_left_untyped_without_reading_them() {
        let dir = tempfile::tempdir().unwrap();
        let setup = write_file_at(dir.path(), "setup.php", "<?php $ready = true;");
        let mut scanned = script_writers(dir.path(), MAX_GLOBAL_WRITERS + 1);
        scanned.push(write_file_at(
            dir.path(),
            "run.php",
            "<?php function run() { global $config; }",
        ));
        let backend = Backend::new_test_with_workspace(dir.path().to_owned(), Vec::new());
        backend.symbols.rescan_global_tags(&scanned);

        for round in 0..2 {
            if round == 1 {
                // Rescanning a writer drops what was found.
                backend.symbols.rescan_global_tags(&scanned[..1]);
            }
            let reads = record_body_reads();
            assert!(backend.load_global_type("$config").is_none(), "{round}");
            assert!(reads.files_other_than("").is_empty(), "{round}");
        }

        // One writer fewer is the cap, where every writer is walked, and
        // so is the file each one requires.
        let script = std::fs::read_to_string(&scanned[0]).unwrap();
        write_file(&scanned[0], "<?php");
        backend.symbols.rescan_global_tags(&scanned[..1]);
        let reads = record_body_reads();
        let ty = backend.load_global_type("$config").unwrap().to_string();
        assert_eq!(ty, "Config");
        let dependencies = reads.files_other_than("");
        assert!(dependencies.contains(&crate::util::path_to_uri(&setup)));
        assert!(dependencies.contains(&crate::util::path_to_uri(&scanned[1])));
        drop(reads);

        // Above the cap again, a tag still types it.
        write_file(&scanned[0], &script);
        let tags = write_file_at(
            dir.path(),
            "tags.php",
            "<?php /** @global Tagged $config */ function documented() {}",
        );
        backend
            .symbols
            .rescan_global_tags(&[scanned[0].clone(), tags]);
        let ty = backend.load_global_type("$config").unwrap().to_string();
        assert_eq!(ty, "Tagged");
        let ty = backend.load_top_level_global_type("$config").unwrap();
        assert_eq!(ty.to_string(), "Tagged");
    }

    #[test]
    fn the_top_level_lookup_reads_no_more_writers_than_the_cap() {
        let dir = tempfile::tempdir().unwrap();
        let boots: Vec<PathBuf> = (0..=MAX_GLOBAL_WRITERS)
            .map(|i| {
                write_file_at(
                    dir.path(),
                    &format!("boot{i}.php"),
                    &format!(
                        "<?php function boot{i}() {{ global $config; $config = new Config(); }}"
                    ),
                )
            })
            .collect();
        let backend = Backend::new_test_with_workspace(dir.path().to_owned(), Vec::new());
        backend.symbols.rescan_global_tags(&boots);
        let reads = record_body_reads();
        assert!(backend.load_top_level_global_type("$config").is_none());
        assert!(reads.files_other_than("").is_empty());
        drop(reads);

        write_file(&boots[0], "<?php");
        backend.symbols.rescan_global_tags(&boots[..1]);
        let ty = backend.load_top_level_global_type("$config").unwrap();
        assert_eq!(ty.to_string(), "Config");
    }

    #[test]
    fn a_global_assigned_more_often_than_the_cap_is_left_untyped() {
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("first.php");
        let second = dir.path().join("second.php");
        let run = write_file_at(
            dir.path(),
            "run.php",
            "<?php function run() { global $config; }",
        );
        let backend = Backend::new_test_with_workspace(dir.path().to_owned(), Vec::new());
        let assign = |path: &Path, count: usize| {
            write_file(
                path,
                &format!("<?php\n{}", "$config = new Config();\n".repeat(count)),
            );
        };
        // All in one file, then split over two, so the count runs on from
        // the first file into the second.
        for (in_first, in_second, expected) in [
            (MAX_GLOBAL_ASSIGNMENTS + 1, 0, None),
            (MAX_GLOBAL_ASSIGNMENTS, 0, Some("Config")),
            (
                MAX_GLOBAL_ASSIGNMENTS / 2,
                MAX_GLOBAL_ASSIGNMENTS / 2 + 1,
                None,
            ),
            (
                MAX_GLOBAL_ASSIGNMENTS / 2,
                MAX_GLOBAL_ASSIGNMENTS / 2,
                Some("Config"),
            ),
        ] {
            assign(&first, in_first);
            assign(&second, in_second);
            backend
                .symbols
                .rescan_global_tags(&[first.clone(), second.clone(), run.clone()]);
            let ty = backend.load_global_type("$config").map(|ty| ty.to_string());
            assert_eq!(ty.as_deref(), expected, "{in_first} and {in_second}");
        }
    }

    #[test]
    fn top_level_assignments_past_the_cap_leave_the_function_writes_to_the_top_of_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let boot = write_file_at(
            dir.path(),
            "boot.php",
            "<?php function boot() { global $db; $db = new AppDb(); }",
        );
        let script = write_file_at(
            dir.path(),
            "script.php",
            &format!(
                "<?php\n{}",
                "$db = new ScriptDb();\n".repeat(MAX_GLOBAL_ASSIGNMENTS)
            ),
        );
        for imported_first in [true, false] {
            let backend = Backend::new_test_with_workspace(dir.path().to_owned(), Vec::new());
            backend
                .symbols
                .rescan_global_tags(&[boot.clone(), script.clone()]);
            if imported_first {
                assert!(backend.load_global_type("$db").is_none());
            }
            let ty = backend.load_top_level_global_type("$db").unwrap();
            assert_eq!(ty.to_string(), "AppDb", "{imported_first}");
            assert!(backend.load_global_type("$db").is_none());
        }
    }

    #[test]
    fn a_chain_of_globals_each_assigned_the_next_types_every_link_in_either_order() {
        const LINKS: usize = 12;
        let dir = tempfile::tempdir().unwrap();
        let mut code = String::from("<?php\n");
        for link in 0..LINKS {
            let next = link + 1;
            code.push_str(&format!(
                "function set{link}() {{ global $g{link}, $g{next}; $g{link} = $g{next}; }}\n"
            ));
        }
        code.push_str(&format!(
            "function set{LINKS}() {{ global $g{LINKS}; $g{LINKS} = new Deepest(); }}\n"
        ));
        let chain = write_file_at(dir.path(), "chain.php", &code);
        for first in ["$g0", "$g3"] {
            let backend = Backend::new_test_with_workspace(dir.path().to_owned(), Vec::new());
            backend
                .symbols
                .rescan_global_tags(std::slice::from_ref(&chain));
            for name in [first, "$g0", "$g3"] {
                let ty = backend.load_global_type(name).unwrap().to_string();
                assert_eq!(ty, "Deepest", "{first} then {name}");
            }
        }
    }

    #[test]
    fn concurrent_reads_share_the_index_without_sharing_partial_answers() {
        let dir = tempfile::tempdir().unwrap();
        let boot = dir.path().join("boot.php");
        let script = dir.path().join("setup.php");
        write_file(
            &boot,
            "<?php function boot() { global $db; $db = new FromBoot(); }",
        );
        write_file(&script, "<?php $db = new FromSetup();");
        let backend = Backend::new_test_with_workspace(dir.path().to_owned(), Vec::new());
        backend.symbols.rescan_global_tags(&[boot, script]);
        let start = std::sync::Barrier::new(4);
        std::thread::scope(|threads| {
            for i in 0..4 {
                let backend = &backend;
                let start = &start;
                threads.spawn(move || {
                    start.wait();
                    if i % 2 == 0 {
                        assert_eq!(
                            backend
                                .load_top_level_global_type("$db")
                                .unwrap()
                                .to_string(),
                            "FromBoot"
                        );
                    } else {
                        let ty = backend.load_global_type("$db").unwrap().to_string();
                        assert!(ty.contains("FromBoot") && ty.contains("FromSetup"), "{ty}");
                    }
                });
            }
        });
    }
}
