//! Publishing standalone functions and `define()` constants.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

use crate::Backend;
use crate::atom::Atom;
use crate::ci_map::CiMap;
use crate::indexing::stub_paths::ExternalStubIndex;
use crate::types::{DefineInfo, FunctionInfo};

use super::PreparedAstIndexUpdate;

/// The declaration of `fqn` that `uri` contributed, whether or not it is
/// the one currently serving lookups.
fn declared_function<'a>(
    fmap: &'a CiMap<(String, FunctionInfo)>,
    dupes: &'a CiMap<BTreeMap<String, FunctionInfo>>,
    fqn: &str,
    uri: &str,
) -> Option<&'a FunctionInfo> {
    if let Some(decls) = dupes.get(fqn) {
        return decls.get(uri);
    }
    fmap.get(fqn)
        .filter(|(owner, _)| owner == uri)
        .map(|(_, info)| info)
}

/// Whether `uri` is one of Composer's autoload files.
fn is_autoload_file_uri(uri: &str, autoload_files: &[PathBuf]) -> bool {
    !autoload_files.is_empty()
        && crate::util::uri_to_path(uri).is_some_and(|path| autoload_files.contains(&path))
}

/// Mirror the declaration of `fqn` that PHP would call into the lookup
/// map, dropping the name entirely once nothing declares it.
///
/// Composer loads its autoload files at bootstrap, so a declaration in one
/// of them is the one that runs, and a declaration inside
/// `if (! function_exists(…))` only applies when nothing else declared the
/// name.  Among equals the lowest-sorting URI wins, so the answer does not
/// depend on the order the files were read in.  WordPress's script-loader
/// no-ops only win a name nothing else declares (see
/// [`crate::wordpress::function_file_outranks`]).
fn publish_winning_function(
    fmap: &mut CiMap<(String, FunctionInfo)>,
    dupes: &mut CiMap<BTreeMap<String, FunctionInfo>>,
    fqn: &str,
    autoload_files: &[PathBuf],
) {
    let Some(decls) = dupes.get(fqn) else { return };
    // `min_by_key` keeps the first of equal keys: the lowest-sorting URI.
    let winner = decls.iter().min_by_key(|(uri, info)| {
        (
            crate::wordpress::is_script_loader_noops_uri(uri),
            !is_autoload_file_uri(uri, autoload_files),
            info.is_polyfill,
        )
    });
    match winner {
        Some((uri, info)) => {
            let winner = (uri.clone(), info.clone());
            fmap.insert(fqn.to_string(), winner);
        }
        None => {
            fmap.remove(fqn);
        }
    }
    // One declarant left is not a duplicate; the lookup map alone
    // describes it, so stop paying for the second entry.
    if dupes.get(fqn).is_some_and(|d| d.len() <= 1) {
        dupes.remove(fqn);
    }
}

/// Record that `uri` declares `fqn`.
///
/// [`publish_winning_function`] picks among the files that declare it, so
/// a name two files declare resolves to the same one of them however the
/// indexing workers were scheduled.
fn declare_function(
    fmap: &mut CiMap<(String, FunctionInfo)>,
    dupes: &mut CiMap<BTreeMap<String, FunctionInfo>>,
    fqn: String,
    uri: &str,
    info: FunctionInfo,
    autoload_files: &[PathBuf],
) {
    if let Some(decls) = dupes.get_mut(&fqn) {
        decls.insert(uri.to_string(), info);
        publish_winning_function(fmap, dupes, &fqn, autoload_files);
        return;
    }
    match fmap.get(fqn.as_str()) {
        // A second file declares a name another one already holds, which
        // is how a package ships a native helper alongside a
        // `function_exists`-guarded polyfill.  Start tracking both.
        Some((existing_uri, existing_info)) if existing_uri != uri => {
            let mut decls = BTreeMap::new();
            decls.insert(existing_uri.clone(), existing_info.clone());
            decls.insert(uri.to_string(), info);
            dupes.insert(fqn.clone(), decls);
            publish_winning_function(fmap, dupes, &fqn, autoload_files);
        }
        _ => {
            fmap.insert(fqn, (uri.to_string(), info));
        }
    }
}

