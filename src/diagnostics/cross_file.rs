//! Which other files a save can change the diagnostics of.
//!
//! What follows is about the open files.  With workspace diagnostics on,
//! the closed ones are narrowed the same way and diagnosed in the
//! background (see [`crate::diagnostics::workspace`]).
//!
//! Saving a file is the point at which PHPantom re-diagnoses the other
//! open files, because an edit to one file can invalidate diagnostics in
//! every file that uses it (unknown class, unknown member, argument
//! checks).  Re-running the slow pass for every open tab is the most
//! expensive thing the server does, so the fan-out is narrowed to the
//! files that can actually observe the change:
//!
//! 1. Diff the symbols the saved file declares against the baseline
//!    captured the last time it was opened or saved.  What comes out is
//!    the set of names whose meaning changed: class FQNs, global function
//!    and constant names, and individual member names.
//! 2. Ask the reference index which files mention any of those names.
//!    Only those files are queued.
//! 3. Add the open files whose last slow pass read a body declared in the
//!    saved file, which a declaration diff cannot see.
//!
//! A batch of files changed on disk (a generator, a branch switch) is
//! narrowed the same way, diffing what the batch's files declared before
//! it was applied against what they declare after.
//!
//! Anything the diff cannot answer falls back to "every open file", which
//! is what the server did unconditionally before: a file with no baseline
//! (first save after startup), a file that declares no symbols at all
//! (Laravel config, routes, translations, Blade views, plain scripts), or
//! a workspace whose reference index is not built yet.
//!
//! The diff reads the last committed parse, and `didChange` parses run in
//! the background, so a save that lands before the newest keystroke has
//! been parsed is diffed once that parse is in the index (see
//! `saves_awaiting_parse` on `DiagnosticState`).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::Backend;
use crate::reference_index::ReferenceIndexKey;
use crate::types::ClassInfo;
use crate::util::{short_name, strip_fqn_prefix};

/// The symbols a file declared at a point in time.
///
/// Classes are kept as the `Arc<ClassInfo>` values the parse produced, so
/// capturing a baseline is a refcount bump rather than a deep copy, and
/// the diff can use the same `signature_eq` predicates the resolved-class
/// cache uses.  Global functions and constants are kept as names only:
/// `uri_globals_index` does not retain their signatures, so a file that
/// declares them always contributes those names to the affected set.
#[derive(Default)]
pub(crate) struct FileDeclarations {
    classes: Vec<Arc<ClassInfo>>,
    functions: Vec<String>,
    constants: Vec<String>,
    mentions_unguard: bool,
}

impl FileDeclarations {
    fn is_empty(&self) -> bool {
        self.classes.is_empty() && self.functions.is_empty() && self.constants.is_empty()
    }

    /// Whether `other` declares the same, as far as signatures tell.
    pub(crate) fn same_as(&self, other: &Self) -> bool {
        self.mentions_unguard == other.mentions_unguard
            && self.functions == other.functions
            && self.constants == other.constants
            && self.classes.len() == other.classes.len()
            && self
                .classes
                .iter()
                .zip(&other.classes)
                .all(|(a, b)| Arc::ptr_eq(a, b) || a.signature_eq(b))
    }
}

/// How what one or more files declare changed.
pub(crate) struct DeclarationChange {
    /// Every earlier state something may have been diagnosed against, or
    /// empty when none is known, in which case any file can be affected.
    pub(crate) before: Vec<Arc<FileDeclarations>>,
    pub(crate) after: Arc<FileDeclarations>,
}

/// Per-file declaration baselines, keyed by document URI.
pub(crate) type DeclarationBaselines = HashMap<String, Arc<FileDeclarations>>;

impl Backend {
    /// Record what `uri` declares right now, to diff against on save.
    ///
    /// Called when a file is opened (and after each save) so the next save
    /// knows what changed.  Without a baseline the save falls back to
    /// re-diagnosing every open file.
    pub(crate) fn capture_declaration_baseline(&self, uri: &str) {
        let declarations = self.declarations_for_uri(uri);
        self.diag
            .decl_baselines
            .lock()
            .insert(uri.to_string(), Arc::new(declarations));
    }

    /// Drop the declaration baseline for a closed file.
    pub(crate) fn clear_declaration_baseline(&self, uri: &str) {
        self.diag.decl_baselines.lock().remove(uri);
    }

