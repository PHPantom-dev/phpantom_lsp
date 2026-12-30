//! The project files a command-line run has not parsed.
//!
//! `analyze src/Bound.php` parses that one file, but whether something uses
//! a private member of its class can depend on any file of the project.
//! Building the workspace index from inside the diagnostic pass would answer
//! that, and would also change what the files being diagnosed are judged by.
//! So the files of the rest of the project that may hold a closure are listed
//! once, with a filter of the words each contains, and a file that spells a name asked about is parsed without
//! being published (see [`crate::parser::UnpublishedFile`]).

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use crate::Backend;
use crate::atom::Atom;
use crate::parser::UnpublishedFile;

use super::packages::{WordFilter, is_word_byte, name_word_hash};

/// The files the run had not parsed when one of them was first asked for,
/// listed on that first request.
#[derive(Default)]
pub(crate) struct UnparsedFiles(OnceLock<Vec<UnparsedFile>>);

struct UnparsedFile {
    uri: String,
    path: PathBuf,
    words: WordFilter,
    /// The file's parse, made for the first name its words may contain.
    /// `None` when it accesses no member from inside a closure, so that only
    /// the files that can answer are held on to.
    parsed: OnceLock<Option<Arc<UnpublishedFile>>>,
}

/// Whether a closure or arrow function may be written in `content`: `fn` or
/// `function` with no name after it. Comments and strings are not told apart
/// from code, so a yes may be wrong.
fn may_hold_closure(content: &[u8]) -> bool {
    memchr::memchr2_iter(b'f', b'F', content).any(|at| {
        if at > 0 && is_word_byte(content[at - 1]) {
            return false;
        }
        let rest = &content[at..];
        let len = rest.iter().take_while(|&&byte| is_word_byte(byte)).count();
        let (word, after) = rest.split_at(len);
        (word.eq_ignore_ascii_case(b"fn") || word.eq_ignore_ascii_case(b"function"))
            && after
                .iter()
                .find(|&&byte| !byte.is_ascii_whitespace() && byte != b'&')
                // A comment may stand before the parameters.
                .is_some_and(|byte| matches!(byte, b'(' | b'/' | b'#'))
    })
}

impl Backend {
    /// The project files this run has not parsed in which a closure accesses
    /// a member spelled as one of `names`.
    ///
    /// Empty for a backend whose workspace index is, or will be, complete:
    /// there every project file is parsed.
    pub(crate) fn unparsed_files_accessing_members_in_closures(
        &self,
        names: &[Atom],
    ) -> Vec<(&str, Arc<UnpublishedFile>)> {
        if !self.skip_reference_index
            || self
                .workspace_index
                .indexed
                .load(std::sync::atomic::Ordering::Acquire)
        {
            return Vec::new();
        }
        let files = self.unparsed_files.0.get_or_init(|| {
            let files = self.unindexed_php_files();
            crate::parallel::map_indexed("unparsed-file-read", files.len(), |_, i| {
                let (uri, path) = &files[i];
                let content = crate::classmap_scanner::read_for_scan(path).ok()?;
                if !may_hold_closure(&content) {
                    return None;
                }
                Some(UnparsedFile {
                    uri: uri.clone(),
                    path: path.clone(),
                    words: WordFilter::build(&content),
                    parsed: OnceLock::new(),
                })
            })
            .into_iter()
            .map(|(_, file)| file)
            .collect()
        });
        // A name that is not a single word is looked for in every file.
        let hashes: Option<Vec<u64>> = names.iter().map(|name| name_word_hash(name)).collect();
        files
            .iter()
            .filter(|file| {
                hashes
                    .as_ref()
                    .is_none_or(|hashes| hashes.iter().any(|&hash| file.words.may_contain(hash)))
            })
            .filter_map(|file| {
                let parsed = file.parsed.get_or_init(|| {
                    let content = crate::util::read_php_source(&file.path)?;
                    let parsed = self.parse_unpublished(&file.uri, content)?;
                    parsed
                        .symbol_map
                        .accesses_any_in_closure()
                        .then(|| Arc::new(parsed))
                });
                let parsed = parsed.as_ref()?;
                names
                    .iter()
                    .any(|name| parsed.symbol_map.accesses_in_closure(name))
                    .then(|| (file.uri.as_str(), Arc::clone(parsed)))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::may_hold_closure;

    #[test]
    fn a_function_without_a_name_is_a_closure() {
        for closure in [
            "$f = function () {};",
            "$f = static function(int $a) {};",
            "$f = FUNCTION & ($a) {};",
            "$f = fn($a) => $a;",
            "$f = Fn &($a) => $a;",
            "$f = function /* why */ ($a) {};",
            "function named() {}\n$f = function\n() {};",
        ] {
            assert!(may_hold_closure(closure.as_bytes()), "{closure}");
        }
        for none in [
            "",
            "function named() {}",
            "function &named() {}",
            "class A { public function fnord() { $this->fn_(); call_fn(1); } }",
            "$function = 1; my_function(2);",
            "function",
        ] {
            assert!(!may_hold_closure(none.as_bytes()), "{none}");
        }
    }
}
