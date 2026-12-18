//! Global state: what a call changes that no variable holds.
//!
//! A condition on a function's result (`if (ini_get('precision') === '14')`)
//! is remembered on the promise that calling it again gives the same value.
//! That holds until a call writes the state the function reads: the
//! filesystem behind `filesize()`, the session behind `session_status()`,
//! the configuration behind `ini_get()`, or a superglobal a user function
//! assigns to.

use super::*;

use crate::php_type::PhpType;
use crate::type_engine::type_ops::condition_facts;

/// The parts of global state the calls read so far write.
#[derive(Default, Clone, Copy)]
pub(super) struct GlobalWrites {
    /// Files and directories, which the stat-cached checks report on.
    pub filesystem: bool,
    /// The session, which the `session_*()` getters and `$_SESSION` report.
    pub session: bool,
    /// The superglobals (`$_GET`, `$_SERVER`, …).
    pub superglobals: bool,
    /// Process-wide settings any function or method may read: ini
    /// settings, the locale, the default timezone, the response headers,
    /// static properties.  Every remembered call result goes, and so does
    /// all of the above.
    pub everything: bool,
}

impl GlobalWrites {
    pub(super) fn merge(&mut self, other: GlobalWrites) {
        self.filesystem |= other.filesystem;
        self.session |= other.session;
        self.superglobals |= other.superglobals;
        self.everything |= other.everything;
    }

    fn any(self) -> bool {
        self.filesystem || self.session || self.superglobals || self.everything
    }

    const FILESYSTEM: GlobalWrites = GlobalWrites {
        filesystem: true,
        session: false,
        superglobals: false,
        everything: false,
    };
    const SESSION: GlobalWrites = GlobalWrites {
        filesystem: false,
        session: true,
        superglobals: false,
        everything: false,
    };
    pub(super) const SUPERGLOBALS: GlobalWrites = GlobalWrites {
        filesystem: false,
        session: false,
        superglobals: true,
        everything: false,
    };
    const EVERYTHING: GlobalWrites = GlobalWrites {
        filesystem: false,
        session: false,
        superglobals: false,
        everything: true,
    };
}

/// The global state the built-in function `name` writes, or `None` when it
/// is not one of those that do.  `has_args` tells a getter that doubles as
/// a setter (`error_reporting()`, `session_id()`) which one it is.
///
/// Only what a call writes is listed: `mt_srand()` and `fwrite()` change
/// the random generator and an open stream, which no remembered result
/// reads.
pub(super) fn builtin_function_writes(name: &str, has_args: bool) -> Option<GlobalWrites> {
    let name = crate::util::strip_fqn_prefix(name);
    let lower;
    let name = if name.bytes().any(|b| b.is_ascii_uppercase()) {
        lower = name.to_ascii_lowercase();
        lower.as_str()
    } else {
        name
    };
    match name {
        "chdir" | "chgrp" | "chmod" | "chown" | "chroot" | "clearstatcache" | "copy"
        | "file_put_contents" | "lchgrp" | "lchown" | "link" | "mkdir" | "move_uploaded_file"
        | "posix_mkfifo" | "posix_mknod" | "rename" | "rmdir" | "symlink" | "tempnam" | "touch"
        | "unlink" => Some(GlobalWrites::FILESYSTEM),

        "session_start"
        | "session_write_close"
        | "session_commit"
        | "session_abort"
        | "session_destroy"
        | "session_regenerate_id"
        | "session_reset"
        | "session_unset"
        | "session_decode"
        | "session_gc"
        | "session_set_cookie_params"
        | "session_set_save_handler" => Some(GlobalWrites::SESSION),
        "session_id"
        | "session_name"
        | "session_save_path"
        | "session_module_name"
        | "session_cache_limiter"
        | "session_cache_expire"
            if has_args =>
        {
            Some(GlobalWrites::SESSION)
        }

        "ini_set"
        | "ini_alter"
        | "ini_restore"
        | "set_include_path"
        | "putenv"
        | "setlocale"
        | "date_default_timezone_set"
        | "header"
        | "header_remove"
        | "setcookie"
        | "setrawcookie"
        | "set_error_handler"
        | "restore_error_handler"
        | "set_exception_handler"
        | "restore_exception_handler"
        | "spl_autoload_register"
        | "spl_autoload_unregister"
        | "mb_ereg_search"
        | "mb_ereg_search_init"
        | "mb_ereg_search_pos"
        | "mb_ereg_search_regs"
        | "mb_ereg_search_setpos"
        | "iconv_set_encoding"
        | "libxml_clear_errors" => Some(GlobalWrites::EVERYTHING),
        "error_reporting"
        | "mb_internal_encoding"
        | "mb_regex_encoding"
        | "mb_regex_set_options"
        | "mb_language"
        | "mb_substitute_character"
        | "mb_detect_order"
        | "mb_http_output"
        | "http_response_code"
        | "umask"
        | "libxml_use_internal_errors"
            if has_args =>
        {
            Some(GlobalWrites::EVERYTHING)
        }
        _ => None,
    }
}