    /// Take how what `uri` declares changed since it was last opened or
    /// saved, and re-baseline it for the next save.
    pub(crate) fn take_saved_change(&self, uri: &str) -> DeclarationChange {
        let after = Arc::new(self.declarations_for_uri(uri));
        let before = self
            .diag
            .decl_baselines
            .lock()
            .insert(uri.to_string(), Arc::clone(&after));
        DeclarationChange {
            before: before.into_iter().collect(),
            after,
        }
    }

    /// Remember what open files declare in their buffers, where that is not
    /// what they declared when last opened or saved: the closed files about
    /// to be diagnosed, or just diagnosed, are judged by it.
    pub(crate) fn note_unsaved_declarations(&self) {
        let open: Vec<String> = self.open_files.read().keys().cloned().collect();
        for uri in open {
            let now = self.declarations_for_uri(&uri);
            let baseline = self.diag.decl_baselines.lock().get(&uri).cloned();
            if !baseline.is_some_and(|saved| saved.same_as(&now)) {
                self.diag
                    .closed_files
                    .note_unsaved_seen(&uri, Arc::new(now));
            }
        }
    }

    /// The open files whose diagnostics can be affected by the save of
    /// `saved_uri` (which is itself excluded — the caller schedules it).
    pub(crate) fn open_files_affected_by_save(
        &self,
        saved_uri: &str,
        change: &DeclarationChange,
    ) -> Vec<String> {
        let uris: Vec<String> = self
            .open_files
            .read()
            .keys()
            .filter(|u| u.as_str() != saved_uri)
            .cloned()
            .collect();
        let readers = self.open_files_that_read_bodies_in(&[saved_uri]);
        self.narrow_to_affected(uris, &readers, change)
    }

    /// What the files a watched-file batch names declare right now, read
    /// before the batch is applied so
    /// [`Self::open_files_affected_by_reindex`] can diff against it.
    ///
    /// `uris` should hold every spelling the index may keep a file under.
    pub(crate) fn declarations_for_uris(&self, uris: &[String]) -> FileDeclarations {
        let mut merged = FileDeclarations::default();
        for uri in uris {
            let declarations = self.declarations_for_uri(uri);
            merged.classes.extend(declarations.classes);
            merged.functions.extend(declarations.functions);
            merged.constants.extend(declarations.constants);
            merged.mentions_unguard |= declarations.mentions_unguard;
        }
        merged
    }

    /// The open files whose diagnostics files changed on disk can affect.
    ///
    /// The same narrowing a save gets, applied to the whole batch at once.
    /// A file that was never parsed has no declarations to diff, so a batch
    /// of only such files falls back to every open file.
    pub(crate) fn open_files_affected_by_reindex(
        &self,
        changed_uris: &[&str],
        change: &DeclarationChange,
    ) -> Vec<String> {
        let uris: Vec<String> = self.open_files.read().keys().cloned().collect();
        let readers = self.open_files_that_read_bodies_in(changed_uris);
        self.narrow_to_affected(uris, &readers, change)
    }

    /// Keep the files of `uris` that `change` can affect.  `readers` are the
    /// files whose diagnostics read a body in a changed file.
    pub(crate) fn narrow_to_affected(
        &self,
        uris: Vec<String>,
        readers: &HashSet<String>,
        change: &DeclarationChange,
    ) -> Vec<String> {
        let DeclarationChange { before, after } = change;
        if uris.is_empty() || before.is_empty() {
            return uris;
        }
        if after.is_empty() && before.iter().all(|before| before.is_empty()) {
            // Nothing is declared here, so there is nothing to diff.  The
            // file may still be one whose *contents* other files depend on
            // (a Laravel config, translation, or route file), so keep the
            // conservative fan-out.
            return uris;
        }

        // A service provider can change the guard state without changing its signature.
        let guards_may_change =
            after.mentions_unguard || before.iter().any(|before| before.mentions_unguard);
        // A file that read a body declared here depends on it whether or
        // not it names anything the diff turned up.
        let (mut affected, mut others): (Vec<String>, Vec<String>) =
            uris.into_iter().partition(|uri| {
                readers.contains(uri.as_str())
                    || (guards_may_change
                        && self
                            .symbol_map_for(uri)
                            .is_some_and(|map| crate::laravel::mentions_assignment(&map)))
            });

        let mut keys = HashSet::new();
        for before in before {
            let mut changed = affected_reference_keys(before, after);
            if !changed.is_empty() {
                self.push_descendant_class_keys(before, after, &mut changed);
                keys.extend(changed);
            }
        }
        if keys.is_empty() {
            return affected;
        }

        let keys: Vec<ReferenceIndexKey> = keys.into_iter().collect();
        self.retain_reference_candidates(&keys, &mut others);
        affected.extend(others);
        affected
    }

