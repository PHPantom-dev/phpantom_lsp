//! The type the `@global` tags of library and project code give a global
//! variable, which a `global $x;` with no type of its own takes.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::Backend;
use crate::names::qualify_written_type_names;
use crate::php_type::PhpType;
use crate::text_scan::NamespaceDecls;

impl Backend {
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

    /// The `@global` tag type of every documented global `content`
    /// names, each once, for a file's top level, which is global scope.
    ///
    /// Only names a tag documents are looked up, so a project that
    /// documents no globals pays one check of an empty index.
    pub(crate) fn top_level_global_tag_types(&self, content: &str) -> Vec<(String, PhpType)> {
        let names: Vec<String> = {
            let tags = self.symbols.global_tags.read();
            if tags.is_empty() {
                return Vec::new();
            }
            let mut names: Vec<String> = Vec::new();
            for name in variable_names(content) {
                if tags.files(name).is_some() && !names.iter().any(|seen| seen == name) {
                    names.push(name.to_owned());
                }
            }
            names
        };
        names
            .into_iter()
            .filter_map(|name| {
                let php_type = self.load_global_tag_type(&name)?;
                Some((name, php_type))
            })
            .collect()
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
