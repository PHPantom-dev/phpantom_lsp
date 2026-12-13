//! Looking up a global constant, the constant counterpart of
//! [`Backend::find_or_load_class`] and [`Backend::find_or_load_function`].
//!
//! Resolves a constant through the parsed defines, the autoload constant
//! index, known autoload files, and finally the embedded PHP stubs,
//! lazily parsing files as needed.

use crate::Backend;
use crate::php_type::PhpType;
use crate::types::{DefineInfo, PhpVersion};

use super::inflight::InflightGuard;

/// How far [`Backend::find_or_load_define`] looks for a declaration.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum DefineSearch {
    /// The parsed defines, and the one file the autoload constant index
    /// names for each candidate.
    Indexed,
    /// Those, then every known autoload file not parsed yet, for a
    /// `define()` the byte-level scan skipped inside an
    /// `if (!defined(…))` guard.
    Exhaustive,
}

/// Where [`Backend::find_constant`] found the constant a name means.
enum FoundConstant<T> {
    /// A predefined constant that describes the PHP build, with its value
    /// when the configured version fixes it.
    Environment(Option<String>),
    /// A `define()` or `const` in project, vendor or stub-path code, with
    /// what the caller read from it.
    Declared(T),
    /// A built-in constant from the embedded stubs, with the stub's source.
    Embedded(&'static str),
}

impl Backend {
    /// Find the `define()` or top-level `const` declaring one of
    /// `candidates` in project or vendor code, and return what `read`
    /// takes from it.
    ///
    /// The candidates are names in the order PHP would try them (see
    /// [`Self::lookup_global_constant_candidates`]), and the first one
    /// declared wins.  Each is looked for wherever that is cheap
    /// ([`Self::find_indexed_define`]) before the next.  Only with
    /// [`DefineSearch::Exhaustive`], and only once no candidate turned up,
    /// are the remaining autoload files parsed
    /// ([`Self::scan_autoload_files_for_define`]).  The embedded stubs are
    /// not searched: what they declare has no file a declaration can be
    /// read back out of.
    pub(crate) fn find_or_load_define<T>(
        &self,
        candidates: &[&str],
        search: DefineSearch,
        read: impl Fn(&DefineInfo) -> T,
    ) -> Option<T> {
        if let Some(found) = candidates
            .iter()
            .find_map(|name| self.find_indexed_define(name, &read))
        {
            return Some(found);
        }
        if search == DefineSearch::Indexed {
            return None;
        }
        self.scan_autoload_files_for_define(candidates, &read)
            .map(|(_, found)| found)
    }

    /// The declaration of `name` wherever it costs a map probe or one
    /// targeted file parse to find, searched in order:
    /// 1. The stub paths, whose declaration wins over every other.
    /// 2. `global_defines`, the constants already parsed.
    /// 3. `autoload_constant_index`, the file the byte-level scan found the
    ///    constant in, parsed now.
    fn find_indexed_define<T>(&self, name: &str, read: &impl Fn(&DefineInfo) -> T) -> Option<T> {
        if let Some(found) = self.load_external_stub_define(std::slice::from_ref(&name), read) {
            return Some(found);
        }
        if let Some(found) = self.symbols.global_defines.read().get(name).map(read) {
            return Some(found);
        }
        let path = self
            .symbols
            .autoload_constant_index
            .read()
            .get(name)
            .cloned()?;
        let content = crate::util::read_php_source(&path)?;
        self.update_ast(&crate::util::path_to_uri(&path), &content);
        self.symbols.global_defines.read().get(name).map(read)
    }

    /// Parse the known autoload files not parsed yet, one at a time, until
    /// one declares a candidate, for a `define()` the byte-level scan
    /// skipped inside an `if (!defined(…))` guard.
    ///
    /// Each file is parsed at most once: later lookups find what it
    /// declares in `global_defines`.
    fn scan_autoload_files_for_define<'c, T>(
        &self,
        candidates: &[&'c str],
        read: &impl Fn(&DefineInfo) -> T,
    ) -> Option<(&'c str, T)> {
        let paths = self.symbols.autoload_file_paths.read().clone();
        for path in &paths {
            let uri = crate::util::path_to_uri(path);
            if self.parsed_uris.read().contains(&uri) {
                continue;
            }
            if let Some(content) = crate::util::read_php_source(path) {
                self.update_ast(&uri, &content);
                let defines = self.symbols.global_defines.read();
                if let Some(found) = candidates
                    .iter()
                    .find_map(|&name| defines.get(name).map(|info| (name, read(info))))
                {
                    return Some(found);
                }
            }
        }
        None
    }

