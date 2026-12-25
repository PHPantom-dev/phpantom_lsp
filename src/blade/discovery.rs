//! Discovery of the Blade templates and component classes a project ships.
//!
//! Laravel addresses a template by a dotted view name (`users.index`) and a
//! component by a tag name (`<x-forms.input>`), neither of which is written
//! anywhere in the project: both are string transforms of a file path. This
//! module performs those transforms once, over the configured view roots and
//! the registered component namespaces, so every consumer reads one index
//! instead of re-deriving names from disk per request.
//!
//! Nothing here resolves a class. A component entry records the FQN a tag
//! name *would* name; the caller loads and validates it through the usual
//! `find_or_load_class` pipeline, exactly as before.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::preprocessor::{ComponentBinding, ComponentParameter, ComponentTarget};
use crate::Backend;
use crate::class_lookup::Fqn;
use crate::composer::psr4_directories_for_namespace;
use crate::template::attribute_names::kebab_case;

/// The namespace tail Laravel looks for class-based components under when no
/// provider registers a namespace of its own.
pub(crate) const DEFAULT_COMPONENT_NAMESPACE_TAIL: &str = "View\\Components";

/// Which framework's naming rules a class is indexed under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ComponentKind {
    Blade,
    Livewire,
}

/// The templates and component classes a project makes addressable by name.
#[derive(Debug, Default)]
pub(crate) struct BladeDiscovery {
    /// View dot-name (`users.index`, `pkg::message`) → template file.
    ///
    /// One path per name: Laravel's `FileViewFinder` renders the first hit
    /// across the configured roots, so a name shadowed by an earlier root
    /// never reaches the file behind it.
    pub(crate) views: HashMap<String, PathBuf>,
    /// Component tag name (`alert`, `forms.input`, `pkg::calendar`) → the
    /// FQN of the class backing it.
    pub(crate) components: HashMap<String, String>,
    /// Livewire component name (`counter`, `admin.users`) → class FQN.
    pub(crate) livewire: HashMap<String, String>,
    /// Livewire view-based component name (`todo-list`,
    /// `pages::post.create`) → the file its class is written in: the
    /// template of a single-file or Volt component, the PHP file of a
    /// multi-file one.
    pub(crate) livewire_files: HashMap<String, PathBuf>,
    /// The directories [`Self::livewire_files`] was scanned from, so an
    /// edit that turns a template in one of them into a component (or back)
    /// is known to change the index.  Each is kept as spelled in
    /// [`Self::livewire_files`] and canonical.
    livewire_dirs: Vec<(PathBuf, PathBuf)>,
    /// [`Self::components`] again, keyed by [`class_key`] of the class
    /// path, for the names that reach a class without being the exact
    /// name it is indexed under.
    blade_by_class: HashMap<String, String>,
    /// [`Self::livewire`] keyed the same way as [`Self::blade_by_class`].
    livewire_by_class: HashMap<String, String>,
}

impl BladeDiscovery {
    /// The class an `<x-…>` tag name names.
    ///
    /// Laravel goes from the tag to the class rather than the other way
    /// round (`ComponentTagCompiler::guessClassName()` studly-cases each
    /// segment), so a name spelled differently from the one the class is
    /// indexed under can still reach it: `<x-last-24-hours>` and
    /// `<x-last24-hours>` both name `Last24Hours`.
    pub(crate) fn blade_component(&self, name: &str) -> Option<&String> {
        self.components.get(name).or_else(|| {
            let (prefix, path) = match name.split_once("::") {
                Some((prefix, path)) => (Some(prefix), path),
                None => (None, name),
            };
            let key = class_key(prefix, &studly_path(path));
            self.blade_by_class.get(&key).or_else(|| {
                // `<x-card>` falls through to `Card\Card`.
                let last = path.rsplit('.').next().unwrap_or(path);
                let index = format!("{key}\\{}", class_key(None, &studly_path(last)));
                self.blade_by_class.get(&index)
            })
        })
    }

    /// The class a `<livewire:…>` component name names, reached the way
    /// Livewire's `ComponentRegistry` reaches it: each segment studly-cased,
    /// then the same with `Index` appended.
    pub(crate) fn livewire_component(&self, name: &str) -> Option<&String> {
        self.livewire.get(name).or_else(|| {
            let key = class_key(None, &studly_path(name));
            self.livewire_by_class
                .get(&key)
                .or_else(|| self.livewire_by_class.get(&format!("{key}\\index")))
        })
    }

    /// What a Livewire component name names, in the order Livewire's
    /// `Factory` tries them: a class, then a view-based component.
    pub(crate) fn livewire_target(&self, name: &str) -> Option<LivewireTarget> {
        let name = name.replace('/', ".");
        if let Some(fqn) = self.livewire_component(&name) {
            return Some(LivewireTarget::Class(fqn.clone()));
        }
        self.livewire_files
            .get(&name)
            .map(|path| LivewireTarget::File(path.clone()))
    }

    /// Every Livewire component name the index holds, class-based and
    /// view-based, with what each names, sorted by name.
    pub(crate) fn livewire_names(&self) -> Vec<(String, LivewireTarget)> {
        let mut names: Vec<(String, LivewireTarget)> = self
            .livewire
            .iter()
            .map(|(name, fqn)| (name.clone(), LivewireTarget::Class(fqn.clone())))
            .collect();
        for (name, path) in &self.livewire_files {
            if !self.livewire.contains_key(name) {
                names.push((name.clone(), LivewireTarget::File(path.clone())));
            }
        }
        names.sort_by(|a, b| a.0.cmp(&b.0));
        names
    }
}

/// What a Livewire component name resolves to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LivewireTarget {
    /// A class-based component, by FQN.
    Class(String),
    /// A view-based component, by the file its anonymous class is written
    /// in.
    File(PathBuf),
}

/// The marker Livewire 4 accepts in front of a view-based component's file
/// or directory name, which the name it is addressed by leaves out.
const LIVEWIRE_ZAP: char = '\u{26A1}';

