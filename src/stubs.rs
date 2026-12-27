//! Embedded PHP stub support (powered by JetBrains phpstorm-stubs).
//!
//! This module provides access to PHP standard library stubs (interfaces,
//! classes, and functions) that are embedded directly into the binary at
//! compile time.  The stubs come from the
//! [phpstorm-stubs](https://github.com/JetBrains/phpstorm-stubs) package.
//!
//! ## How it works
//!
//! 1. A `build.rs` script parses `PhpStormStubsMap.php` (the index file
//!    shipped with phpstorm-stubs) and generates `stub_map_generated.rs`
//!    containing:
//!    - `STUB_FILES`: an array of every PHP stub file, embedded via
//!      `include_str!`.
//!    - `STUB_CLASS_MAP`: a `(class_name, file_index)` array mapping
//!      class/interface/trait names to indices into `STUB_FILES`.
//!    - `STUB_FUNCTION_MAP`: the same for standalone functions.
//!    - `STUB_FILE_EXTENSIONS`: the extension directory of each file.
//!
//! 2. At `Backend` construction time, [`build_stub_class_index`] and
//!    [`build_stub_function_index`] convert the static arrays into
//!    `HashMap`s for O(1) lookup.
//!
//! 3. `find_or_load_class` (in `resolution/classes.rs`) consults the class
//!    index for built-in names ahead of the classmap, and for everything
//!    else as a final fallback after the `uri_classes_index` and PSR-4
//!    resolution.  The stub PHP source is parsed lazily on first access and
//!    cached in the `uri_classes_index` under a [`STUB_URI_PREFIX`] URI so
//!    subsequent lookups are free.
//!
//! ## Updating stubs
//!
//! Delete the `stubs/` directory and rebuild. The `build.rs` script will
//! automatically fetch the latest release from GitHub, re-read the map
//! file and re-embed everything.

use crate::ci_map::CiMap;
use crate::stub_tags;
pub use crate::stub_tags::StubSymbolKind;
use crate::types::PhpVersion;
use std::collections::{HashMap, HashSet};

/// The version tags of one embedded stub file, as
/// [`stub_tags::removed_declarations`] and
/// [`stub_tags::since_declarations`] read them at build time.
pub(crate) struct StubFileTags {
    removed: &'static [(StubSymbolKind, &'static str, PhpVersion)],
    since: &'static [(Option<StubSymbolKind>, &'static str, PhpVersion)],
}

/// The class headers of one embedded stub file, as
/// [`crate::classmap_scanner::find_class_headers`] reads them at build
/// time: each class-like with its parents, and the method names.
pub(crate) struct StubFileHeaders {
    pub classes: &'static [(&'static str, &'static [&'static str])],
    pub methods: &'static [&'static str],
}

// Pull in the generated static arrays.
include!(concat!(env!("OUT_DIR"), "/stub_map_generated.rs"));

/// The index into [`STUB_FILES`] of `content`, when it is an embedded
/// file.  Recognised by its address, since every caller hands the embedded
/// `&'static str` on unchanged.
fn embedded_file_index(content: &str) -> Option<usize> {
    STUB_FILES.iter().position(|file| {
        std::ptr::eq(file.as_ptr(), content.as_ptr()) && file.len() == content.len()
    })
}

/// The class headers of `content`, read at build time, when it is an
/// embedded stub file.
pub(crate) fn embedded_stub_headers(content: &str) -> Option<&'static StubFileHeaders> {
    embedded_file_index(content).map(|i| &STUB_FILE_HEADERS[i])
}

/// The phpstorm-stubs version that was embedded at build time.
///
/// Set by `build.rs` via `cargo:rustc-env`.  Contains the pinned commit
/// (e.g. `"master@2049ca3cfa"`), `"external"` when the stubs came from
/// `PHPANTOM_STUBS_DIR`, or `"none"` when the `offline-stubs` feature
/// built without them.
pub const STUBS_VERSION: &str = env!("PHPANTOM_STUBS_VERSION");