    /// Which of `candidates` a constant reference names, and where that
    /// constant is declared.
    ///
    /// The candidates are names in the order PHP tries them, and the first
    /// one declared wins.  Each is looked for wherever that is cheap (a
    /// predefined constant, then [`Self::find_indexed_define`]) before the
    /// next.  Only once none turned up are the autoload files parsed, with
    /// [`DefineSearch::Exhaustive`], and the embedded stubs come last.
    fn find_constant<'c, T>(
        &self,
        candidates: &[&'c str],
        search: DefineSearch,
        read: impl Fn(&DefineInfo) -> T,
    ) -> Option<(&'c str, FoundConstant<T>)> {
        for &name in candidates {
            if let Some(value) = self.environment_constant(name) {
                return Some((name, FoundConstant::Environment(value)));
            }
            if let Some(found) = self.find_indexed_define(name, &read) {
                return Some((name, FoundConstant::Declared(found)));
            }
        }
        if search == DefineSearch::Exhaustive
            && let Some((name, found)) = self.scan_autoload_files_for_define(candidates, &read)
        {
            return Some((name, FoundConstant::Declared(found)));
        }
        let stubs = self.stub_constant_index.read();
        candidates
            .iter()
            .find_map(|&name| Some((name, FoundConstant::Embedded(stubs.get(name)?))))
    }

    /// Look up a global constant by name, returning its value if found.
    ///
    /// Searches project and vendor code the way
    /// [`Self::find_or_load_define`] does, exhaustively, then
    /// `stub_constant_index` (built-in PHP constants from stubs), lazily
    /// loading the stub file's constants into `global_defines` and
    /// re-checking.
    ///
    /// Returns `Some(Some(val))` when the constant exists with a known
    /// value, `Some(None)` when it exists but the value is unknown, and
    /// `None` when the constant was not found at all.
    ///
    /// A fully-qualified reference (`\PATHINFO_ALL`, written that way inside a
    /// namespace to skip the fallback lookup) names the same constant as the
    /// bare form, so the leading separator is dropped before searching.
    pub(crate) fn lookup_global_constant(&self, name: &str) -> Option<Option<String>> {
        self.lookup_global_constant_candidates(&[name.strip_prefix('\\').unwrap_or(name)])
    }

    /// [`Self::lookup_global_constant`] for `name` written in `namespace`
    /// with no imports in force, as in a class constant's initializer read
    /// from another file: an unqualified name is that namespace's constant
    /// when one is declared and the global one otherwise.
    pub(crate) fn lookup_constant_written_in(
        &self,
        name: &str,
        namespace: Option<&str>,
    ) -> Option<Option<String>> {
        match namespace {
            Some(namespace) if !name.contains('\\') => {
                let namespaced = format!("{namespace}\\{name}");
                self.lookup_global_constant_candidates(&[&namespaced, name])
            }
            _ => self.lookup_global_constant(name),
        }
    }

    /// [`Self::lookup_global_constant`] over a list of candidate names, in
    /// the order PHP would try them.
    ///
    /// A constant is indexed under its fully-qualified name, and the name a
    /// reference writes rarely is one: an unqualified `FOO` inside
    /// `namespace App` means `App\FOO` if that exists and global `FOO`
    /// otherwise, and a qualified `Config\FOO` means whatever the file's
    /// `use` table makes of `Config`.  Callers build the candidates with
    /// [`Backend::resolve_constant_name_at`](crate::Backend), which is what
    /// knows the file.
    ///
    /// The first candidate that is declared wins.  Each is looked for
    /// wherever that is cheap before the next, and only the parse of every
    /// autoload file waits until none turned up, so a bare name that exists
    /// globally is never paid for with a full autoload parse looking for
    /// the namespaced spelling.
    pub(crate) fn lookup_global_constant_candidates(
        &self,
        candidates: &[&str],
    ) -> Option<Option<String>> {
        self.lookup_constant_candidates(candidates, DefineSearch::Exhaustive)
    }