/// The global state the built-in method `class::method` writes, the
/// counterpart of [`builtin_function_writes`].  `class` is a resolved FQN.
pub(super) fn builtin_method_writes(class: &str, method: &str) -> Option<GlobalWrites> {
    let class = crate::util::strip_fqn_prefix(class);
    let writes = (class.eq_ignore_ascii_case("Locale")
        && method.eq_ignore_ascii_case("setDefault"))
        || (class.eq_ignore_ascii_case("ReflectionClass")
            && method.eq_ignore_ascii_case("setStaticPropertyValue"));
    writes.then_some(GlobalWrites::EVERYTHING)
}

/// Whether a method named `method` may be one [`builtin_method_writes`]
/// lists, checked before the receiver's class is looked up.
pub(super) fn may_be_builtin_method_writer(method: &str) -> bool {
    method.eq_ignore_ascii_case("setDefault")
        || method.eq_ignore_ascii_case("setStaticPropertyValue")
}

/// Drop what the scope remembers of the global state `writes` describes.
pub(super) fn forget_global_state(writes: GlobalWrites, scope: &mut ScopeState) {
    if !writes.any() {
        return;
    }
    let superglobals = writes.superglobals || writes.everything;
    scope.locals.retain_compound(|key| {
        let key: &str = key;
        !((writes.everything && condition_facts::is_call_key(key))
            || ((writes.filesystem || writes.everything) && is_stat_call(key))
            || ((writes.session || writes.everything) && is_session_read(key))
            || (superglobals && reads_superglobal(key)))
    });
    if superglobals {
        // A narrowed superglobal itself (`$_GET` once `$_GET['x']` was
        // assigned) goes back to the `array` every scope starts with.
        for name in crate::scope_collector::AUTO_GLOBALS {
            let seeded = scope
                .get(name)
                .iter()
                .all(|rt| rt.type_string.is_bare_array());
            if !seeded {
                scope.set(
                    name,
                    vec![ResolvedType::from_type_string(
                        crate::php_type::PhpType::named(crate::atom::atom("array")),
                    )],
                );
            }
        }
    }
}

/// Whether the scope remembers anything a call can change without touching
/// a variable it is handed: a call's result, or a path through a
/// superglobal.
pub(super) fn remembers_global_state(scope: &ScopeState) -> bool {
    scope
        .locals
        .compound_keys()
        .any(|key| condition_facts::is_call_key(key) || reads_superglobal(key))
}

/// Whether the scope holds a path through a superglobal.
pub(super) fn remembers_superglobals(scope: &ScopeState) -> bool {
    scope
        .locals
        .compound_keys()
        .any(|key| reads_superglobal(key))
}

/// Whether `key` is a path through a superglobal (`$_GET['x']`).
fn reads_superglobal(key: &str) -> bool {
    (key.starts_with("$_") || key.starts_with("$GLOBALS"))
        && crate::scope_collector::AUTO_GLOBALS
            .iter()
            .any(|name| condition_facts::key_reads_variable(key, name))
}

/// Whether `key` is what the session reported: a `session_*()` call, or a
/// path through `$_SESSION`.
fn is_session_read(key: &str) -> bool {
    let name = key.trim_start_matches('\\');
    (name.len() > "session_".len()
        && name[.."session_".len()].eq_ignore_ascii_case("session_")
        && condition_facts::is_call_key(name)
        && name
            .bytes()
            .take_while(|&b| b != b'(')
            .all(|b| b.is_ascii_alphanumeric() || b == b'_'))
        || condition_facts::key_reads_variable(key, "$_SESSION")
}

/// Whether `key` is the recorded result of a stat-cached filesystem check.
///
/// The list is the one PHP documents for `clearstatcache()`.
fn is_stat_call(key: &str) -> bool {
    const STAT_CACHED: &[&str] = &[
        "stat",
        "lstat",
        "file_exists",
        "is_writable",
        "is_writeable",
        "is_readable",
        "is_executable",
        "is_file",
        "is_dir",
        "is_link",
        "filectime",
        "fileatime",
        "filemtime",
        "fileinode",
        "filegroup",
        "fileowner",
        "filesize",
        "filetype",
        "fileperms",
    ];
    let name = key.trim_start_matches('\\');
    STAT_CACHED.iter().any(|f| {
        name.len() > f.len()
            && name.as_bytes()[f.len()] == b'('
            && name[..f.len()].eq_ignore_ascii_case(f)
    })
}

/// The key `ob_get_level()` is remembered under.
const OUTPUT_BUFFER_LEVEL_KEY: &str = "ob_get_level()";