/// Warning shown when the binary embeds no stubs, so a broken package
/// says why everything built in is reported as unknown.
pub(crate) const MISSING_STUBS_WARNING: &str = "PHPantom was built without the PHP standard library stubs, so every built-in function, class, and constant is reported as unknown. Rebuild it with network access, or with PHPANTOM_STUBS_DIR pointing at phpstorm-stubs.";

/// Whether the binary was built with the phpstorm-stubs embedded.
pub(crate) fn has_embedded_stubs() -> bool {
    !STUB_FILES.is_empty()
}

/// Whether the embedded stubs declare a class, interface, trait or enum
/// named `fqn`, which makes it built into PHP rather than user code.
pub(crate) fn is_embedded_stub_class(fqn: &str) -> bool {
    let fqn = fqn.strip_prefix('\\').unwrap_or(fqn);
    STUB_CLASS_MAP
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case(fqn))
}

/// URI prefix an embedded class or constant stub is cached under, as in
/// `phpantom-stub://PDO` or `phpantom-stub://const/PHP_EOL`.
pub(crate) const STUB_URI_PREFIX: &str = "phpantom-stub://";

/// URI prefix the functions and classes of an embedded function stub file
/// are cached under, as in `phpantom-stub-fn://array_map`.
pub(crate) const STUB_FUNCTION_URI_PREFIX: &str = "phpantom-stub-fn://";

/// Whether `uri` names a stub embedded in the binary rather than a file.
///
/// These are the declarations [`crate::stub_patches`] corrects.
pub(crate) fn is_embedded_stub_uri(uri: &str) -> bool {
    uri.starts_with(STUB_URI_PREFIX) || uri.starts_with(STUB_FUNCTION_URI_PREFIX)
}

/// Whether `uri` names a stub, from whichever source, rather than project
/// or library code.
///
/// A stub describes declarations nobody runs, so it is never analysed,
/// searched for references, or edited.
pub(crate) fn is_stub_uri(uri: &str) -> bool {
    is_embedded_stub_uri(uri)
}

/// Whether the class `fqn` is one of PHP's own, described by an embedded
/// stub rather than declared in the project.
///
/// A stub class, once loaded, is indexed under its stub URI, and a project
/// declaration of the same name (a polyfill) shadows the stub.
pub(crate) fn is_builtin_class(backend: &crate::Backend, fqn: &str) -> bool {
    match backend.symbols.fqn_uri_index.read().get(fqn) {
        Some(uri) => is_stub_uri(uri),
        None => backend.stub_index.read().contains_key(fqn),
    }
}

/// Extensions whose phpstorm-stubs directory describes code shipped with
/// php-src (the engine, its SAPIs, and every extension bundled with it,
/// including ones since moved to PECL).
///
/// Their parameter names are fixed by the PHP version, which the stubs
/// track.  Every other directory stubs a separately released extension
/// whose parameter names change from one of its own releases to the next
/// (the `RedisSentinel` constructor took `$options_or_host` in redis 5 and
/// `$options` in 6), so the stub cannot be trusted to name them right for
/// the version a project runs.
const BUNDLED_EXTENSIONS: &[&str] = &[
    "apache",
    "bcmath",
    "bz2",
    "calendar",
    "com_dotnet",
    "core",
    "ctype",
    "curl",
    "date",
    "dba",
    "dom",
    "enchant",
    "exif",
    "ffi",
    "fileinfo",
    "filter",
    "fpm",
    "ftp",
    "gd",
    "gettext",
    "gmp",
    "hash",
    "iconv",
    "imap",
    "intl",
    "json",
    "ldap",
    "libxml",
    "litespeed",
    "mbstring",
    "mysqli",
    "oci8",
    "odbc",
    "openssl",
    "pcntl",
    "pcre",
    "pdo",
    "pgsql",
    "phar",
    "phpdbg",
    "posix",
    "pspell",
    "random",
    "readline",
    "reflection",
    "session",
    "shmop",
    "simplexml",
    "snmp",
    "soap",
    "sockets",
    "sodium",
    "spl",
    "sqlite3",
    "standard",
    "sysvmsg",
    "sysvsem",
    "sysvshm",
    "tidy",
    "tokenizer",
    "uri",
    "xml",
    "xmlreader",
    "xmlwriter",
    "xsl",
    "zend opcache",
    "zip",
    "zlib",
];

