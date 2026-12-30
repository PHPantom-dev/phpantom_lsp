//! The Artisan command index: every class declaring a console command,
//! found by name convention, directory, or a `$signature` declaration.

use crate::Backend;
use crate::class_lookup::Fqn;
use crate::laravel::virtual_members::file_contributions::refresh_file;
use crate::laravel::virtual_members::{CommandEntry, is_command_class, scan_command_file};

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
        for uri in &candidate_uris {
            let Some(content) = self.get_file_content(uri) else {
                continue;
            };
            if !may_declare_command(content.as_bytes()) {
                continue;
            }
            let entries = self.scan_laravel_command_file(&content, uri);
            index.files.set_file(uri.clone(), entries);
        }
        index.rebuild();

        let has_commands = !index.is_empty();
        let count = index.all_names().len();
        self.laravel.commands.replace(index, has_commands);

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

        let touched = refresh_file(
            self.laravel.commands.index(),
            uri,
            looks_like_command_file,
            || {
                self.get_file_content(uri)
                    .filter(|content| may_declare_command(content.as_bytes()))
                    .map(|content| self.scan_laravel_command_file(&content, uri))
                    .unwrap_or_default()
            },
        );
        if touched {
            let has_commands = !self.laravel.commands.read().is_empty();
            self.laravel.commands.set_has_any(has_commands);
        }
    }

    /// The commands `content` declares, following a class's parents to
    /// Laravel's or Symfony's base command where its own file does not say.
    fn scan_laravel_command_file(&self, content: &str, uri: &str) -> Vec<CommandEntry> {
        let class_loader = |name: Fqn<'_>| self.find_or_load_class(&name);
        scan_command_file(content, uri, &|fqn| is_command_class(fqn, &class_loader))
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