/// A path segment without Livewire 4's marker: the zap emoji, bare or with
/// either variation selector.
pub(crate) fn strip_zap(segment: &str) -> &str {
    segment
        .strip_prefix(LIVEWIRE_ZAP)
        .map(|rest| rest.trim_start_matches(['\u{FE0E}', '\u{FE0F}']))
        .unwrap_or(segment)
}

/// Whether a template carries its own component class: Livewire 4's
/// `Finder::hasValidSingleFileComponentSource()` looks for a `<?php` block
/// with a `new class` in it, and a Volt component written with the
/// functional API imports its functions from `Livewire\Volt` instead.
pub(crate) fn is_view_component_source(content: &str) -> bool {
    let Some(start) = content.find("<?php") else {
        return false;
    };
    let php = &content[start..];
    php.contains("Livewire\\Volt") || has_new_class(php)
}

/// Whether the template opens with the `<?php … ?>` block of a single-file
/// component whose class is written as `new class`: the class-based form of
/// a Livewire 4 or Volt component, which Livewire cuts out of the template
/// (`SingleFileParser::extractClassPortion()`, the first block up to the
/// first `?>`) and renders the rest with.
///
/// Only a block nothing but whitespace precedes counts, which is where
/// Livewire's own stubs write it: the template's body is wrapped in a
/// method of the class once the block closes, and markup before it would
/// have nowhere to go.
pub(crate) fn leading_class_block(content: &str) -> bool {
    let Some(block) = content.trim_start().strip_prefix("<?php") else {
        return false;
    };
    block
        .find("?>")
        .is_some_and(|end| has_new_class(&block[..end]))
}

/// Whether `php` holds `new class`, with any whitespace (or attributes,
/// which Livewire's own check skips) between the two words.
fn has_new_class(php: &str) -> bool {
    let mut rest = php;
    while let Some(at) = rest.find("new") {
        let before_ok = rest[..at]
            .chars()
            .next_back()
            .is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
        let after = &rest[at + 3..];
        if before_ok && class_follows_new(after) {
            return true;
        }
        rest = after;
    }
    false
}

/// Whether `uri` is where a component class lives: both conventions put
/// those files under a `Components/` or `Livewire/` directory, whatever root
/// namespace maps them.
pub(crate) fn is_component_class_uri(uri: &str) -> bool {
    uri.contains("/Components/") || uri.contains("/Livewire/")
}

/// Whether the text after a `new` keyword continues it as `new class`.
pub(crate) fn class_follows_new(after: &str) -> bool {
    if !after.starts_with(char::is_whitespace) {
        return false;
    }
    let mut tail = after.trim_start();
    while tail.starts_with("#[") {
        match tail.find(']') {
            Some(end) => tail = tail[end + 1..].trim_start(),
            None => break,
        }
    }
    tail.starts_with("class") && !tail[5..].starts_with(|c: char| c.is_alphanumeric() || c == '_')
}

/// The names a view-based component at `segments` (its path below the
/// directory it was found in, markers stripped) is addressable by: the
/// dotted path, and the shorter name an index or self-named component
/// also answers to (`posts/index` and `posts/posts` are both `posts`).
fn view_component_names(segments: &[&str]) -> Vec<String> {
    let mut names = vec![segments.join(".")];
    if let [lead @ .., parent, last] = segments
        && (*last == "index" || last == parent)
    {
        let mut shorter: Vec<&str> = lead.to_vec();
        shorter.push(parent);
        names.push(shorter.join("."));
    }
    names
}

/// A class path as both directions of the tag-to-class mapping agree on
/// it: case-insensitive like PHP's class lookup, under the tag prefix
/// when there is one.
fn class_key(prefix: Option<&str>, path: &str) -> String {
    match prefix {
        Some(prefix) => format!("{prefix}::{path}").to_lowercase(),
        None => path.to_lowercase(),
    }
}

/// `Str::studly()` applied to each dot-separated segment of a tag name,
/// joined as a namespace path: `forms.date-picker` → `forms\datepicker`.
/// Case is left alone, since [`class_key`] folds it anyway.
fn studly_path(name: &str) -> String {
    name.split('.')
        .map(|segment| segment.replace(['-', '_'], ""))
        .collect::<Vec<_>>()
        .join("\\")
}

impl Backend {
    /// The project's Blade discovery index, built on first use and reused
    /// until an edit invalidates it.
    pub(crate) fn blade_discovery(&self) -> Arc<BladeDiscovery> {
        self.cached_laravel_enumeration(
            &self.laravel.string_key_build_locks.blade_discovery,
            |cache| &cache.blade_discovery,
            |cache| &mut cache.blade_discovery,
            |discovery, uri| self.drop_blade_discovery_missing(discovery, uri),
            || Arc::new(self.build_blade_discovery()),
        )
    }

    /// Walk the view roots and the component namespaces and record every
    /// name they make addressable.
    fn build_blade_discovery(&self) -> BladeDiscovery {
        let mut discovery = BladeDiscovery {
            views: self.scan_view_names(),
            ..BladeDiscovery::default()
        };
        let namespaces = self.component_namespaces();
        let livewire_namespace = self
            .livewire_class_namespace()
            .trim_matches('\\')
            .to_string();
        let classes = self.classes_under(&namespaces, &livewire_namespace);

        for (prefix, namespace, fqn) in classes {
            let kind = if prefix.is_none() && namespace == livewire_namespace {
                ComponentKind::Livewire
            } else {
                ComponentKind::Blade
            };
            let Some(tail) = strip_namespace(&fqn, &namespace) else {
                continue;
            };
            let (target, by_class) = match kind {
                ComponentKind::Livewire => {
                    (&mut discovery.livewire, &mut discovery.livewire_by_class)
                }
                ComponentKind::Blade => (&mut discovery.components, &mut discovery.blade_by_class),
            };
            by_class
                .entry(class_key(prefix.as_deref(), tail))
                .or_insert_with(|| fqn.clone());
            for name in component_names_for_tail(tail, kind) {
                let key = match &prefix {
                    Some(prefix) => format!("{prefix}::{name}"),
                    None => name,
                };
                target.entry(key).or_insert_with(|| fqn.clone());
            }
        }

        let dirs = self.livewire_component_dirs();
        for (namespace, dir) in &dirs {
            scan_view_components(dir, namespace.as_deref(), &mut discovery.livewire_files);
        }
        discovery.livewire_dirs = dirs
            .into_iter()
            .map(|(_, dir)| {
                let canonical = crate::util::canonical_path_for_comparison(&dir);
                (dir, canonical)
            })
            .collect();

        discovery
    }