/// Whether `content`, parsed under `uri`, is the phpstorm-stubs file of an
/// extension php-src does not ship (see [`BUNDLED_EXTENSIONS`]).
///
/// An embedded file is recognised by its address, since every caller hands
/// the embedded `&'static str` on unchanged; a checkout under a stub path
/// by the directory its file sits in.
pub(crate) fn is_unbundled_extension_stub(uri: &str, content: &str) -> bool {
    let extension = embedded_file_index(content)
        .map(|i| STUB_FILE_EXTENSIONS[i])
        .or_else(|| {
            if is_embedded_stub_uri(uri) {
                return None;
            }
            let mut segments = uri.rsplit('/');
            segments.next();
            segments.next()
        });
    extension.is_some_and(|ext| !is_bundled_extension(ext))
}

fn is_bundled_extension(extension: &str) -> bool {
    let extension = extension.replace("%20", " ");
    BUNDLED_EXTENSIONS
        .iter()
        .any(|bundled| bundled.eq_ignore_ascii_case(&extension))
}

/// Whether `content` is the embedded phpstorm-stubs file of an extension
/// php-src ships, recognised by its address like in
/// [`is_unbundled_extension_stub`].
///
/// Only there does an `@since` tag name the PHP version a declaration was
/// added in.  An unbundled extension's stub tags the extension's own
/// releases, and any other stub (a library's, WordPress') its own.
pub(crate) fn is_bundled_extension_stub_file(content: &str) -> bool {
    embedded_file_index(content).is_some_and(|i| is_bundled_extension(STUB_FILE_EXTENSIONS[i]))
}

/// Build a lookup table mapping class/interface/trait short names to their
/// embedded PHP source code.
///
/// Called once during `Backend` construction.  The returned map is stored
/// on the backend and consulted by `find_or_load_class` as a final
/// fallback after the `uri_classes_index` and PSR-4 resolution.
pub fn build_stub_class_index() -> HashMap<&'static str, &'static str> {
    STUB_CLASS_MAP
        .iter()
        .map(|&(name, idx)| (name, STUB_FILES[idx]))
        .collect()
}

/// Build a lookup table mapping function names to their embedded PHP
/// source code.
///
/// This covers both unqualified names (e.g. `"array_map"`) and
/// namespace-qualified names (e.g. `"Brotli\\compress"`).
///
/// Called once during `Backend` construction.  The returned map can be
/// consulted when resolving standalone function calls to provide return
/// type information from stubs.
pub fn build_stub_function_index() -> HashMap<&'static str, &'static str> {
    STUB_FUNCTION_MAP
        .iter()
        .map(|&(name, idx)| (name, STUB_FILES[idx]))
        .collect()
}

/// Short names of the declarations in one stub file whose docblock marks
/// them `@removed` at or before a given PHP version.
#[derive(Debug, Default)]
pub struct RemovedStubNames<'a> {
    pub functions: HashSet<&'a str>,
    pub classes: HashSet<&'a str>,
    pub constants: HashSet<&'a str>,
}

impl RemovedStubNames<'_> {
    /// Whether the symbol `name` (qualified or not) of the given kind is
    /// among the removed declarations.
    pub fn contains(&self, kind: StubSymbolKind, name: &str) -> bool {
        let short = name.rsplit('\\').next().unwrap_or(name);
        match kind {
            StubSymbolKind::Function => self.functions.contains(short),
            StubSymbolKind::Class => self.classes.contains(short),
            StubSymbolKind::Constant => self.constants.contains(short),
        }
    }

    fn is_empty(&self) -> bool {
        self.functions.is_empty() && self.classes.is_empty() && self.constants.is_empty()
    }
}