    /// The open files whose last slow passes read a function or method
    /// body declared in any of `uris`.
    ///
    /// The declaration diff cannot see these: a method that declares a
    /// bare class and takes parameters has its body read for the type
    /// arguments the declaration leaves out, and what a by-reference
    /// parameter is left holding comes from the body too, so a body-only
    /// edit to a fully typed method can still change their callers.
    fn open_files_that_read_bodies_in(&self, uris: &[&str]) -> HashSet<String> {
        self.diag
            .bodies_read_from
            .lock()
            .iter()
            .filter(|(_, read)| uris.iter().any(|uri| read.contains(*uri)))
            .map(|(reader, _)| reader.clone())
            .collect()
    }

    /// Add the class keys of every transitive descendant of a changed
    /// class to `keys`.
    ///
    /// A grandchild names only its direct parent, so the class keys of
    /// the changed class never reach it; what it inherits changed all the
    /// same.  The descendant's own key reaches both the files that extend
    /// it and the files that use it.
    fn push_descendant_class_keys(
        &self,
        baseline: &FileDeclarations,
        current: &FileDeclarations,
        keys: &mut Vec<ReferenceIndexKey>,
    ) {
        let mut queue: std::collections::VecDeque<String> = baseline
            .classes
            .iter()
            .chain(current.classes.iter())
            .map(|class| class.fqn().to_string())
            .filter(|fqn| keys.contains(&ReferenceIndexKey::class_owned(fqn.clone())))
            .collect();
        if queue.is_empty() {
            return;
        }
        let mut seen: HashSet<String> = queue.iter().cloned().collect();
        let mut descendant_keys = HashSet::new();
        while let Some(fqn) = queue.pop_front() {
            self.for_each_indexed_child(&fqn, |child| {
                if seen.insert(child.to_string()) {
                    push_class_keys(&mut descendant_keys, child);
                    queue.push_back(child.to_string());
                }
            });
        }
        keys.extend(descendant_keys);
    }

    /// Collect the classes, functions, and constants `uri` currently
    /// contributes to the workspace indexes.
    pub(crate) fn declarations_for_uri(&self, uri: &str) -> FileDeclarations {
        let classes = self
            .symbols
            .uri_classes_index
            .read()
            .get(uri)
            .cloned()
            .unwrap_or_default();
        let (functions, constants) = self
            .symbols
            .uri_globals_index
            .read()
            .get(uri)
            .cloned()
            .unwrap_or_default();
        let is_laravel = self.resolved_class_cache.read().is_laravel_enabled();
        FileDeclarations {
            classes,
            functions,
            constants,
            mentions_unguard: is_laravel
                && self
                    .symbol_map_for(uri)
                    .is_some_and(|map| crate::laravel::mentions_unguard(&map)),
        }
    }
}

/// The reference-index keys naming everything whose meaning may have
/// changed between `baseline` and `current`.
fn affected_reference_keys(
    baseline: &FileDeclarations,
    current: &FileDeclarations,
) -> Vec<ReferenceIndexKey> {
    let mut keys = HashSet::new();

    // Global functions and constants: names only, so any file that
    // declares them contributes them on every save.
    for name in baseline.functions.iter().chain(current.functions.iter()) {
        push_name_keys(&mut keys, name, ReferenceIndexKey::function_owned);
    }
    for name in baseline.constants.iter().chain(current.constants.iter()) {
        push_name_keys(&mut keys, name, ReferenceIndexKey::Constant);
    }

    let mut seen_fqns = HashSet::new();
    for class in baseline.classes.iter().chain(current.classes.iter()) {
        let fqn = class.fqn();
        if !seen_fqns.insert(fqn) {
            continue;
        }

        match (
            find_class(&baseline.classes, fqn.as_str()),
            find_class(&current.classes, fqn.as_str()),
        ) {
            // Declared before and after: only the difference matters.
            (Some(old), Some(new)) => {
                if old.signature_eq(new) {
                    // The declaration is unchanged, but a method body may
                    // not be: a method with no declared return type has
                    // its type inferred from its body, so callers of one
                    // can observe a body-only edit.  Constructors are
                    // exempt — nothing consults their return type.
                    push_body_inferred_member_keys(&mut keys, new);
                    continue;
                }
                push_class_keys(&mut keys, &fqn);
                if old.class_level_signature_eq(new) {
                    push_changed_member_keys(&mut keys, old, new);
                } else {
                    // A new parent, a different `@mixin`, an edited class
                    // docblock: any member's resolution can shift.
                    push_all_member_keys(&mut keys, old);
                    push_all_member_keys(&mut keys, new);
                }
            }
            // Added or removed outright.
            _ => {
                push_class_keys(&mut keys, &fqn);
                push_all_member_keys(&mut keys, class);
            }
        }
    }

    keys.into_iter().collect()
}