    /// The directories view-based Livewire components live in, as
    /// `(component namespace, directory)`, in the order Livewire's finder
    /// tries them: Livewire 4's component locations and namespaces, then the
    /// directories Volt mounts by default when Volt is installed
    /// (`config('livewire.view_path')` and `resources/views/pages`, which
    /// its published service provider passes to `Volt::mount()`).
    fn livewire_component_dirs(&self) -> Vec<(Option<String>, PathBuf)> {
        let settings = self.livewire_views();
        let mut dirs: Vec<(Option<String>, PathBuf)> = settings
            .locations
            .iter()
            .map(|location| (None, location.clone()))
            .chain(
                settings
                    .namespaces
                    .iter()
                    .map(|(namespace, dir)| (Some(namespace.clone()), dir.clone())),
            )
            .collect();
        if let Some(root) = self.laravel_root()
            && self.find_or_load_class("Livewire\\Volt\\Volt").is_some()
        {
            for mount in ["livewire", "pages"] {
                let dir = root.join("resources").join("views").join(mount);
                if !dirs.iter().any(|(_, known)| *known == dir) {
                    dirs.push((None, dir));
                }
            }
        }
        dirs
    }

    /// Drop the index when an edit to `uri` could have changed the names
    /// it holds.
    ///
    /// A content edit to a template the index already knows changes
    /// nothing about it, and rebuilding per keystroke would put a walk of
    /// every view root back on the edit path. A template the index has
    /// never seen, a component class, or a change to where the roots and
    /// namespaces are does change it.
    pub(crate) fn refresh_blade_discovery(&self, uri: &str) {
        // A component class is addressable the moment its file exists.
        let structural = uri.contains("/config/view.php")
            || uri.contains("/config/livewire.php")
            || is_component_class_uri(uri);
        if !structural {
            // Nothing built yet means nothing to drop, and a build under way
            // looks at the edit once it is done.
            if let Some(discovery) = self.built_blade_discovery() {
                self.drop_blade_discovery_missing(&discovery, uri);
            }
            return;
        }
        self.forget_blade_discovery();
    }

    /// Drop the index when it lacks a name the template at `uri` has.
    ///
    /// Not to be called with the cache locked: the view roots are cached in
    /// the same lock, and a second read taken while a writer is queued parks
    /// behind that writer, which in turn waits on the first read.
    fn drop_blade_discovery_missing(&self, discovery: &BladeDiscovery, uri: &str) {
        if !uri.ends_with(".blade.php") && !uri.contains("/views/") {
            return;
        }
        // A template outside every view root contributes no name at
        // all, so the index is as correct without it as with it.
        let known = self
            .view_names_for_blade_uri(uri)
            .iter()
            .all(|name| discovery.views.contains_key(name));
        if !known || self.livewire_component_status_changed(uri, discovery) {
            self.forget_blade_discovery();
        }
    }

    /// Drop the index when the file deleted at `uri` could have given it a
    /// name.
    pub(crate) fn forget_deleted_blade_source(&self, uri: &str) {
        if uri.ends_with(".blade.php") || is_component_class_uri(uri) {
            self.forget_blade_discovery();
        }
    }

    pub(crate) fn forget_blade_discovery(&self) {
        let mut cache = self.laravel.string_key_cache.write();
        cache.blade_discovery.forget();
        // Listed from the index.
        cache.view_names.forget();
        // The block index is keyed by the very names that just changed.
        cache.blade_blocks.forget();
    }

    /// Whether an edit to the template at `uri` made it a view-based
    /// Livewire component the index does not list, or stopped it being one
    /// the index does.  A new component file usually starts out empty, so
    /// its class arrives in an edit to a template the index already knows.
    fn livewire_component_status_changed(&self, uri: &str, discovery: &BladeDiscovery) -> bool {
        let Some(path) = crate::util::uri_to_path(uri) else {
            return false;
        };
        // The template's place below each directory it sits in, as the
        // directory's spelling in the index plus the path below it.  The
        // URI can spell the workspace differently from the index (an 8.3
        // short name or another drive-letter case on Windows, `/private/var`
        // on macOS), so a raw miss is retried with both sides canonical.
        let below = |canonical: bool, path: &Path| -> Vec<(PathBuf, PathBuf)> {
            discovery
                .livewire_dirs
                .iter()
                .filter_map(|(raw, canon)| {
                    let dir = if canonical { canon } else { raw };
                    let rel = path.strip_prefix(dir).ok()?;
                    Some((raw.clone(), rel.to_path_buf()))
                })
                .collect()
        };
        let mut places = below(false, &path);
        if places.is_empty() {
            places = below(true, &crate::util::canonical_path_for_comparison(&path));
        }
        if places.is_empty() {
            return false;
        }
        let is_component = self
            .get_file_content_arc(uri)
            .is_some_and(|content| is_view_component_source(&content));
        let indexed = discovery.livewire_files.values().any(|file| {
            places
                .iter()
                .any(|(dir, rel)| file.strip_prefix(dir).is_ok_and(|below| below == rel))
        });
        is_component != indexed
    }

    /// The template file a view name renders, as recorded by the index.
    pub(crate) fn blade_view_path(&self, name: &str) -> Option<PathBuf> {
        self.blade_discovery().views.get(name).cloned()
    }