/// Collect every declaration in a stub file that has been `@removed` at
/// or before `php_version`.
///
/// Each `@removed` docblock is attributed to the first declaration
/// (`function`, `class`, `interface`, `trait`, `enum`, `const`, or
/// `define(`) that follows it before the next docblock opens.  An embedded
/// file's tags were read at build time.  Returns `None` when nothing in
/// the file is removed, which is the case for most stub files.
pub fn removed_stub_names(source: &str, php_version: PhpVersion) -> Option<RemovedStubNames<'_>> {
    fn collect<'a>(
        declarations: impl IntoIterator<Item = (StubSymbolKind, &'a str, PhpVersion)>,
        php_version: PhpVersion,
    ) -> Option<RemovedStubNames<'a>> {
        let mut names = RemovedStubNames::default();
        for (kind, name, removed) in declarations {
            if php_version < removed {
                continue;
            }
            match kind {
                StubSymbolKind::Function => names.functions.insert(name),
                StubSymbolKind::Class => names.classes.insert(name),
                StubSymbolKind::Constant => names.constants.insert(name),
            };
        }
        (!names.is_empty()).then_some(names)
    }
    match embedded_file_index(source) {
        Some(i) => collect(STUB_FILE_TAGS[i].removed.iter().copied(), php_version),
        None => collect(stub_tags::removed_declarations(source), php_version),
    }
}

/// Short names of the declarations in one stub file that were added in a
/// PHP version newer than a given one, each with that version.
#[derive(Debug, Default)]
pub struct NewerStubNames<'a> {
    pub functions: HashMap<&'a str, PhpVersion>,
    pub classes: HashMap<&'a str, PhpVersion>,
    pub constants: HashMap<&'a str, PhpVersion>,
    /// The names of the newer methods and class constants, whatever class
    /// declares them.  Also holds a method that only changed its signature.
    pub members: HashSet<&'a str>,
}

impl NewerStubNames<'_> {
    /// The version the symbol `name` (qualified or not) of the given kind
    /// was added in, when it is among the newer declarations.
    pub fn get(&self, kind: StubSymbolKind, name: &str) -> Option<PhpVersion> {
        let short = name.rsplit('\\').next().unwrap_or(name);
        match kind {
            StubSymbolKind::Function => self.functions.get(short),
            StubSymbolKind::Class => self.classes.get(short),
            StubSymbolKind::Constant => self.constants.get(short),
        }
        .copied()
    }
}