/// Drop `uri`'s declaration of `fqn`, handing the name to the next file
/// that still declares it.
fn withdraw_function(
    fmap: &mut CiMap<(String, FunctionInfo)>,
    dupes: &mut CiMap<BTreeMap<String, FunctionInfo>>,
    fqn: &str,
    uri: &str,
    autoload_files: &[PathBuf],
) {
    if let Some(decls) = dupes.get_mut(fqn) {
        decls.remove(uri);
        publish_winning_function(fmap, dupes, fqn, autoload_files);
        return;
    }
    if fmap.get(fqn).is_some_and(|(owner, _)| owner == uri) {
        fmap.remove(fqn);
    }
}

impl Backend {
    /// The declaration of the function `fqn` that the file at `uri` makes,
    /// even where another file's declaration of the name is the one
    /// lookups resolve to.
    pub(crate) fn function_declared_by(&self, fqn: &str, uri: &str) -> Option<FunctionInfo> {
        let fmap = self.symbols.global_functions.read();
        let dupes = self.symbols.duplicate_functions.read();
        declared_function(&fmap, &dupes, fqn, uri).cloned()
    }

    /// Drop every function declaration contributed by `uris`, handing each
    /// name to the next file that still declares it.
    ///
    /// Used by the file-watcher purge, where a deleted file must not take a
    /// name another file also declares down with it.
    pub(crate) fn withdraw_functions_for_uris(&self, uris: &HashSet<String>) {
        let autoload_files = self.symbols.autoload_file_paths.read();
        let mut fmap = self.symbols.global_functions.write();
        let mut dupes = self.symbols.duplicate_functions.write();

        let affected: Vec<String> = dupes
            .iter()
            .filter(|(_, decls)| decls.keys().any(|u| uris.contains(u)))
            .map(|(fqn, _)| fqn.to_string())
            .collect();
        for fqn in affected {
            if let Some(decls) = dupes.get_mut(&fqn) {
                decls.retain(|u, _| !uris.contains(u));
            }
            publish_winning_function(&mut fmap, &mut dupes, &fqn, &autoload_files);
        }

        // Whatever the promotions above did not re-point still belongs to a
        // purged file.
        fmap.retain(|_, (u, _)| !uris.contains(u));
    }