    /// Every view name in the project, sorted.
    pub(crate) fn blade_view_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .blade_discovery()
            .views
            .keys()
            .filter(|name| !super::component_names::is_anonymous_path_view_name(name))
            .cloned()
            .collect();
        names.sort();
        names
    }

    /// The class an `<x-…>` tag name names, if the project ships one.
    pub(crate) fn blade_component_fqn(&self, tag: &str) -> Option<String> {
        self.blade_discovery().blade_component(tag).cloned()
    }

    /// The class a `<livewire:…>` component name names, if the project
    /// ships one.
    pub(crate) fn livewire_component_fqn(&self, name: &str) -> Option<String> {
        self.blade_discovery().livewire_component(name).cloned()
    }

    /// Every Livewire component name the project has: the class-based and
    /// view-based ones, and the aliases providers register, sorted.
    pub(crate) fn livewire_component_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .blade_discovery()
            .livewire_names()
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        names.extend(
            self.laravel
                .provider_resources
                .read()
                .livewire_aliases
                .iter()
                .cloned(),
        );
        names.sort();
        names.dedup();
        names
    }

    /// What a Livewire component name names, class-based or view-based.
    pub(crate) fn livewire_component_target(&self, name: &str) -> Option<LivewireTarget> {
        self.blade_discovery().livewire_target(name)
    }

    /// The class a Livewire component name names: a class-based
    /// component's own, or the one a single-file component's template
    /// declares once it has been parsed.
    pub(crate) fn livewire_tag_class(&self, name: &str) -> Option<String> {
        self.livewire_target_class(self.livewire_component_target(name)?)
    }

    fn livewire_target_class(&self, target: LivewireTarget) -> Option<String> {
        match target {
            LivewireTarget::Class(fqn) => Some(fqn),
            LivewireTarget::File(path) => {
                let fqn = if path.to_string_lossy().ends_with(".blade.php") {
                    super::view_component_class_name_for_path(&path)
                } else {
                    self.register_multi_file_class(&path)
                };
                self.find_or_load_class(&fqn)?;
                Some(fqn)
            }
        }
    }

    /// The discovery index, but only when one is already built.
    ///
    /// For the callers that run on the edit path: building the index walks
    /// every view root and the whole class index, which a keystroke (or a
    /// parallel index worker, which invalidates the index as it goes) must
    /// not pay for.
    fn built_blade_discovery(&self) -> Option<Arc<BladeDiscovery>> {
        self.laravel
            .string_key_cache
            .read()
            .blade_discovery
            .get()
            .cloned()
    }

    /// Resolve every component tag `content` references to the class
    /// behind it, as `(tag as written, target)` pairs sorted by tag.
    ///
    /// Part of a template's cached scope rather than something the
    /// preprocessor looks up, for the same reason its injected variables
    /// are: the serial refresh passes own project-wide enumeration and
    /// `update_ast` only reads what they cached.
    pub(crate) fn resolve_component_tags(&self, content: &str) -> Vec<(String, ComponentTarget)> {
        let tags = super::component_tags::referenced_tags(content);
        if tags.is_empty() {
            // Nothing to look up, and asking for the index would build it
            // for a template that has no use for it.
            return Vec::new();
        }
        let discovery = self.blade_discovery();
        let mut resolved: Vec<(String, ComponentTarget)> = tags
            .into_iter()
            .filter_map(|tag| {
                let target = self.component_tag_target(&tag, &discovery)?;
                Some((tag, target))
            })
            .collect();
        resolved.sort_by(|a, b| a.0.cmp(&b.0));
        resolved
    }

    /// The class a tag written as `x-alert` or `livewire:counter` names,
    /// and the call its attributes fill.
    fn component_tag_target(
        &self,
        tag: &str,
        discovery: &BladeDiscovery,
    ) -> Option<ComponentTarget> {
        if let Some(name) = tag.strip_prefix("livewire:") {
            let fqn = self.livewire_target_class(discovery.livewire_target(name)?)?;
            // Livewire builds the component through the container and
            // hands the tag's attributes to `mount()`.
            let binding = self
                .component_signature(&fqn, "mount")
                .map_or(ComponentBinding::Declare, ComponentBinding::Mount);
            return Some(ComponentTarget { fqn, binding });
        }
        let name = tag.strip_prefix("x-")?;
        if let Some(fqn) = discovery.blade_component(name) {
            let binding = self
                .component_signature(fqn, "__construct")
                .map_or(ComponentBinding::Declare, ComponentBinding::Construct);
            return Some(ComponentTarget {
                fqn: fqn.clone(),
                binding,
            });
        }
        // No class backs the tag, but a template addressed by it does:
        // Laravel renders that through `AnonymousComponent`, whose own
        // constructor takes the view name and the data rather than the
        // attributes, so the tag declares the variable without a call.
        let anonymous = self.anonymous_component_namespaces();
        super::component_names::view_names_for_component_tag(name, &anonymous)
            .iter()
            .any(|view| discovery.views.contains_key(view))
            .then(|| ComponentTarget {
                fqn: super::ANONYMOUS_COMPONENT.to_string(),
                binding: ComponentBinding::Declare,
            })
    }

    /// The parameters of `class`'s `method`, as the attributes of a tag
    /// that renders it have to fill them.
    ///
    /// `None` when the class cannot be read at all, which leaves the tag
    /// declaring `$component` without claiming anything about its
    /// arguments.  A class that simply declares no such method has an
    /// empty parameter list: Laravel still constructs it, and a tag
    /// passing attributes to it is passing them to the attribute bag.
    fn component_signature(&self, fqn: &str, method: &str) -> Option<Vec<ComponentParameter>> {
        let class = self.find_or_load_class(fqn.trim_matches('\\'))?;
        let loader = |name: Fqn<'_>| self.find_or_load_class(&name);
        let resolved = crate::virtual_members::resolve_class_fully_maybe_cached(
            &class,
            &loader,
            Some(&self.resolved_class_cache),
        );
        let Some(signature) = resolved
            .methods
            .iter()
            .find(|candidate| candidate.name.eq_ignore_ascii_case(method))
        else {
            return Some(Vec::new());
        };

        let mut parameters = Vec::with_capacity(signature.parameters.len());
        for param in signature.parameters.iter() {
            // A variadic parameter collects what is left over
            // positionally, so no attribute names it.
            if param.is_variadic {
                continue;
            }
            let fallback = match param
                .is_required
                .then(|| container_argument(param.type_hint.as_ref()))
                .flatten()
            {
                Some(ContainerArgument::Null) => Some("null".to_string()),
                Some(ContainerArgument::Resolve(class)) => {
                    // Without the helper to name it with, there is no way
                    // to say the container fills this one — and reporting
                    // it missing would be wrong — so the tag makes no call
                    // at all.
                    if !self.has_container_resolve_helper() {
                        return None;
                    }
                    Some(format!("resolve(\\{class}::class)"))
                }
                None => None,
            };
            parameters.push(ComponentParameter {
                name: param.name.trim_start_matches('$').to_string(),
                fallback,
            });
        }
        Some(parameters)
    }

    /// Whether the project has Laravel's `resolve()` helper, which is how
    /// the virtual PHP spells "the container builds this one".
    fn has_container_resolve_helper(&self) -> bool {
        self.find_or_load_function(&["resolve"]).is_some()
    }

    /// A [`super::preprocessor::ComponentResolver`] over the index the
    /// project already has: whatever a refresh pass cached for this
    /// template, and the live discovery index when one is built.
    ///
    /// The live index leads, so a tag typed since the last refresh pass
    /// resolves on the next keystroke rather than at the next save.
    pub(crate) fn blade_component_resolver<'a>(
        &self,
        cached: &'a [(String, ComponentTarget)],
    ) -> BladeComponentResolver<'a, '_> {
        BladeComponentResolver {
            backend: self,
            discovery: self.built_blade_discovery(),
            cached,
        }
    }

    /// Every configured view root and provider-registered view directory,
    /// scanned into dot-notation names, plus the anonymous component paths
    /// outside them under the namespace each is read by.
    fn scan_view_names(&self) -> HashMap<String, PathBuf> {
        let mut views = HashMap::new();
        for root in self.laravel_view_roots().iter() {
            merge_view_root(&root.path, "", &mut views);
        }
        for res in &self.laravel_view_namespace_dirs() {
            merge_view_root(&res.path, &res.namespace, &mut views);
        }
        for (namespace, path) in self.anonymous_component_view_roots() {
            merge_view_root(&path, &namespace, &mut views);
        }
        views
    }

    /// The namespaces class-based components are looked up in, as
    /// `(tag prefix, namespace)`: the ones providers registered through
    /// `Blade::componentNamespace()`, then the application's own
    /// `App\View\Components` convention, which has no prefix.
    fn component_namespaces(&self) -> Vec<(Option<String>, String)> {
        let mut namespaces: Vec<(Option<String>, String)> = self
            .laravel
            .provider_resources
            .read()
            .class_component_namespaces
            .iter()
            .map(|(prefix, namespace)| {
                (
                    Some(prefix.clone()),
                    namespace.trim_matches('\\').to_string(),
                )
            })
            .collect();
        namespaces.push((
            None,
            format!(
                "{}{DEFAULT_COMPONENT_NAMESPACE_TAIL}",
                self.application_namespace()
            ),
        ));
        namespaces
    }

    /// The class FQNs living under each requested namespace, as
    /// `(tag prefix, namespace, FQN)`.
    ///
    /// Two sources, because neither covers the other's blind spot: the
    /// directory a PSR-4 mapping puts the namespace in finds a class the
    /// classmap has no entry for (a project that never ran
    /// `composer dump-autoload`), and the class index finds one whose
    /// namespace no PSR-4 mapping of the project's own `composer.json`
    /// covers (a vendor package that registered a component namespace).
    fn classes_under(
        &self,
        namespaces: &[(Option<String>, String)],
        livewire_namespace: &str,
    ) -> Vec<(Option<String>, String, String)> {
        let mut targets: Vec<(Option<String>, String)> = namespaces.to_vec();
        targets.push((None, livewire_namespace.to_string()));

        let mut classes = Vec::new();
        for (prefix, namespace) in &targets {
            for fqn in self.classes_in_namespace_dir(namespace) {
                classes.push((prefix.clone(), namespace.clone(), fqn));
            }
        }

        // One pass over the class index for all namespaces at once: it holds
        // every class in the project and re-walking it per namespace would
        // multiply the cost of a cache build for no gain.
        let index = self.fqn_uri_index().read();
        for (fqn, _) in index.iter() {
            for (prefix, namespace) in &targets {
                if strip_namespace(fqn, namespace).is_some() {
                    classes.push((prefix.clone(), namespace.clone(), fqn.to_string()));
                }
            }
        }

        classes
    }

    /// The classes in the directories a PSR-4 mapping puts `namespace` in.
    ///
    /// Empty when no mapping covers it, which is the normal case for a
    /// vendor package's namespace: the class index picks those up instead.
    fn classes_in_namespace_dir(&self, namespace: &str) -> Vec<String> {
        let Some(root) = self.workspace_root().read().clone() else {
            return Vec::new();
        };
        let mut classes = Vec::new();
        for dir in self.namespace_directories(&root, namespace) {
            collect_class_files(&dir, &dir, namespace, &mut classes);
        }
        classes
    }

    /// Resolve `namespace` to every directory the project's own PSR-4
    /// mappings put it in, taking the longest matching prefix so a nested
    /// mapping wins over a root one, and every directory of an array
    /// mapping (`"App\\": ["app/", "src/"]`) at that prefix length.
    fn namespace_directories(&self, root: &Path, namespace: &str) -> Vec<PathBuf> {
        let namespace = namespace.trim_matches('\\');
        let mappings = self.psr4_mappings().read();
        let mut best_len: Option<usize> = None;
        let mut dirs = Vec::new();
        for (mapping, dir) in psr4_directories_for_namespace(&mappings, root, namespace) {
            let prefix_len = mapping.prefix.trim_matches('\\').len();
            match best_len {
                Some(len) if prefix_len < len => break,
                _ => {}
            }
            best_len = Some(prefix_len);
            if dir.is_dir() {
                dirs.push(dir);
            }
        }
        dirs
    }
}