    /// [`Self::lookup_global_constant_candidates`], with project and vendor
    /// code searched as `search` says.
    fn lookup_constant_candidates(
        &self,
        candidates: &[&str],
        search: DefineSearch,
    ) -> Option<Option<String>> {
        let (name, found) = self.find_constant(candidates, search, |info| {
            (info.value.clone(), info.namespace)
        })?;
        Some(match found {
            // The stubs record the PHP build they were generated on
            // (`PHP_VERSION_ID` 50306, `PHP_OS` "Linux"); the one the project
            // runs on is the configured version, down to the minor, on any
            // platform.
            FoundConstant::Environment(value) => value,
            FoundConstant::Declared((Some(value), Some(namespace))) => {
                Some(self.qualify_value_constants(value, &namespace))
            }
            FoundConstant::Declared((value, _)) => value,
            // Loading the stub puts its constants in `global_defines`.  One
            // the stub index lists exists even when its value is unknown.
            FoundConstant::Embedded(source) => {
                self.load_stub_constants(name, source);
                self.symbols
                    .global_defines
                    .read()
                    .get(name)
                    .and_then(|info| info.value.clone())
            }
        })
    }

    /// Publish the constants of `source`, the embedded stub file that
    /// declares the constant `name`, sharing the work with any thread
    /// already loading it.
    ///
    /// The file's classes and functions are left to their own lookups: a
    /// class lookup may already have published them under the class's stub
    /// URI, and publishing them again under this one would make every
    /// class the file declares look redeclared, evicting everything
    /// resolved against it.
    fn load_stub_constants(&self, name: &str, source: &'static str) {
        let uri = format!("{}const/{}", crate::stubs::STUB_URI_PREFIX, name);
        if !self.parse_inflight.try_claim(&uri) {
            self.parse_inflight.wait_until_released(&uri);
            return;
        }
        let _guard = InflightGuard {
            inflight: &self.parse_inflight,
            uri: uri.clone(),
        };
        // Loaded by another thread between this one's miss and its claim.
        if self.symbols.global_defines.read().contains_key(name) {
            return;
        }
        let defines = self.parse_stub_defines(&uri, source);
        self.publish_stub_defines(&uri, defines);
    }

    /// `value`, a constant's initializer written in `namespace`, with each
    /// unqualified constant it names spelled fully qualified as the one PHP
    /// reads: the namespace's own when it is declared, the global one
    /// otherwise.
    ///
    /// Whoever reads the value has a namespace of its own, or none, so the
    /// choice is made here, where the one it was written in is known.
    fn qualify_value_constants(&self, value: String, namespace: &str) -> String {
        crate::parser::qualify_unqualified_constant_names(&value, |name| {
            let namespaced = format!("{namespace}\\{name}");
            self.declared_constant_name(&[&namespaced, name])
                .map(str::to_owned)
        })
        .unwrap_or(value)
    }

    /// The first of `candidates` that names a declared constant, searched
    /// the way [`Self::lookup_global_constant_candidates`] searches, but
    /// without reading its value.  Reading it could qualify the names in it
    /// in turn, and two constants naming each other would never finish.
    pub(crate) fn declared_constant_name<'c>(&self, candidates: &[&'c str]) -> Option<&'c str> {
        self.find_constant(candidates, DefineSearch::Exhaustive, |_| ())
            .map(|(name, _)| name)
    }

    /// The value of a predefined constant that describes the PHP build the
    /// code runs on, or `None` when `name` is not one.
    ///
    /// The major and minor versions are the configured ones, and so is
    /// whatever follows from them (`E_ALL`).  The rest depend on the patch
    /// release, the OS or the install, which nothing configures, so they
    /// exist with an unknown value (`Some(None)`) and are typed by
    /// [`environment_constant_type`].
    fn environment_constant(&self, name: &str) -> Option<Option<String>> {
        let version = || self.php_version();
        match name {
            "PHP_MAJOR_VERSION" => Some(Some(version().major.to_string())),
            "PHP_MINOR_VERSION" => Some(Some(version().minor.to_string())),
            // `E_STRICT` left `E_ALL` in PHP 8.4.
            "E_ALL" => Some(Some(
                if version() >= PhpVersion::new(8, 4) {
                    "30719"
                } else {
                    "32767"
                }
                .to_owned(),
            )),
            _ if environment_constant_type(name, None).is_some() => Some(None),
            _ => None,
        }
    }

    /// The initializer text of a global constant, looked up only where it
    /// costs a map probe or one targeted file parse to find.
    ///
    /// [`Self::lookup_global_constant`] ends by parsing *every* known
    /// autoload file, to catch a `define()` the byte-level scanner skipped
    /// inside an `if (!defined(…))` guard. That is worth paying when the user
    /// hovered one specific name, but not for a speculative lookup: the type
    /// engine asks about names taken out of a docblock type (`key-of<X>`,
    /// `X[K]`, a bare `X`), where `X` is usually a class or a template
    /// parameter and every miss would charge the whole autoload set.
    pub(crate) fn lookup_indexed_global_constant(&self, name: &str) -> Option<String> {
        self.lookup_constant_candidates(&[name], DefineSearch::Indexed)
            .flatten()
    }
}