    /// Publish a batch's standalone functions and `define()` constants, and
    /// record what each file contributed so its next parse can evict what
    /// it removes.
    ///
    /// Adds the function names whose signature changed, or which appeared
    /// or went away, to `changed_names`, and the ones a lookup had missed to
    /// `appeared`.  Returns whether any changed.
    pub(super) fn publish_batch_globals(
        &self,
        prepared: &mut [PreparedAstIndexUpdate],
        changed_names: &mut Vec<Atom>,
        appeared: &mut Vec<Atom>,
    ) -> bool {
        // Only touch a file's function entries when this parse contributes
        // functions or the previous parse did (so removals can be evicted).
        // The common case — a class file with no standalone functions that
        // never had any — skips the snapshot scan below entirely.
        let mut any_function_changed = false;
        let stubs = self.external_stubs();
        {
            let autoload_files = self.symbols.autoload_file_paths.read();
            let mut fmap = self.symbols.global_functions.write();
            let mut dupes = self.symbols.duplicate_functions.write();
            for update in prepared.iter_mut() {
                if update.functions.is_empty() && update.old_function_fqns.is_empty() {
                    continue;
                }

                // Snapshot the functions this file contributed last parse,
                // so we can detect signature changes and trigger cross-file
                // diagnostic invalidation.  Reading the recorded name list
                // rather than scanning the whole map by URI also finds the
                // declarations this file was outvoted on.
                let old_functions: Vec<(String, FunctionInfo)> = update
                    .old_function_fqns
                    .iter()
                    .filter_map(|fqn| {
                        declared_function(&fmap, &dupes, fqn, &update.uri)
                            .map(|info| (fqn.clone(), info.clone()))
                    })
                    .collect();

                // Withdraw this file's previous declarations so that
                // renamed/deleted functions don't linger.  A name another
                // file also declares survives on that file's declaration.
                for (old_fqn, _) in &old_functions {
                    withdraw_function(&mut fmap, &mut dupes, old_fqn, &update.uri, &autoload_files);
                }

                for func_info in std::mem::take(&mut update.functions) {
                    let fqn = if let Some(ref ns) = func_info.namespace {
                        format!("{}\\{}", ns, func_info.name)
                    } else {
                        func_info.name.to_string()
                    };

                    // Skip a declaration the embedded stubs already own, so
                    // the stub's signature, return type, generics and
                    // deprecation status are what hover, completion and
                    // diagnostics see.
                    //
                    // Two shapes reach here.  A polyfill — Laravel and
                    // friends wrap helpers such as `str_contains` in
                    // `if (! function_exists('…'))` — is dead code on a PHP
                    // version that ships the native function.  An
                    // *unguarded* redeclaration of a global function the
                    // stubs know is dead code on every version, because PHP
                    // fatals on redeclaring an internal function: the file
                    // is a signature stub written for tooling
                    // (`phpstan/php-8-stubs` ships one PHP file per
                    // builtin), and letting its bare `array` return type
                    // win would strip `array_keys()` of the `@template TKey`
                    // the whole key-type inference rests on.
                    //
                    // An unguarded declaration only loses out in the global
                    // namespace, where a name the stubs carry is
                    // necessarily a PHP internal.  A namespaced collision
                    // (`Brotli\compress`) can be a real implementation, so
                    // there it still takes a `function_exists` guard to
                    // stand down.
                    //
                    // A stub path is exempt: what it declares is meant to
                    // win over the embedded stubs.  So is a built-in the
                    // target PHP version does not have yet: there the
                    // polyfill is what runs.
                    if (func_info.is_polyfill || !fqn.contains('\\'))
                        && self.stub_function_index.read().contains_key(fqn.as_str())
                        && !stubs.contains_uri(&update.uri)
                        && self
                            .newer_stub_version(crate::stubs::StubSymbolKind::Function, &fqn)
                            .is_none()
                    {
                        continue;
                    }

                    // Check whether this function's signature changed
                    // compared to the previous parse.  A change (or a new
                    // function) means other open files that call it may
                    // have stale diagnostics.
                    //
                    // **First-parse fast path**: when `old_functions` is
                    // empty the file has never been parsed before.  New
                    // functions appearing on first parse are not changes
                    // — they mirror the class first-parse fast path.
                    if !old_functions.is_empty() {
                        let changed = match old_functions
                            .iter()
                            .find(|(f, _)| f.eq_ignore_ascii_case(&fqn))
                        {
                            Some((_, old_info)) => !old_info.signature_eq(&func_info),
                            // New function — may affect callers.
                            None => true,
                        };
                        if changed {
                            any_function_changed = true;
                            changed_names.push(crate::resolution_deps::dep_key(&fqn));
                        }
                    }

                    // Insert under the FQN only.  For namespaced functions
                    // the FQN is `Namespace\name`; for global functions it
                    // is just the bare name.  `resolve_function_name` already
                    // builds namespace-qualified candidates, so a short-name
                    // fallback entry is unnecessary and would cause collisions
                    // when two namespaces define the same short name.
                    update.new_function_fqns.push(fqn.clone());
                    declare_function(
                        &mut fmap,
                        &mut dupes,
                        fqn,
                        &update.uri,
                        func_info,
                        &autoload_files,
                    );
                }

                // A function was removed from this file — callers may
                // now reference an unknown function.
                for (old_fqn, _) in &old_functions {
                    if !update
                        .new_function_fqns
                        .iter()
                        .any(|fqn| fqn.eq_ignore_ascii_case(old_fqn))
                    {
                        any_function_changed = true;
                        changed_names.push(crate::resolution_deps::dep_key(old_fqn));
                    }
                }
            }
        }

        // A name that failed to resolve before this file declared it must
        // resolve from now on, so its recorded miss is retired, the same
        // un-caching the batch's class declarations get.
        {
            let nf_cache = self.symbols.function_not_found_cache.read();
            if !nf_cache.is_empty() {
                drop(nf_cache);
                let mut nf_cache = self.symbols.function_not_found_cache.write();
                for update in prepared.iter() {
                    for fqn in &update.new_function_fqns {
                        if nf_cache.remove(fqn) {
                            appeared.push(crate::resolution_deps::dep_key(fqn));
                        }
                    }
                }
            }
        }

        {
            let mut dmap = self.symbols.global_defines.write();
            for update in prepared.iter_mut() {
                if update.defines.is_empty() && update.old_define_names.is_empty() {
                    continue;
                }
                update.new_define_names = self.publish_file_defines(
                    &mut dmap,
                    &stubs,
                    &update.uri,
                    std::mem::take(&mut update.defines),
                    &update.old_define_names,
                );
            }
        }

        // Record what each file contributed so the next parse can evict
        // whatever it removes.  Drop the entry entirely when the file has
        // no globals, to avoid accumulating empty records for class files.
        {
            let mut globals_index = self.symbols.uri_globals_index.write();
            for update in prepared.iter() {
                if update.new_function_fqns.is_empty() && update.new_define_names.is_empty() {
                    globals_index.remove(&update.uri);
                } else {
                    globals_index.insert(
                        update.uri.clone(),
                        (
                            update.new_function_fqns.clone(),
                            update.new_define_names.clone(),
                        ),
                    );
                }
            }
        }

        any_function_changed
    }