/// Move a remembered `ob_get_level()` by the buffer the call to `name`
/// opens or closes.
///
/// `if (ob_get_level() === 2)` proves the nesting level until the next
/// call that changes it: `ob_start()` opens a buffer, and the calls that
/// end one close it.  Closing with no buffer open fails, so a level of
/// `0` stays `0`.  A level the scope does not hold as integers is
/// forgotten, and so is one inside a loop (`in_loop`), whose body runs
/// the call an unknown number of times.
pub(super) fn shift_output_buffer_level(name: &str, in_loop: bool, scope: &mut ScopeState) {
    if !scope.contains(OUTPUT_BUFFER_LEVEL_KEY) {
        return;
    }
    let name = crate::util::strip_fqn_prefix(name);
    let delta = if name.eq_ignore_ascii_case("ob_start") {
        1
    } else if [
        "ob_get_clean",
        "ob_get_flush",
        "ob_end_clean",
        "ob_end_flush",
    ]
    .iter()
    .any(|closing| name.eq_ignore_ascii_case(closing))
    {
        -1
    } else {
        return;
    };
    if in_loop {
        scope.remove(OUTPUT_BUFFER_LEVEL_KEY);
        return;
    }
    let shifted: Option<Vec<ResolvedType>> = scope
        .get(OUTPUT_BUFFER_LEVEL_KEY)
        .iter()
        .map(|rt| {
            Some(ResolvedType {
                type_string: shift_level(&rt.type_string, delta)?,
                ..rt.clone()
            })
        })
        .collect();
    match shifted {
        Some(types) if !types.is_empty() => scope.set(OUTPUT_BUFFER_LEVEL_KEY, types),
        _ => scope.remove(OUTPUT_BUFFER_LEVEL_KEY),
    }
}

/// `level` moved by `delta`, never below `0`, or `None` when it is not an
/// integer type.
fn shift_level(level: &PhpType, delta: i64) -> Option<PhpType> {
    use crate::php_type::TypeKind;
    let shift = |value: i64| value.checked_add(delta).map(|v| v.max(0));
    let shift_bound = |bound: &str| match bound {
        "min" | "max" => Some(bound.to_string()),
        _ => Some(shift(bound.parse().ok()?)?.to_string()),
    };
    match level.kind() {
        TypeKind::Literal(literal) => Some(PhpType::literal_int(
            shift(literal.parse_i64()?)?.to_string(),
        )),
        TypeKind::IntRange(min, max) => Some(PhpType::int_range(
            shift_bound(min.as_str())?,
            shift_bound(max.as_str())?,
        )),
        TypeKind::Union(members) => Some(PhpType::union(
            members
                .iter()
                .map(|member| shift_level(member, delta))
                .collect::<Option<Vec<_>>>()?,
        )),
        TypeKind::Named(name) if name.as_str().eq_ignore_ascii_case("int") => Some(level.clone()),
        _ => None,
    }
}

/// The functions that report the last error an extension recorded, each
/// paired with the prefix of the functions that record one.  An empty
/// prefix means any call may.
const LAST_ERROR_READERS: &[(&str, &str)] = &[
    ("openssl_error_string", "openssl_"),
    ("json_last_error", "json_"),
    ("json_last_error_msg", "json_"),
    ("preg_last_error", "preg_"),
    ("preg_last_error_msg", "preg_"),
    ("error_get_last", ""),
];

/// Forget the remembered result of a function that reports an extension's
/// last error once the call to `name` may have recorded a new one.
///
/// A function's result is remembered on the promise that calling it again
/// gives the same value, which these keep only until the extension records
/// another error: `if (false === openssl_error_string())` proves the
/// OpenSSL error queue empty until the next `openssl_*()` call queues one,
/// `json_last_error()` describes the latest `json_*()` call, and any call
/// may raise the warning `error_get_last()` reports.
pub(super) fn forget_last_errors_after_call(name: &str, scope: &mut ScopeState) {
    // Checked first: most scopes remember no such result.
    if !remembers_a_last_error(scope) {
        return;
    }
    let called = crate::util::strip_fqn_prefix(name).to_ascii_lowercase();
    // Reading the last error records none.
    if LAST_ERROR_READERS
        .iter()
        .any(|(reader, _)| *reader == called)
    {
        return;
    }
    let forgotten: Vec<String> = scope
        .locals
        .compound_keys()
        .filter(|key| last_error_reader(key).is_some_and(|(_, prefix)| called.starts_with(prefix)))
        .map(|key| key.to_string())
        .collect();
    for key in forgotten {
        scope.remove(&key);
    }
}

/// Whether the scope remembers what a function reporting the last error
/// returned.
pub(super) fn remembers_a_last_error(scope: &ScopeState) -> bool {
    scope
        .locals
        .compound_keys()
        .any(|key| last_error_reader(key).is_some())
}

/// The [`LAST_ERROR_READERS`] entry whose remembered call `key` is.
fn last_error_reader(key: &str) -> Option<&'static (&'static str, &'static str)> {
    let called = key.strip_suffix("()")?;
    LAST_ERROR_READERS
        .iter()
        .find(|(reader, _)| *reader == called)
}