/// The stub index entries `Backend::set_php_version` filtered out because
/// the target PHP version no longer has them, kept so that a later
/// version change can put them back.  Holds only the removed built-ins,
/// a small share of each index.
#[derive(Debug, Default)]
pub struct RemovedStubEntries {
    pub functions: Vec<(String, &'static str)>,
    pub classes: Vec<(String, &'static str)>,
    pub constants: Vec<(&'static str, &'static str)>,
}

/// The built-ins of the stub indices that a project's PHP version does not
/// have yet, keyed the way each index is, with the version that added
/// each.  Built from [`newer_stub_names`] by `Backend::set_php_version`.
#[derive(Debug, Default)]
pub struct NewerStubSymbols {
    pub functions: CiMap<PhpVersion>,
    pub classes: CiMap<PhpVersion>,
    pub constants: HashMap<&'static str, PhpVersion>,
    /// The names of the newer methods and class constants, lowercased: a
    /// member access that names none of them cannot use one.
    pub members: HashSet<String>,
}

impl NewerStubSymbols {
    /// The version that added the built-in `name` of the given kind, when
    /// the target does not have it yet.
    pub fn get(&self, kind: StubSymbolKind, name: &str) -> Option<PhpVersion> {
        let name = name.strip_prefix('\\').unwrap_or(name);
        match kind {
            StubSymbolKind::Function => self.functions.get(name),
            StubSymbolKind::Class => self.classes.get(name),
            StubSymbolKind::Constant => self.constants.get(name),
        }
        .copied()
    }

    /// Whether the target PHP version has every built-in.
    pub fn is_empty(&self) -> bool {
        self.functions.is_empty()
            && self.classes.is_empty()
            && self.constants.is_empty()
            && self.members.is_empty()
    }

    /// Whether some built-in class has a method or constant named `name`
    /// that the target PHP version does not have yet.
    pub fn has_member_named(&self, name: &str) -> bool {
        !self.members.is_empty() && self.members.contains(&name.to_ascii_lowercase())
    }
}

/// Collect every declaration in a stub file whose `@since` tag or
/// `#[PhpStormStubsElementAvailable]` range names a PHP version newer than
/// `php_version` as the one that added it.
///
/// Attributed like [`removed_stub_names`], and read at build time for an
/// embedded file the same way.  Only meaningful for the stub of a bundled
/// extension (see [`is_bundled_extension_stub_file`]).  Returns `None`
/// when nothing in the file is newer.
pub fn newer_stub_names(source: &str, php_version: PhpVersion) -> Option<NewerStubNames<'_>> {
    fn collect<'a>(
        declarations: impl IntoIterator<Item = (Option<StubSymbolKind>, &'a str, PhpVersion)>,
        php_version: PhpVersion,
    ) -> Option<NewerStubNames<'a>> {
        let mut names = NewerStubNames::default();
        for (kind, name, since) in declarations {
            if since <= php_version {
                continue;
            }
            let map = match kind {
                Some(StubSymbolKind::Function) => &mut names.functions,
                Some(StubSymbolKind::Class) => &mut names.classes,
                Some(StubSymbolKind::Constant) => &mut names.constants,
                None => {
                    names.members.insert(name);
                    continue;
                }
            };
            map.entry(name).or_insert(since);
        }
        let empty = names.functions.is_empty()
            && names.classes.is_empty()
            && names.constants.is_empty()
            && names.members.is_empty();
        (!empty).then_some(names)
    }
    match embedded_file_index(source) {
        Some(i) => collect(STUB_FILE_TAGS[i].since.iter().copied(), php_version),
        None => collect(stub_tags::since_declarations(source), php_version),
    }
}

