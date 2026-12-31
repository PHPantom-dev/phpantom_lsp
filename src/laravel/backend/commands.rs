//! The Artisan command index: every class declaring a console command,
//! found by name convention, directory, or a `$signature` declaration.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::Ordering;

use crate::Backend;
use crate::class_lookup::Fqn;
use crate::laravel::virtual_members::file_contributions::refresh_file;
use crate::laravel::virtual_members::{CommandEntry, is_command_class, scan_command_file};

/// The classes the command scan had to load to tell whether a file declares
/// a command, with the answer each gave.
///
/// `class Prune extends NightlyTask` is a command only while `NightlyTask`
/// leads to one, which an edit to another file can change.  Files whose scan
/// found no command are kept too, since they may gain one.
#[derive(Default)]
pub(crate) struct CommandBases {
    /// The parents asked about, by the URI of the file that extends them.
    by_uri: HashMap<String, Vec<CommandBase>>,
    /// The [`subtype_generation`](crate::symbol_index::SymbolIndex::subtype_generation)
    /// the answers were last checked at.
    checked_at: u64,
}

/// A parent class, and whether it was a console command when asked.
struct CommandBase {
    fqn: String,
    is_command: bool,
}

impl CommandBases {
    /// Whether the scan of `uri` had to ask about a parent class.
    pub(crate) fn has_uri(&self, uri: &str) -> bool {
        self.by_uri.contains_key(uri)
    }

    fn set_file(&mut self, uri: &str, bases: Vec<CommandBase>) {
        if bases.is_empty() {
            self.by_uri.remove(uri);
        } else {
            self.by_uri.insert(uri.to_string(), bases);
        }
    }
}

impl Backend {
    /// Scan project and vendor Artisan command classes and build the
    /// [`commands`](super::LaravelState::commands) index.
    ///
    /// Candidate files are those declaring a class whose short name ends in
    /// `Command` (the near-universal Laravel/Symfony convention), those living
    /// under a `Console/`, `Commands/` or `Command/` directory (so commands
    /// with unconventional names are still found), and every other non-vendor
    /// project class.  That last group is what makes `withCommands()` work:
    /// `bootstrap/app.php` can register a command directory anywhere (say
    /// `app/Actions/Sync`), and the registration is not statically recoverable
    /// in general, so project classes are all offered as candidates rather
    /// than guessed at.  Vendor classes keep the narrow filter, which is where
    /// the bulk of the classmap lives.
    ///
    /// Each candidate is read once, gated by a cheap byte pre-filter for a
    /// `signature`/`AsCommand`/`$name` declaration before parsing, then
    /// scanned by
    /// [`scan_command_file`](crate::laravel::virtual_members::scan_command_file),
    /// whose parent-class / attribute checks decide whether the file really
    /// declares a command.
    pub(crate) fn build_laravel_command_index(&self) {
        let mut candidate_uris: std::collections::HashSet<String> =
            std::collections::HashSet::new();
        {
            let idx = self.symbols.fqn_uri_index.read();
            for (fqn, uri) in idx.iter() {
                let short = fqn.rsplit('\\').next().unwrap_or(fqn);
                if !uri.contains("/vendor/")
                    || short.ends_with("Command")
                    || crate::laravel::virtual_members::is_command_directory_uri(uri)
                {
                    candidate_uris.insert(uri.to_string());
                }
            }
        }
        // `routes/console.php` declares closure commands but no class, so
        // the FQN index never lists it.  Laravel loads the route files at
        // the top of `routes/` itself (`withRouting(commands: …)`, or the
        // console kernel's `require base_path('routes/console.php')`).
        if let Some(root) = self.laravel_root()
            && let Ok(dir) = std::fs::read_dir(root.join("routes"))
        {
            for entry in dir.flatten() {
                let path = entry.path();
                if path.extension().is_some_and(|ext| ext == "php") && path.is_file() {
                    candidate_uris.insert(crate::util::path_to_uri(&path));
                }
            }
        }

        let mut index = crate::laravel::virtual_members::LaravelCommandIndex::default();
        // Read before the scan, so a class that changes during it is asked
        // about again.
        let mut bases = CommandBases {
            checked_at: self.symbols.subtype_generation.load(Ordering::Acquire),
            ..CommandBases::default()
        };
        for uri in &candidate_uris {
            let Some(content) = self.get_file_content(uri) else {
                continue;
            };
            if !may_declare_command(content.as_bytes()) {
                continue;
            }
            let (entries, asked) = self.scan_laravel_command_file(&content, uri);
            index.files.set_file(uri.clone(), entries);
            bases.set_file(uri, asked);
        }
        index.rebuild();

        let has_commands = !index.is_empty();
        let count = index.all_names().len();
        self.laravel.commands.replace(index, has_commands);
        *self.laravel.command_bases.lock() = bases;

        tracing::info!(
            "PHPantom: scanned {} Laravel command candidates, indexed {} commands",
            candidate_uris.len(),
            count,
        );
    }