    /// Publish the constants an embedded stub file declares, parsed as
    /// `uri` by the lookup of one of them, and nothing else the file
    /// declares.
    pub(crate) fn publish_stub_defines(&self, uri: &str, defines: Vec<(String, DefineInfo)>) {
        let stubs = self.external_stubs();
        let names = {
            let mut dmap = self.symbols.global_defines.write();
            self.publish_file_defines(&mut dmap, &stubs, uri, defines, &[])
        };
        if !names.is_empty() {
            self.symbols
                .uri_globals_index
                .write()
                .insert(uri.to_owned(), (Vec::new(), names));
        }
    }

    /// Put the constants `uri` declares into `dmap`, withdrawing those of
    /// `old_names`, what it declared before, that it no longer does, and
    /// return the names it now holds.
    fn publish_file_defines(
        &self,
        dmap: &mut HashMap<String, DefineInfo>,
        stubs: &ExternalStubIndex,
        uri: &str,
        defines: Vec<(String, DefineInfo)>,
        old_names: &[String],
    ) -> Vec<String> {
        let from_stub = !stubs.is_empty() && stubs.contains_uri(uri);
        let from_embedded_stub = crate::stubs::is_embedded_stub_uri(uri);
        let mut new_names = Vec::with_capacity(defines.len());
        for (name, define) in defines {
            // Parsing an embedded stub publishes every constant the file
            // declares, not just the one looked up.  One the target PHP
            // version does not have yet keeps the project's own
            // declaration, its polyfill.
            if from_embedded_stub
                && dmap
                    .get(&name)
                    .is_some_and(|held| !crate::stubs::is_embedded_stub_uri(&held.file_uri))
                && self
                    .newer_stub_version(crate::stubs::StubSymbolKind::Constant, &name)
                    .is_some()
            {
                continue;
            }
            // A constant a stub path declares keeps the stub's
            // declaration: that is the one its lookup reads back.
            if !from_stub
                && !stubs.is_empty()
                && dmap
                    .get(&name)
                    .is_some_and(|held| held.file_uri != uri && stubs.contains_uri(&held.file_uri))
            {
                continue;
            }
            // Overwrite rather than `or_insert_with` so edits to an
            // existing `define`/`const` propagate: changing the value
            // updates hover, and inserting lines above it updates the
            // go-to-definition offset.
            new_names.push(name.clone());
            dmap.insert(name, define);
        }

        // Evict names this file used to contribute but no longer does,
        // guarding on the stored URI so a constant redefined in another
        // file is not clobbered.
        for old_name in old_names {
            if new_names.contains(old_name) {
                continue;
            }
            if dmap.get(old_name).is_some_and(|d| d.file_uri == uri) {
                dmap.remove(old_name);
            }
        }
        new_names
    }
}