/// What Laravel's container passes for a required parameter no attribute
/// filled.
enum ContainerArgument {
    /// A nullable parameter the container leaves unset.
    Null,
    /// A class the container builds, by name.
    Resolve(String),
}

/// What the container would pass for a required parameter a component tag
/// left out, which is what Laravel does as soon as a tag's attributes do
/// not cover every parameter (`Component::resolveComponent` hands the
/// whole thing to the container rather than calling `new` itself).
///
/// `None` for a parameter the container cannot build either: that one is
/// genuinely missing, and reporting it is right.
fn container_argument(type_hint: Option<&crate::php_type::PhpType>) -> Option<ContainerArgument> {
    let type_hint = type_hint?;
    if type_hint.accepts_null() {
        return Some(ContainerArgument::Null);
    }
    let class = type_hint.class_name()?;
    Some(ContainerArgument::Resolve(
        class.trim_matches('\\').to_string(),
    ))
}

/// Resolves a component tag against the project's Blade indexes without
/// building any of them. See [`Backend::blade_component_resolver`].
pub(crate) struct BladeComponentResolver<'a, 'b> {
    backend: &'b Backend,
    discovery: Option<Arc<BladeDiscovery>>,
    cached: &'a [(String, ComponentTarget)],
}

impl BladeComponentResolver<'_, '_> {
    fn resolve(&self, tag: &str) -> Option<ComponentTarget> {
        if let Some(discovery) = &self.discovery
            && let Some(target) = self.backend.component_tag_target(tag, discovery)
        {
            return Some(target);
        }
        self.cached
            .iter()
            .find(|(cached_tag, _)| cached_tag == tag)
            .map(|(_, target)| target.clone())
    }
}