    /// Refresh the command index after a single file edit.
    ///
    /// Cheap: re-scans only the edited file when it is a command candidate
    /// (or was contributing before), replacing just that file's entries.
    pub(crate) fn refresh_laravel_command_index(&self, uri: &str) {
        if !self.resolved_class_cache.read().laravel().is_enabled() {
            return;
        }
        // Same candidate rule as the full build: a contributor file, a
        // conventionally-named command file, or any non-vendor project file
        // (commands registered via `withCommands()` may live anywhere).
        let looks_like_command_file = uri.ends_with("Command.php")
            || crate::laravel::virtual_members::is_command_directory_uri(uri)
            || (!uri.contains("/vendor/") && uri.ends_with(".php"));
        self.rescan_laravel_command_file(uri, looks_like_command_file);
    }

    /// Re-scan the files whose commands depend on a class that has become,
    /// or stopped being, a console command since they were scanned.
    ///
    /// Call it without an index locked: it loads classes.
    pub(crate) fn refresh_laravel_command_bases(&self) {
        let generation = self.symbols.subtype_generation.load(Ordering::Acquire);
        let mut answers: HashMap<String, bool> = {
            let mut bases = self.laravel.command_bases.lock();
            if bases.checked_at == generation {
                return;
            }
            bases.checked_at = generation;
            bases
                .by_uri
                .values()
                .flatten()
                .map(|base| (base.fqn.clone(), false))
                .collect()
        };
        for (fqn, is_command) in &mut answers {
            *is_command = self.is_laravel_command_class(fqn);
        }
        let stale: Vec<String> = self
            .laravel
            .command_bases
            .lock()
            .by_uri
            .iter()
            .filter(|(_, asked)| {
                asked.iter().any(|base| {
                    answers
                        .get(&base.fqn)
                        .is_some_and(|is_command| *is_command != base.is_command)
                })
            })
            .map(|(uri, _)| uri.clone())
            .collect();
        for uri in &stale {
            self.rescan_laravel_command_file(uri, true);
        }
    }

    /// Replace what `uri` contributes to the command index, when it is a
    /// `candidate` or contributed before.
    fn rescan_laravel_command_file(&self, uri: &str, candidate: bool) {
        let touched = refresh_file(self.laravel.commands.index(), uri, candidate, || {
            let (entries, asked) = self
                .get_file_content(uri)
                .filter(|content| may_declare_command(content.as_bytes()))
                .map(|content| self.scan_laravel_command_file(&content, uri))
                .unwrap_or_default();
            self.laravel.command_bases.lock().set_file(uri, asked);
            entries
        });
        if touched {
            let has_commands = !self.laravel.commands.read().is_empty();
            self.laravel.commands.set_has_any(has_commands);
        }
    }

    /// The commands `content` declares, following a class's parents to
    /// Laravel's or Symfony's base command where its own file does not say,
    /// and the parents that were followed.
    fn scan_laravel_command_file(
        &self,
        content: &str,
        uri: &str,
    ) -> (Vec<CommandEntry>, Vec<CommandBase>) {
        let asked = RefCell::new(Vec::new());
        let entries = scan_command_file(content, uri, &|fqn| {
            let is_command = self.is_laravel_command_class(fqn);
            asked.borrow_mut().push(CommandBase {
                fqn: fqn.to_string(),
                is_command,
            });
            is_command
        });
        (entries, asked.into_inner())
    }

    fn is_laravel_command_class(&self, fqn: &str) -> bool {
        is_command_class(fqn, &|name: Fqn<'_>| self.find_or_load_class(&name))
    }
}

/// Cheap byte pre-filter run before a candidate file is parsed.
fn may_declare_command(bytes: &[u8]) -> bool {
    // `ignature` matches both the `$signature` property and the
    // `#[Signature]` attribute.
    memchr::memmem::find(bytes, b"ignature").is_some()
        || memchr::memmem::find(bytes, b"AsCommand").is_some()
        || memchr::memmem::find(bytes, b"$name").is_some()
        || crate::laravel::virtual_members::may_register_closure_command(bytes)
}