/// Build a lookup table mapping constant names to their embedded PHP
/// source code.
///
/// This covers both unqualified names (e.g. `"PHP_EOL"`) and
/// namespace-qualified names (e.g. `"CURL\\CURLOPT_URL"`).
///
/// Called once during `Backend` construction.  The returned map can be
/// consulted when resolving standalone constant references to provide
/// type and value information from stubs.
pub fn build_stub_constant_index() -> HashMap<&'static str, &'static str> {
    STUB_CONSTANT_MAP
        .iter()
        .map(|&(name, idx)| (name, STUB_FILES[idx]))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use PhpVersion;

    const PHP_7_1: PhpVersion = PhpVersion { major: 7, minor: 1 };
    const PHP_7_2: PhpVersion = PhpVersion { major: 7, minor: 2 };
    const PHP_7_4: PhpVersion = PhpVersion { major: 7, minor: 4 };
    const PHP_8_0: PhpVersion = PhpVersion { major: 8, minor: 0 };
    const PHP_8_4: PhpVersion = PhpVersion { major: 8, minor: 4 };

    fn removed_constants(source: &str, version: PhpVersion) -> Vec<&str> {
        let mut names: Vec<&str> = removed_stub_names(source, version)
            .map(|n| n.constants.into_iter().collect())
            .unwrap_or_default();
        names.sort_unstable();
        names
    }

    #[test]
    fn constant_removed_single_quote() {
        let source = r#"<?php
/**
 * @deprecated 7.1
 * @removed 7.2
 */
define('MCRYPT_ENCRYPT', 0);
"#;
        assert_eq!(removed_constants(source, PHP_7_2), ["MCRYPT_ENCRYPT"]);
        assert_eq!(removed_constants(source, PHP_8_0), ["MCRYPT_ENCRYPT"]);
        assert!(removed_stub_names(source, PHP_7_1).is_none());
    }

    #[test]
    fn constant_removed_double_quote() {
        let source = "<?php\n/**\n * @removed 8.0\n */\ndefine(\"OLD_CONST\", 1);\n";
        assert_eq!(removed_constants(source, PHP_8_0), ["OLD_CONST"]);
        assert!(removed_stub_names(source, PHP_7_4).is_none());
    }

    #[test]
    fn constant_not_removed() {
        let source =
            "<?php\n/**\n * @return int\n */\ndefine('PHP_INT_MAX', 9223372036854775807);\n";
        assert!(removed_stub_names(source, PHP_8_4).is_none());
    }

    #[test]
    fn constant_no_removed_tag_in_file() {
        let source = "<?php\ndefine('SOME_CONST', 42);\n";
        assert!(removed_stub_names(source, PHP_8_4).is_none());
    }

    #[test]
    fn undocumented_constant_does_not_inherit_previous_docblock() {
        let source = "<?php\n/**\n * @removed 8.0\n */\ndefine('ASSERT_QUIET_EVAL', 5);\ndefine('ASSERT_EXCEPTION', 5);\n";
        assert_eq!(removed_constants(source, PHP_8_0), ["ASSERT_QUIET_EVAL"]);
    }

    #[test]
    fn function_removed_basic() {
        let source = "<?php\n/**\n * @removed 7.2\n */\nfunction mcrypt_encrypt() {}\n";
        let names = removed_stub_names(source, PHP_7_2).unwrap();
        assert!(names.functions.contains("mcrypt_encrypt"));
        assert!(removed_stub_names(source, PHP_7_1).is_none());
    }

    #[test]
    fn function_removed_after_attribute() {
        let source =
            "<?php\n/**\n * @removed 8.0\n */\n#[Pure]\nfunction &each(array &$array) {}\n";
        let names = removed_stub_names(source, PHP_8_0).unwrap();
        assert!(names.functions.contains("each"));
    }

    #[test]
    fn class_removed_basic() {
        let source = "<?php\n/**\n * @removed 8.0\n */\nclass OldClass {}\n";
        let names = removed_stub_names(source, PHP_8_0).unwrap();
        assert!(names.classes.contains("OldClass"));
        assert!(removed_stub_names(source, PHP_7_4).is_none());
    }

    #[test]
    fn newer_function_class_and_constant() {
        let source = "<?php\n/**\n * @since 8.0\n */\n#[Pure]\nfunction str_contains() {}\n\
                      /**\n * @since 8.4\n */\nenum RoundingMode {}\n\
                      /**\n * @since 8.1\n */\ndefine('MYSQLI_REFRESH_REPLICA', 64);\n\
                      /**\n * @since 5.3\n */\nfunction old() {}\n";
        let names = newer_stub_names(source, PHP_7_4).unwrap();
        assert_eq!(
            names.get(StubSymbolKind::Function, "str_contains"),
            Some(PHP_8_0)
        );
        assert_eq!(
            names.get(StubSymbolKind::Class, "RoundingMode"),
            Some(PhpVersion::new(8, 4))
        );
        assert_eq!(
            names.get(StubSymbolKind::Constant, "MYSQLI_REFRESH_REPLICA"),
            Some(PhpVersion::new(8, 1))
        );
        assert_eq!(names.get(StubSymbolKind::Function, "old"), None);
        assert!(newer_stub_names(source, PhpVersion::new(8, 4)).is_none());
    }

    #[test]
    fn newer_member_is_not_a_function() {
        let source = "<?php\nclass DateTime {\n    /**\n     * @since 8.0\n     */\n    \
                      public static function createFromInterface($object) {}\n\
                      /**\n * @since 8.3\n */\n    final public const int ATOM = 1;\n\
                      /** @since 8.4 */\n    case HalfEven;\n}\n\
                      function createFromInterface() {}\n";
        let names = newer_stub_names(source, PHP_7_4).unwrap();
        assert!(names.functions.is_empty());
        assert!(names.constants.is_empty());
        let mut members: Vec<_> = names.members.into_iter().collect();
        members.sort_unstable();
        assert_eq!(members, ["ATOM", "HalfEven", "createFromInterface"]);
    }

    #[test]
    fn availability_range_says_what_is_newer() {
        let source = r#"<?php
use JetBrains\PhpStorm\Internal\PhpStormStubsElementAvailable as Available;
/** Added. */
#[Available('8.1')]
#[TypeAware(['8.0' => 'a]b'], default: '')]
function added() {}
#[Available(from: "8.0")]
function changed() {}
#[Available(from: '5.3', to: '7.4')]
function changed() {}
function unmarked() {}
#[Available(from: '8.0')]
function unmarked($a) {}
#[Available(to: '7.4')]
function gone() {}
function parameter(
    #[Available(from: '8.0')]
    $a,
) {}
function after() {}
class A {
    #[Pure, Available(from: '8.2')]
    public static function method(): void {}
    public function added() {}
}
"#;
        let names = newer_stub_names(source, PHP_7_4).unwrap();
        let functions: Vec<_> = names.functions.into_iter().collect();
        assert_eq!(functions, [("added", PhpVersion::new(8, 1))]);
        let members: Vec<_> = names.members.into_iter().collect();
        assert_eq!(members, ["method"]);
        assert!(newer_stub_names(source, PhpVersion::new(8, 2)).is_none());
    }

    #[test]
    fn extension_version_is_not_newer() {
        let source = "<?php\n/**\n * @since PECL rrd >= 0.9.0\n */\nfunction rrd_create() {}\n\
                      /**\n * @since 9.8\n */\nfunction newrelic_x() {}\n";
        let names = newer_stub_names(source, PHP_7_4).unwrap();
        assert_eq!(names.get(StubSymbolKind::Function, "rrd_create"), None);
        // A version above any PHP release still reads as one; only the
        // stub of a bundled extension is scanned for that reason.
        assert!(names.get(StubSymbolKind::Function, "newrelic_x").is_some());
    }

    #[test]
    fn docblock_without_declaration_is_ignored() {
        let source = "<?php\n/**\n * @removed 7.0\n */\n\n/**\n * Kept.\n */\nfunction kept() {}\n";
        assert!(removed_stub_names(source, PHP_8_0).is_none());
    }

    #[test]
    fn build_time_tables_match_runtime_scans() {
        for (i, source) in STUB_FILES.iter().enumerate() {
            let tags = &STUB_FILE_TAGS[i];
            assert_eq!(
                tags.removed,
                stub_tags::removed_declarations(source).as_slice(),
                "@removed tags of stub file {i}"
            );
            assert_eq!(
                tags.since,
                stub_tags::since_declarations(source).as_slice(),
                "@since tags of stub file {i}"
            );

            let scanned = crate::classmap_scanner::find_class_headers(source.as_bytes());
            let headers = &STUB_FILE_HEADERS[i];
            let classes: Vec<(&str, Vec<&str>)> = scanned
                .classes
                .iter()
                .map(|c| {
                    (
                        c.fqn.as_str(),
                        c.parents.iter().map(String::as_str).collect(),
                    )
                })
                .collect();
            let generated: Vec<(&str, Vec<&str>)> = headers
                .classes
                .iter()
                .map(|&(fqn, parents)| (fqn, parents.to_vec()))
                .collect();
            assert_eq!(generated, classes, "class headers of stub file {i}");
            let mut methods: Vec<&str> = scanned.methods.iter().map(String::as_str).collect();
            methods.sort_unstable();
            methods.dedup();
            assert_eq!(
                headers.methods,
                methods.as_slice(),
                "methods of stub file {i}"
            );
        }
    }
}