impl super::preprocessor::ComponentResolver for BladeComponentResolver<'_, '_> {
    fn x_component(&self, tag: &str) -> Option<ComponentTarget> {
        self.resolve(&format!("x-{tag}"))
    }

    fn livewire_component(&self, name: &str) -> Option<ComponentTarget> {
        self.resolve(&format!("livewire:{name}"))
    }
}

/// Scan one view root into dot-notation names and fold it into `views`,
/// leaving names an earlier root already claimed alone.
fn merge_view_root(root: &Path, namespace: &str, views: &mut HashMap<String, PathBuf>) {
    let mut local = HashMap::new();
    collect_view_files(root, root, namespace, &mut local);
    for (name, path) in local {
        views.entry(name).or_insert(path);
    }
}

/// Recursively record every template under `dir` by the name it renders as.
///
/// Within one root a `.blade.php` file wins over a `.php` file of the same
/// name, matching the extension order `FileViewFinder` tries.
fn collect_view_files(
    base: &Path,
    dir: &Path,
    namespace: &str,
    out: &mut HashMap<String, PathBuf>,
) {
    walk_files(base, dir, &mut |path, rel| {
        let is_blade = rel.ends_with(".blade.php");
        let Some(stem) = rel
            .strip_suffix(".blade.php")
            .or_else(|| rel.strip_suffix(".php"))
        else {
            return;
        };
        let dotted = stem.replace([std::path::MAIN_SEPARATOR, '/'], ".");
        // An empty namespace means the app's own view roots, where names
        // are used bare (`admin.permissions.index`). Package views use the
        // `namespace::name` form.
        let name = if namespace.is_empty() {
            dotted
        } else {
            format!("{namespace}::{dotted}")
        };
        match out.entry(name) {
            std::collections::hash_map::Entry::Vacant(slot) => {
                slot.insert(path.to_path_buf());
            }
            std::collections::hash_map::Entry::Occupied(mut slot) => {
                if is_blade {
                    slot.insert(path.to_path_buf());
                }
            }
        }
    });
}

/// Record every view-based Livewire component under `dir` by the names it
/// is addressable by, under `namespace` when the directory is a component
/// namespace, leaving names an earlier directory already claimed alone.
///
/// A single-file component is a template that carries its own class; a
/// multi-file one is a directory holding `name.php` and `name.blade.php`,
/// named after the directory.
fn scan_view_components(dir: &Path, namespace: Option<&str>, out: &mut HashMap<String, PathBuf>) {
    let mut local: Vec<(Vec<String>, PathBuf)> = Vec::new();
    walk_files(dir, dir, &mut |path, rel| {
        let segments: Vec<&str> = rel
            .split([std::path::MAIN_SEPARATOR, '/'])
            .filter(|segment| !segment.is_empty())
            .collect();
        let Some((file, parents)) = segments.split_last() else {
            return;
        };
        let parents: Vec<String> = parents.iter().map(|s| strip_zap(s).to_string()).collect();
        if let Some(stem) = file.strip_suffix(".blade.php") {
            let is_component = crate::util::read_file_to_string(path)
                .is_ok_and(|content| is_view_component_source(&content));
            if is_component {
                let mut name = parents;
                name.push(strip_zap(stem).to_string());
                local.push((name, path.to_path_buf()));
            }
        } else if let Some(stem) = file.strip_suffix(".php")
            && parents.last().is_some_and(|parent| parent == stem)
            && path.with_file_name(format!("{stem}.blade.php")).is_file()
        {
            local.push((parents, path.to_path_buf()));
        }
    });
    // The walk order is the filesystem's, so sort for a stable winner when
    // two files answer to one name.
    local.sort();
    for (segments, path) in local {
        let segments: Vec<&str> = segments.iter().map(String::as_str).collect();
        for name in view_component_names(&segments) {
            let key = match namespace {
                Some(namespace) => format!("{namespace}::{name}"),
                None => name,
            };
            out.entry(key).or_insert_with(|| path.clone());
        }
    }
}

/// Recursively record the FQN of every `.php` file under `dir`, treating
/// the path below `base` as the namespace tail below `namespace`.
fn collect_class_files(base: &Path, dir: &Path, namespace: &str, out: &mut Vec<String>) {
    walk_files(base, dir, &mut |_path, rel| {
        let Some(stem) = rel.strip_suffix(".php") else {
            return;
        };
        let tail = stem.replace([std::path::MAIN_SEPARATOR, '/'], "\\");
        if tail.is_empty() {
            return;
        }
        out.push(format!("{namespace}\\{tail}"));
    });
}

/// Hand every file under `dir` to `visit`, with its path below `base` as
/// a relative string. Directories that cannot be read are skipped.
fn walk_files(base: &Path, dir: &Path, visit: &mut dyn FnMut(&Path, &str)) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        // Recurse only into real directories: following a link back up the
        // tree would re-enter it until the kernel's symlink limit stops the
        // walk.  A linked file is still visited, through the link.
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            walk_files(base, &path, visit);
            continue;
        }
        let Some(rel) = path.strip_prefix(base).ok().and_then(|rel| rel.to_str()) else {
            continue;
        };
        visit(&path, rel);
    }
}