fn find_class<'a>(classes: &'a [Arc<ClassInfo>], fqn: &str) -> Option<&'a ClassInfo> {
    classes
        .iter()
        .find(|class| class.fqn().as_str() == fqn)
        .map(Arc::as_ref)
}

fn push_class_keys(keys: &mut HashSet<ReferenceIndexKey>, fqn: &str) {
    push_name_keys(keys, fqn, ReferenceIndexKey::class_owned);
}

/// Push both the fully-qualified and the short spelling of `name`.
///
/// The index stores a reference under every spelling it could be written
/// as, including the short name for an unresolved reference, so a class
/// that a file could not resolve before this save is still matched.
fn push_name_keys(
    keys: &mut HashSet<ReferenceIndexKey>,
    name: &str,
    make: fn(String) -> ReferenceIndexKey,
) {
    let fqn = strip_fqn_prefix(name);
    if fqn.is_empty() {
        return;
    }
    keys.insert(make(fqn.to_string()));
    let short = short_name(fqn);
    if short != fqn {
        keys.insert(make(short.to_string()));
    }
}

/// Push the member key for `name` in both its static and instance form.
///
/// The index distinguishes the two, and a call site can spell a member
/// either way (including incorrectly, which is exactly the case a
/// diagnostic reports).
fn push_member_keys(keys: &mut HashSet<ReferenceIndexKey>, name: &str) {
    if name.is_empty() {
        return;
    }
    for is_static in [false, true] {
        keys.insert(ReferenceIndexKey::Member {
            name: name.to_string(),
            is_static,
        });
    }
}

fn push_all_member_keys(keys: &mut HashSet<ReferenceIndexKey>, class: &ClassInfo) {
    for method in class.methods.iter() {
        push_member_keys(keys, &method.name);
    }
    for prop in class.properties.iter() {
        push_member_keys(keys, prop.name.strip_prefix('$').unwrap_or(&prop.name));
    }
    for constant in class.constants.iter() {
        push_member_keys(keys, &constant.name);
    }
    if let Some(ref doc) = class.doc_members {
        for method in &doc.methods {
            push_member_keys(keys, &method.name);
        }
        for prop in &doc.properties {
            push_member_keys(keys, &prop.name);
        }
    }
}

/// Push the members that differ between two revisions of the same class.
///
/// Only valid when the class-level metadata is unchanged; a class-level
/// change can affect members that are identical on both sides.
fn push_changed_member_keys(
    keys: &mut HashSet<ReferenceIndexKey>,
    old: &ClassInfo,
    new: &ClassInfo,
) {
    for method in new.methods.iter() {
        match old.get_method(&method.name) {
            Some(previous) if previous.signature_eq(method) => {}
            _ => push_member_keys(keys, &method.name),
        }
    }
    for method in old.methods.iter() {
        if !new.has_method(&method.name) {
            push_member_keys(keys, &method.name);
        }
    }

    for prop in new.properties.iter() {
        let name = prop.name.strip_prefix('$').unwrap_or(&prop.name);
        match old.properties.iter().find(|p| p.name == prop.name) {
            Some(previous) if previous.signature_eq(prop) => {}
            _ => push_member_keys(keys, name),
        }
    }
    for prop in old.properties.iter() {
        if !new.properties.iter().any(|p| p.name == prop.name) {
            push_member_keys(keys, prop.name.strip_prefix('$').unwrap_or(&prop.name));
        }
    }

    for constant in new.constants.iter() {
        match old.constants.iter().find(|c| c.name == constant.name) {
            Some(previous) if previous.signature_eq(constant) => {}
            _ => push_member_keys(keys, &constant.name),
        }
    }
    for constant in old.constants.iter() {
        if !new.constants.iter().any(|c| c.name == constant.name) {
            push_member_keys(keys, &constant.name);
        }
    }

    // A body-only edit to an untyped method is invisible to the
    // comparisons above, but not to its callers.
    push_body_inferred_member_keys(keys, new);
}