/// The type of a predefined constant whose value the configured PHP version
/// does not fix, or `None` for any other name.
///
/// The stubs give these constants the value they had on the machine the
/// stubs were generated on (`PHP_OS` is `"Linux"`, `DIRECTORY_SEPARATOR` is
/// `"/"`), which says nothing about the one the code will run on. What every
/// build agrees on is the type. `PHP_VERSION_ID` is still pinned down to the
/// configured minor version's range (`int<80500, 80599>` on PHP 8.5) when
/// `version` is known.
pub(crate) fn environment_constant_type(
    name: &str,
    version: Option<PhpVersion>,
) -> Option<PhpType> {
    let ty = match name {
        "PHP_VERSION_ID" => {
            return Some(version.map_or_else(PhpType::int, |version| {
                let base = u32::from(version.major) * 10_000 + u32::from(version.minor) * 100;
                PhpType::int_range(base.to_string(), (base + 99).to_string())
            }));
        }
        "PHP_EOL" => {
            return Some(PhpType::union(vec![
                PhpType::literal_string_raw(r#""\n""#),
                PhpType::literal_string_raw(r#""\r\n""#),
            ]));
        }
        "PHP_RELEASE_VERSION" | "PHP_WINDOWS_VERSION_MINOR" => "int<0, max>",
        "PHP_MAXPATHLEN"
        | "PHP_FD_SETSIZE"
        | "__COMPILER_HALT_OFFSET__"
        | "PHP_WINDOWS_VERSION_BUILD"
        | "LIBXML_VERSION"
        | "OPENSSL_VERSION_NUMBER" => "int<1, max>",
        "PHP_WINDOWS_VERSION_MAJOR" => "int<4, max>",
        "PHP_ZTS" | "PHP_DEBUG" => "0|1",
        "PHP_VERSION"
        | "PHP_BUILD_DATE"
        | "PHP_OS"
        | "PHP_EXTENSION_DIR"
        | "PHP_PREFIX"
        | "PHP_BINDIR"
        | "PHP_BINARY"
        | "PHP_MANDIR"
        | "PHP_LIBDIR"
        | "PHP_DATADIR"
        | "PHP_SYSCONFDIR"
        | "PHP_LOCALSTATEDIR"
        | "PHP_CONFIG_FILE_PATH"
        | "ICONV_IMPL"
        | "LIBXML_DOTTED_VERSION"
        | "PCRE_VERSION" => "non-falsy-string",
        "PHP_EXTRA_VERSION"
        | "DEFAULT_INCLUDE_PATH"
        | "PEAR_INSTALL_DIR"
        | "PEAR_EXTENSION_DIR"
        | "PHP_CONFIG_FILE_SCAN_DIR" => "string",
        "PHP_OS_FAMILY" => "'Windows'|'BSD'|'Darwin'|'Solaris'|'Linux'|'Unknown'",
        "PHP_SAPI" => {
            "'apache'|'apache2handler'|'cgi'|'cli'|'cli-server'|'embed'|'fpm-fcgi'|'litespeed'|'phpdbg'|non-falsy-string"
        }
        "PHP_SHLIB_SUFFIX" => "'so'|'dll'",
        "DIRECTORY_SEPARATOR" => "'/'|'\\\\'",
        "PATH_SEPARATOR" => "':'|';'",
        // The stubs write these rounded to fewer digits than a double holds,
        // so their literal is not the value PHP has.
        "PHP_FLOAT_EPSILON" | "PHP_FLOAT_MIN" | "PHP_FLOAT_MAX" => "float",
        _ => return None,
    };
    Some(PhpType::parse(ty))
}