/// The part of `fqn` below `namespace`, or `None` when it lives elsewhere.
fn strip_namespace<'a>(fqn: &'a str, namespace: &str) -> Option<&'a str> {
    let namespace = namespace.trim_matches('\\');
    if namespace.is_empty() {
        return Some(fqn.trim_start_matches('\\'));
    }
    let fqn = fqn.trim_start_matches('\\');
    fqn.get(..namespace.len())
        .filter(|head| head.eq_ignore_ascii_case(namespace))
        .and_then(|_| fqn[namespace.len()..].strip_prefix('\\'))
        .filter(|rest| !rest.is_empty())
}

/// The names a class tail is addressable by: the kebab-dotted form of its
/// path (`Forms\DatePicker` → `forms.date-picker`), plus the shorter name
/// an index component also answers to.
///
/// Both frameworks let a name that resolves to nothing fall through to a
/// class one directory deeper, but they spell that class differently:
/// Blade repeats the directory name (`<x-card>` reaches `Card\Card`, via
/// `ComponentTagCompiler::componentClass()`) and Livewire appends `Index`
/// (`<livewire:posts>` reaches `Posts\Index`, via
/// `ComponentRegistry::getNameAndClass()`).
fn component_names_for_tail(tail: &str, kind: ComponentKind) -> Vec<String> {
    let segments: Vec<&str> = tail.split('\\').filter(|s| !s.is_empty()).collect();
    if segments.is_empty() {
        return Vec::new();
    }
    let dotted = |segments: &[&str]| {
        segments
            .iter()
            .map(|segment| kebab_case(segment))
            .collect::<Vec<_>>()
            .join(".")
    };
    let mut names = vec![dotted(&segments)];
    if segments.len() >= 2 {
        let last = segments[segments.len() - 1];
        let is_index = match kind {
            ComponentKind::Blade => last.eq_ignore_ascii_case(segments[segments.len() - 2]),
            ComponentKind::Livewire => last.eq_ignore_ascii_case("index"),
        };
        if is_index {
            names.push(dotted(&segments[..segments.len() - 1]));
        }
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::write_file_at;

    fn backend_at(root: &Path) -> Backend {
        let (mappings, _) = crate::composer::parse_composer_json(root);
        Backend::new_test_with_workspace(root.to_path_buf(), mappings)
    }

    #[test]
    fn a_nested_class_is_addressable_by_its_dotted_path() {
        assert_eq!(
            component_names_for_tail("Forms\\DatePicker", ComponentKind::Blade),
            vec!["forms.date-picker"]
        );
    }

    /// Each framework spells its index component differently, so neither
    /// rule may leak into the other's map.
    #[test]
    fn an_index_component_is_addressable_both_ways() {
        assert_eq!(
            component_names_for_tail("Card\\Card", ComponentKind::Blade),
            vec!["card.card", "card"]
        );
        assert_eq!(
            component_names_for_tail("Posts\\Index", ComponentKind::Livewire),
            vec!["posts.index", "posts"]
        );
        assert_eq!(
            component_names_for_tail("Posts\\Index", ComponentKind::Blade),
            vec!["posts.index"]
        );
        assert_eq!(
            component_names_for_tail("Card\\Card", ComponentKind::Livewire),
            vec!["card.card"]
        );
    }

    /// Livewire's own check: a `<?php` block with a `new class` in it,
    /// attributes and all, or a Volt component's functional API.
    #[test]
    fn a_template_carrying_its_class_is_a_component() {
        assert!(is_view_component_source(
            "<?php\nnew class extends Component {};\n?>\n<div></div>"
        ));
        assert!(is_view_component_source(
            "<?php new #[Layout('app')] #[Title('x')]\n  class extends Component {}; ?>"
        ));
        assert!(is_view_component_source(
            "<?php use function Livewire\\Volt\\{state}; state(['a' => 1]); ?>"
        ));
        assert!(!is_view_component_source("<div>new class</div>"));
        assert!(!is_view_component_source("<?php renew classes(); ?>"));
        assert!(!is_view_component_source("<?php new classic(); ?>"));
    }

    #[test]
    fn a_view_based_component_answers_to_its_index_and_self_named_forms() {
        assert_eq!(view_component_names(&["counter"]), vec!["counter"]);
        assert_eq!(
            view_component_names(&["admin", "stats", "index"]),
            vec!["admin.stats.index", "admin.stats"]
        );
        assert_eq!(
            view_component_names(&["card", "card"]),
            vec!["card.card", "card"]
        );
        assert_eq!(view_component_names(&["index"]), vec!["index"]);
        assert_eq!(strip_zap("\u{26A1}\u{FE0F}card"), "card");
        assert_eq!(strip_zap("card"), "card");
    }

    #[test]
    fn views_are_indexed_by_dot_name() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write_file_at(
            root,
            "composer.json",
            r#"{"autoload":{"psr-4":{"App\\":"app/"}}}"#,
        );
        write_file_at(root, "resources/views/users/index.blade.php", "");
        write_file_at(root, "resources/views/components/alert.blade.php", "");

        let backend = backend_at(root);
        let discovery = backend.blade_discovery();
        assert_eq!(
            discovery.views.get("users.index"),
            Some(&root.join("resources/views/users/index.blade.php"))
        );
        assert!(discovery.views.contains_key("components.alert"));
    }

    /// A project that points `config/view.php` at its own directory has
    /// templates outside `resources/views`, and they are addressed by the
    /// same bare names.
    #[test]
    fn views_are_indexed_from_every_configured_root() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write_file_at(root, "composer.json", "{}");
        write_file_at(
            root,
            "config/view.php",
            "<?php\nreturn [\n 'paths' => [\n  base_path('resources/backoffice/views'),\n  resource_path('views'),\n ],\n];\n",
        );
        write_file_at(
            root,
            "resources/backoffice/views/admin/permissions/index.blade.php",
            "",
        );
        write_file_at(root, "resources/views/welcome.blade.php", "");

        let names = backend_at(root).blade_view_names();
        assert!(names.contains(&"admin.permissions.index".to_string()));
        assert!(names.contains(&"welcome".to_string()));
    }

    #[test]
    fn a_blade_template_wins_over_a_plain_php_view_of_the_same_name() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write_file_at(root, "composer.json", "{}");
        write_file_at(root, "resources/views/welcome.php", "");
        write_file_at(root, "resources/views/welcome.blade.php", "");

        let backend = backend_at(root);
        assert_eq!(
            backend.blade_view_path("welcome"),
            Some(root.join("resources/views/welcome.blade.php"))
        );
    }

    /// Rebuilding walks every view root, so a keystroke in a template the
    /// index already holds must not trigger one.
    #[test]
    fn editing_a_known_template_keeps_the_index() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write_file_at(root, "composer.json", "{}");
        write_file_at(root, "resources/views/welcome.blade.php", "");

        let backend = backend_at(root);
        let cached = |backend: &Backend| {
            backend
                .laravel
                .string_key_cache
                .read()
                .blade_discovery
                .get()
                .is_some()
        };
        let uri_of = |relative: &str| {
            tower_lsp_server::gen_lsp_types::Uri::from_file_path(root.join(relative))
                .unwrap()
                .to_string()
        };

        backend.blade_discovery();
        backend.refresh_blade_discovery(&uri_of("resources/views/welcome.blade.php"));
        assert!(cached(&backend), "a known template changes no name");

        // A template the index has never seen adds one, so it must go.
        write_file_at(root, "resources/views/about.blade.php", "");
        backend.refresh_blade_discovery(&uri_of("resources/views/about.blade.php"));
        assert!(!cached(&backend));
        assert!(backend.blade_view_names().contains(&"about".to_string()));

        // So does a component class, wherever its namespace is rooted.
        backend.refresh_blade_discovery(&uri_of("app/View/Components/Alert.php"));
        assert!(!cached(&backend));
    }

    /// Working out a template's view names can build the cached view roots,
    /// which writes into the same cache the index sits in, so the refresh
    /// must not be holding that cache while it does.
    #[test]
    fn refreshing_a_template_can_rebuild_the_view_roots() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        write_file_at(&root, "composer.json", "{}");
        write_file_at(&root, "resources/views/welcome.blade.php", "");

        let backend = backend_at(&root);
        backend.blade_discovery();
        backend.laravel.string_key_cache.write().view_roots.forget();
        write_file_at(&root, "resources/views/about.blade.php", "");
        let uri = tower_lsp_server::gen_lsp_types::Uri::from_file_path(
            root.join("resources/views/about.blade.php"),
        )
        .unwrap()
        .to_string();

        let (done, finished) = std::sync::mpsc::channel();
        let refresh = backend.clone_for_blocking();
        std::thread::spawn(move || {
            refresh.refresh_blade_discovery(&uri);
            let _ = done.send(());
        });
        finished
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the refresh must not wait on its own hold of the cache");
        assert!(
            backend
                .laravel
                .string_key_cache
                .read()
                .blade_discovery
                .get()
                .is_none(),
            "a template the index has never seen drops it"
        );
    }

    #[test]
    fn component_classes_are_indexed_by_tag_name() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write_file_at(
            root,
            "composer.json",
            r#"{"autoload":{"psr-4":{"App\\":"app/"}}}"#,
        );
        write_file_at(root, "app/View/Components/Alert.php", "<?php\n");
        write_file_at(root, "app/View/Components/Forms/Input.php", "<?php\n");
        write_file_at(root, "app/View/Components/Card/Card.php", "<?php\n");

        let backend = backend_at(root);
        let discovery = backend.blade_discovery();
        assert_eq!(
            discovery.components.get("alert").map(String::as_str),
            Some("App\\View\\Components\\Alert")
        );
        assert_eq!(
            discovery.components.get("forms.input").map(String::as_str),
            Some("App\\View\\Components\\Forms\\Input")
        );
        // The index component answers to both spellings.
        assert_eq!(
            discovery.components.get("card").map(String::as_str),
            Some("App\\View\\Components\\Card\\Card")
        );
        assert!(discovery.components.contains_key("card.card"));
    }

    #[test]
    fn livewire_classes_are_indexed_by_component_name() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write_file_at(
            root,
            "composer.json",
            r#"{"autoload":{"psr-4":{"App\\":"app/"}}}"#,
        );
        write_file_at(root, "app/Livewire/Counter.php", "<?php\n");
        write_file_at(root, "app/Livewire/Admin/Users.php", "<?php\n");
        write_file_at(root, "app/Livewire/Posts/Index.php", "<?php\n");

        let backend = backend_at(root);
        assert_eq!(
            backend.livewire_component_fqn("counter").as_deref(),
            Some("App\\Livewire\\Counter")
        );
        assert_eq!(
            backend.livewire_component_fqn("admin.users").as_deref(),
            Some("App\\Livewire\\Admin\\Users")
        );
        // An index component answers to the directory alone as well.
        assert_eq!(
            backend.livewire_component_fqn("posts").as_deref(),
            Some("App\\Livewire\\Posts\\Index")
        );
        // A Livewire class is not a Blade component tag.
        assert!(backend.blade_component_fqn("counter").is_none());
    }

    #[test]
    fn a_registered_namespace_is_indexed_under_its_prefix() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write_file_at(
            root,
            "composer.json",
            r#"{"autoload":{"psr-4":{"Nightshade\\":"packages/nightshade/src/"}}}"#,
        );
        write_file_at(
            root,
            "packages/nightshade/src/Views/Components/Calendar.php",
            "<?php\n",
        );

        let backend = backend_at(root);
        backend
            .laravel
            .provider_resources
            .write()
            .class_component_namespaces
            .push((
                "nightshade".to_string(),
                "Nightshade\\Views\\Components".to_string(),
            ));

        assert_eq!(
            backend
                .blade_component_fqn("nightshade::calendar")
                .as_deref(),
            Some("Nightshade\\Views\\Components\\Calendar")
        );
    }
}