/// Push the members whose type comes from a method body, and which a
/// signature comparison therefore cannot rule out as unchanged.
///
/// A `mixed` return (native or docblock) is treated the same as no
/// declared type: both fall through to body inference, so a body-only
/// edit to either can change the type callers see.
fn push_body_inferred_member_keys(keys: &mut HashSet<ReferenceIndexKey>, class: &ClassInfo) {
    for method in class.methods.iter() {
        if method.return_type.as_ref().is_none_or(|t| t.is_mixed())
            && !method.name.eq_ignore_ascii_case("__construct")
        {
            push_member_keys(keys, &method.name);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering;

    use super::*;

    /// A backend with two files open, the reference index built, and a
    /// declaration baseline captured for each.
    fn backend_with_open_files(files: &[(&str, &str)]) -> Backend {
        let backend = Backend::new_test();
        for (uri, content) in files {
            backend
                .open_files
                .write()
                .insert((*uri).to_string(), Arc::new((*content).to_string()));
            backend.update_ast(uri, content);
            backend.capture_declaration_baseline(uri);
        }
        backend
            .workspace_index
            .indexed
            .store(true, Ordering::Release);
        backend
    }

    fn save(backend: &Backend, uri: &str, content: &str) -> Vec<String> {
        backend
            .open_files
            .write()
            .insert(uri.to_string(), Arc::new(content.to_string()));
        backend.update_ast(uri, content);
        let mut affected =
            backend.open_files_affected_by_save(uri, &backend.take_saved_change(uri));
        affected.sort();
        affected
    }

    const CONSUMER: &str = "file:///project/Consumer.php";
    const BYSTANDER: &str = "file:///project/Bystander.php";
    const SERVICE: &str = "file:///project/Service.php";

    fn service(body: &str) -> String {
        format!("<?php\nnamespace App;\nclass Service {{\n{body}}}\n")
    }

    fn workspace(service_body: &str) -> Backend {
        backend_with_open_files(&[
            (SERVICE, &service(service_body)),
            (
                CONSUMER,
                "<?php\nnamespace App;\nclass Consumer {\n  public function run(Service $s): void { $s->handle(1); }\n}\n",
            ),
            (
                BYSTANDER,
                "<?php\nnamespace App;\nclass Bystander {\n  public function ping(): string { return 'pong'; }\n}\n",
            ),
        ])
    }

    #[cfg(feature = "laravel")]
    #[test]
    fn mass_assignment_consumers_refresh_when_a_provider_changes_unguard() {
        let boot = |body: &str| service(&format!("public function boot(): void {{ {body} }}"));
        let backend = backend_with_open_files(&[
            (SERVICE, &boot("")),
            (CONSUMER, "<?php Post::create($data);"),
            (BYSTANDER, "<?php echo 1;"),
        ]);
        backend
            .resolved_class_cache
            .write()
            .laravel_mut()
            .set_enabled(true);
        for body in ["Model::unguard();", "Model::unguard(false);", ""] {
            assert_eq!(save(&backend, SERVICE, &boot(body)), vec![CONSUMER]);
        }
        assert!(save(&backend, SERVICE, &boot("")).is_empty());
    }

    #[test]
    fn only_the_affected_files_reach_the_diagnostic_queue() {
        let backend = workspace("  public function handle(int $n): void {}\n");
        backend.init_complete.store(true, Ordering::Release);
        backend.diag.pending_uris.lock().clear();

        backend
            .open_files
            .write()
            .insert(SERVICE.to_string(), Arc::new(service("")));
        backend.update_ast(SERVICE, &service(""));
        backend.schedule_diagnostics_after_save(SERVICE);

        let pending = backend.diag.pending_uris.lock().clone();
        assert_eq!(
            pending.into_iter().collect::<Vec<_>>(),
            vec![CONSUMER.to_string()]
        );
    }

    #[test]
    fn signature_change_queues_only_files_that_use_the_class() {
        let backend = workspace("  public function handle(int $n): void {}\n");

        let affected = save(
            &backend,
            SERVICE,
            &service("  public function handle(int $n, string $s): void {}\n"),
        );

        assert_eq!(affected, vec![CONSUMER.to_string()]);
    }

    #[test]
    fn naming_the_changed_class_is_enough_to_be_requeued() {
        let backend = workspace("  public function handle(int $n): void {}\n");

        // Adding a member is a change to the class as a whole: a subclass
        // can gain a missing-implementation diagnostic from it without
        // ever mentioning the new member.  So every file that names the
        // class is requeued, and only those.
        let affected = save(
            &backend,
            SERVICE,
            &service(
                "  public function handle(int $n): void {}\n  public function other(): int { return 1; }\n",
            ),
        );

        assert_eq!(affected, vec![CONSUMER.to_string()]);
    }

    #[test]
    fn body_only_edit_of_a_typed_method_affects_nobody() {
        let backend = workspace("  public function handle(int $n): void { $x = 1; }\n");

        let affected = save(
            &backend,
            SERVICE,
            &service("  public function handle(int $n): void { $x = 2; }\n"),
        );

        assert!(affected.is_empty(), "got {affected:?}");
    }

    #[test]
    fn body_only_edit_of_an_untyped_method_reaches_its_callers() {
        // Without a declared return type the type comes from the body, so
        // a body edit can change what a caller resolves.
        let backend = workspace("  public function handle($n) { return 1; }\n");

        let affected = save(
            &backend,
            SERVICE,
            &service("  public function handle($n) { return 'one'; }\n"),
        );

        assert_eq!(affected, vec![CONSUMER.to_string()]);
    }

    #[tokio::test]
    async fn body_only_edit_of_a_typed_method_reaches_the_files_that_read_it() {
        // `wrap()` declares a bare `Collection`, so while `build()` is
        // inferred its body is read for the type arguments.
        let service_with = |ret: &str| {
            format!(
                "<?php\nnamespace App;\n/** @template T */\nclass Collection {{}}\nclass Service {{\n  public function wrap(array $items): Collection {{ return {ret}; }}\n}}\n"
            )
        };
        let consumer = "<?php\nnamespace App;\nclass Consumer {\n  public function build(Service $s) { return $s->wrap([1, 2]); }\n  public function run(Service $s): void { $this->build($s)->first(); }\n}\n";
        let bystander =
            "<?php\nnamespace App;\nclass Bystander {\n  public function wrap(): void {}\n}\n";
        let backend = backend_with_open_files(&[
            (SERVICE, &service_with("new Collection()")),
            (CONSUMER, consumer),
            (BYSTANDER, bystander),
        ]);
        for (uri, content) in [(CONSUMER, consumer), (BYSTANDER, bystander)] {
            backend
                .publish_diagnostics_for_file(uri, &Arc::new(content.to_string()))
                .await;
        }

        let affected = save(
            &backend,
            SERVICE,
            &service_with("/** @var Collection<int> */ new Collection()"),
        );

        assert_eq!(affected, vec![CONSUMER.to_string()]);
    }

    #[test]
    fn removing_a_class_reaches_the_files_that_referenced_it() {
        let backend = workspace("  public function handle(int $n): void {}\n");

        let affected = save(&backend, SERVICE, "<?php\nnamespace App;\n");

        assert_eq!(affected, vec![CONSUMER.to_string()]);
    }

    #[test]
    fn adding_a_class_reaches_the_files_that_could_not_resolve_it() {
        let backend = backend_with_open_files(&[
            (SERVICE, "<?php\nnamespace App;\n"),
            (
                CONSUMER,
                "<?php\nnamespace App;\nclass Consumer {\n  public function run(): Service { return new Service(); }\n}\n",
            ),
            (BYSTANDER, "<?php\nnamespace App;\nclass Bystander {}\n"),
        ]);

        let affected = save(
            &backend,
            SERVICE,
            "<?php\nnamespace App;\nclass Service {}\n",
        );

        assert_eq!(affected, vec![CONSUMER.to_string()]);
    }

    #[test]
    fn changing_a_parent_class_reaches_users_of_the_inherited_members() {
        let backend = backend_with_open_files(&[
            (
                SERVICE,
                "<?php\nnamespace App;\nclass Service {\n  public function handle(int $n): void {}\n}\n",
            ),
            (
                CONSUMER,
                // Uses `handle` without naming `Service` anywhere.
                "<?php\nnamespace App;\nclass Consumer {\n  public function run(Child $c): void { $c->handle(1); }\n}\n",
            ),
            (
                BYSTANDER,
                "<?php\nnamespace App;\nclass Child extends Service {}\n",
            ),
        ]);

        let affected = save(
            &backend,
            SERVICE,
            "<?php\nnamespace App;\nclass Service {\n  public function handle(int $n, int $m): void {}\n}\n",
        );

        assert_eq!(affected, vec![BYSTANDER.to_string(), CONSUMER.to_string()]);
    }

    // Cases adapted from laravel-lsp's MIT-licensed test suite.  A
    // grandchild names only its direct parent, so a change further up the
    // chain reaches it only through the inheritance graph.
    #[test]
    fn changing_a_grandparent_class_reaches_its_grandchildren() {
        let backend = backend_with_open_files(&[
            (
                SERVICE,
                "<?php\nnamespace App;\nabstract class Service {}\n",
            ),
            (
                CONSUMER,
                "<?php\nnamespace App;\nabstract class Middle extends Service {}\n",
            ),
            (
                BYSTANDER,
                "<?php\nnamespace App;\nclass Leaf extends Middle {}\n",
            ),
        ]);

        let affected = save(
            &backend,
            SERVICE,
            "<?php\nnamespace App;\nabstract class Service {\n  abstract public function run(): void;\n}\n",
        );

        assert_eq!(affected, vec![BYSTANDER.to_string(), CONSUMER.to_string()]);
    }

    #[test]
    fn changing_a_used_trait_reaches_the_users_of_the_trait_that_uses_it() {
        let backend = backend_with_open_files(&[
            (SERVICE, "<?php\nnamespace App;\ntrait Service {}\n"),
            (
                CONSUMER,
                "<?php\nnamespace App;\ntrait Middle {\n  use Service;\n}\n",
            ),
            (
                BYSTANDER,
                "<?php\nnamespace App;\nclass Leaf {\n  use Middle;\n}\n",
            ),
        ]);

        let affected = save(
            &backend,
            SERVICE,
            "<?php\nnamespace App;\ntrait Service {\n  abstract public function run(): void;\n}\n",
        );

        assert_eq!(affected, vec![BYSTANDER.to_string(), CONSUMER.to_string()]);
    }

    #[test]
    fn a_file_without_a_baseline_falls_back_to_every_open_file() {
        let backend = workspace("  public function handle(int $n): void {}\n");
        backend.clear_declaration_baseline(SERVICE);

        let affected = save(
            &backend,
            SERVICE,
            &service("  public function handle(int $n): void {}\n"),
        );

        assert_eq!(affected, vec![BYSTANDER.to_string(), CONSUMER.to_string()]);
    }

    #[test]
    fn a_file_that_declares_nothing_falls_back_to_every_open_file() {
        // Laravel config, translation, and route files declare no symbols
        // but other files still depend on their contents.
        let config = "file:///project/config/app.php";
        let backend = backend_with_open_files(&[
            (config, "<?php\nreturn ['name' => 'Acme'];\n"),
            (CONSUMER, "<?php\nnamespace App;\nclass Consumer {}\n"),
        ]);

        let affected = save(&backend, config, "<?php\nreturn ['name' => 'Other'];\n");

        assert_eq!(affected, vec![CONSUMER.to_string()]);
    }

    #[test]
    fn an_unindexed_workspace_falls_back_to_every_open_file() {
        let backend = workspace("  public function handle(int $n): void {}\n");
        backend
            .workspace_index
            .indexed
            .store(false, Ordering::Release);

        let affected = save(
            &backend,
            SERVICE,
            &service("  public function handle(int $n, int $m): void {}\n"),
        );

        assert_eq!(affected, vec![BYSTANDER.to_string(), CONSUMER.to_string()]);
    }

    #[test]
    fn a_changed_global_function_reaches_its_callers() {
        let helpers = "file:///project/helpers.php";
        let backend = backend_with_open_files(&[
            (
                helpers,
                "<?php\nnamespace App;\nfunction shout(string $s): string { return $s; }\n",
            ),
            (
                CONSUMER,
                "<?php\nnamespace App;\nclass Consumer {\n  public function run(): void { shout('hi'); }\n}\n",
            ),
            (BYSTANDER, "<?php\nnamespace App;\nclass Bystander {}\n"),
        ]);

        let affected = save(
            &backend,
            helpers,
            "<?php\nnamespace App;\nfunction shout(string $s, int $times): string { return $s; }\n",
        );

        assert_eq!(affected, vec![CONSUMER.to_string()]);
    }
}
