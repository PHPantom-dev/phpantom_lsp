//! The keys a subject chain is looked up under before anything is
//! resolved: each link's chain cache key, and the forward walker's scope
//! key for the links it can narrow.

use crate::type_engine::subject_expr::{BracketSegment, SubjectExpr};
use crate::types::*;

use super::ResolutionCtx;
use super::context::{CHAIN_CACHE, ChainKey, ChainSite, NameScope};

/// The cached result of a chain link, when the chain cache holds one.
pub(super) fn lookup_chain_cache(cache_key: &ChainKey) -> Option<Vec<ResolvedType>> {
    CHAIN_CACHE.with(|cell| {
        let borrow = cell.borrow();
        borrow
            .as_ref()
            .and_then(|cache| cache.entries.get(cache_key).cloned())
    })
}

/// What a link's keys depend on that the link and the links below it fix,
/// whatever position the chain is resolved at.  Worked out for the base and
/// carried up one link at a time: working it out per link instead would
/// cost the length of the chain at every link, and a generated fluent chain
/// runs to hundreds of links.
#[derive(Clone, Copy)]
pub(super) struct LinkFacts {
    /// Whether its scope key runs through every link below it down to the
    /// base, rather than stopping at a call with arguments.
    reaches_base: bool,
    /// Whether the forward walker can hold a narrowed type for it.
    narrowable: bool,
    /// Whether the forward walker can hold a narrowed type for it or for
    /// any link below it, so that what it resolves to depends on the scope.
    reads_scope: bool,
    /// Whether it roots in a variable through the links its scope key
    /// descends (`scope_key_roots_in_variable`).
    key_rooted: bool,
    /// Whether it roots in a variable through property and array-access
    /// links alone (`base_roots_in_variable`).
    path_rooted: bool,
    /// Which terms the chain cache takes it on (see
    /// [`SpineKeys::cache_keys`]).
    caching: LinkCaching,
}

/// Which terms the chain cache takes a link on.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LinkCaching {
    Never,
    /// Shared across positions.
    Shared,
    /// Keyed to the position it is written at, when the scope there is
    /// fixed.
    Positional,
}

impl LinkFacts {
    /// The facts of a spine's base, whose members are read with `access`.
    pub(super) fn of_base(base: &SubjectExpr, access: AccessKind) -> Self {
        // A bare name before `->` is a global constant, which a check
        // narrows; before `::` it is a class.
        let narrowable = is_narrowable_call(base)
            || base.is_static_property()
            || (access == AccessKind::Arrow && matches!(base, SubjectExpr::ClassName(_)));
        LinkFacts {
            reaches_base: true,
            narrowable,
            reads_scope: narrowable,
            key_rooted: base.scope_key_roots_in_variable(),
            path_rooted: base_roots_in_variable(base),
            // The spine descends through every property chain, so the base
            // is never one and what is below it does not matter.
            caching: LinkCaching::of(base, narrowable, false),
        }
    }

    /// The facts of `link`, a method call or property link whose receiver
    /// has the facts `below`.
    ///
    /// A link's scope key descends into the link below it when it is a
    /// property or an argument-less call (see `SubjectExpr::scope_key_base`);
    /// a call with arguments is keyed under its own text.
    pub(super) fn of_link(link: &SubjectExpr, below: &LinkFacts) -> Self {
        let (descends, is_property) = match link {
            SubjectExpr::CallExpr { args_text, .. } => (args_text.trim().is_empty(), false),
            _ => (true, true),
        };
        // A call with arguments is keyed under its own text, which the
        // forward walker records a check on just as it does a variable.
        let narrowable = is_property || !descends || below.key_rooted;
        LinkFacts {
            reaches_base: descends && below.reaches_base,
            narrowable,
            reads_scope: narrowable || below.reads_scope,
            key_rooted: descends && below.key_rooted,
            path_rooted: is_property && below.path_rooted,
            caching: LinkCaching::of(link, narrowable, below.path_rooted),
        }
    }

    /// Whether the forward walker can hold a narrowed type for the link.
    pub(super) fn narrowable(&self) -> bool {
        self.narrowable
    }

    /// Whether the chain cache takes the link while it is active, and if so
    /// whether it is shared across positions (`Some(true)`) or keyed to the
    /// one it is written at (`Some(false)`).  `positional_allowed` says
    /// whether the scope at a position is fixed (see
    /// [`positional_caching_allowed`]).
    pub(super) fn cacheable(&self, positional_allowed: bool) -> Option<bool> {
        match self.caching {
            LinkCaching::Shared => Some(true),
            LinkCaching::Positional if positional_allowed => Some(false),
            _ => None,
        }
    }
}

impl LinkCaching {
    fn of(node: &SubjectExpr, narrowable: bool, below_path_rooted: bool) -> Self {
        let shared = match node {
            // A static property is narrowed and written like any other; a
            // class constant or an enum case never is.
            SubjectExpr::CallExpr { .. } | SubjectExpr::StaticAccess { .. } => !narrowable,
            SubjectExpr::MethodCall { .. } | SubjectExpr::StaticMethodCall { .. } => true,
            // PropertyChain is only shared when its base does NOT root in
            // a variable — e.g. `$this->method()->prop` (rooted in a call).
            SubjectExpr::PropertyChain { .. } => !below_path_rooted,
            _ => false,
        };
        if shared {
            LinkCaching::Shared
        } else if matches!(
            node,
            SubjectExpr::CallExpr { .. }
                | SubjectExpr::PropertyChain { .. }
                | SubjectExpr::StaticAccess { .. }
        ) {
            LinkCaching::Positional
        } else {
            LinkCaching::Never
        }
    }
}

/// Whether a link keyed to its position may be cached: only while the scope
/// at a position is fixed, outside a walk in progress (see
/// [`SpineKeys::cache_keys`]).
pub(super) fn positional_caching_allowed(ctx: &ResolutionCtx<'_>) -> bool {
    ctx.scope_var_resolver.is_none()
        && !crate::type_engine::variable::forward_walk::is_building_scopes()
}

/// Append the text a method call or property link adds to its receiver's,
/// as the chain cache and the scope key spell it.
pub(super) fn push_link_text(link: &SubjectExpr, text: &mut String) {
    match link {
        SubjectExpr::CallExpr { callee, args_text } => {
            let SubjectExpr::MethodCall { method, .. } = callee.as_ref() else {
                unreachable!("the spine only descends into method calls")
            };
            text.push_str("->");
            text.push_str(method);
            text.push('(');
            // Blank arguments are spelled `()`, as the scope key spells
            // them.
            if !args_text.trim().is_empty() {
                text.push_str(args_text);
            }
            text.push(')');
        }
        SubjectExpr::PropertyChain { property, .. } => {
            text.push_str("->");
            text.push_str(property);
        }
        _ => unreachable!("the spine only descends through calls and properties"),
    }
}

/// Append the variables and paths a method call or property link reads
/// beyond its receiver: the ones in its arguments, and the variable its
/// member name is read from (`$obj->$name`).
pub(super) fn push_link_paths(link: &SubjectExpr, vars: &mut Vec<String>) {
    let (member, args_text) = match link {
        SubjectExpr::CallExpr { callee, args_text } => match callee.as_ref() {
            SubjectExpr::MethodCall { method, .. } => (method.as_str(), args_text.as_str()),
            _ => ("", args_text.as_str()),
        },
        SubjectExpr::PropertyChain { property, .. } => (property.as_str(), ""),
        _ => ("", ""),
    };
    for text in [member, args_text] {
        crate::type_engine::scope_paths::collect_paths(text, vars);
    }
}

/// Append the variables and paths the base of a spine reads.
///
/// An element's own path counts (`$this->rows["0"]`), as the links the spine
/// descends through start above it.
pub(super) fn push_base_paths(base: &SubjectExpr, vars: &mut Vec<String>) {
    base.collect_scope_paths(vars);
    if matches!(base, SubjectExpr::ArrayAccess { .. }) {
        crate::type_engine::scope_paths::collect_paths(&subject_scope_key(base), vars);
    }
}

/// Builds the chain cache keys of the links of one subject resolved at one
/// position: what the position decides of a key, worked out once and
/// shared by every link.
pub(super) struct ChainKeyMaker<'c, 'a> {
    ctx: &'c ResolutionCtx<'a>,
    file_id: usize,
    positional_allowed: bool,
    names: Option<NameScope>,
    /// The discriminator last built, with the number of variables it was
    /// built from.  The links of one spine read nested sets of variables,
    /// each one's those of the link below it and maybe more, so two that
    /// read as many read the same ones.
    discriminator: Option<(usize, Option<std::rc::Rc<str>>)>,
    /// The scope key of the outermost link, and where the base ends in it.
    path: &'c str,
    base_end: usize,
    /// What the scope holds for the prefixes of `path`, by where each ends,
    /// shortest first; the inner `None` when the scope cannot be read.
    /// Looked up once for the whole spine, as doing so per link would cost
    /// the length of the chain at every link.
    held_links: Option<Option<Vec<(usize, String)>>>,
}

impl<'c, 'a> ChainKeyMaker<'c, 'a> {
    /// `path` is the scope key of the outermost link that will be asked
    /// about, whose base ends at `base_end`.
    pub(super) fn new(ctx: &'c ResolutionCtx<'a>, path: &'c str, base_end: usize) -> Self {
        ChainKeyMaker {
            ctx,
            // The same subject text can mean different classes in
            // different files (`use A\Pen;` in one, `use B\Pen;` in
            // another, both spelling `Pen::make()`), and some activations
            // of the chain cache — the reference-count pending-item loop,
            // find-references/rename — span every file the request walks,
            // not just one.  `ctx.content` is borrowed once per file for as
            // long as any chain from that file is being resolved, so its
            // pointer is a cheap per-file discriminator: the same technique
            // `resolve_variable_types`'s re-entry guards use for the same
            // reason (see `variable/resolution.rs`).  Two ResolutionCtx
            // built from the same file share `content` and thus the
            // pointer, so within-file sharing (the cache's actual purpose)
            // is unaffected.
            file_id: ctx.file.content.as_ptr() as usize,
            positional_allowed: positional_caching_allowed(ctx),
            names: None,
            discriminator: None,
            path,
            base_end,
            held_links: None,
        }
    }

    /// The key of a link with the facts `facts`, numbered `chain` by
    /// [`ChainCache::intern`](super::context::ChainCache::intern), that
    /// reads the variables and paths `vars` and ends `len` bytes after the
    /// base; `None` when the link must not be cached.  Every link asked
    /// about must belong to the same spine.
    ///
    /// A chain that references a variable (as receiver or as a call
    /// argument) or passes a property on can resolve to different types at
    /// call sites where the variable or property holds a different type:
    /// `$this->parse($stmt)` where `$stmt` is a different subtype in two
    /// methods, or a `@template T` method binding `@return T` from
    /// `$this->stmt`, reassigned between two calls.  Keying by the
    /// subject text alone would leak the result across sites, so a shared
    /// key mixes in a discriminator built from those variables' resolved
    /// types: sites where the variables share a type still share the cache
    /// entry (so the common case stays fast), while differently-typed sites
    /// get distinct entries.  When the variables can't be resolved cheaply
    /// (no active scope), it falls back to a per-site key so nothing leaks.
    /// Chains that read none keep the shared text-only key.
    ///
    /// What the scope holds for the receiver counts the same way:
    /// `$this->v->make()->owner` follows a write to `$this->v` and a check
    /// on `$this->v->make()`.
    pub(super) fn key(
        &mut self,
        facts: &LinkFacts,
        chain: u32,
        vars: &[String],
        len: usize,
    ) -> Option<ChainKey> {
        let shared = facts.cacheable(self.positional_allowed)?;
        let ctx = self.ctx;
        let site = if !shared {
            match crate::type_engine::variable::forward_walk::diagnostic_scope_floor(
                ctx.cursor_offset,
            ) {
                Some(floor) => ChainSite::Scope(floor),
                None => ChainSite::At(ctx.cursor_offset),
            }
        } else {
            self.shared_site(facts, vars, len)
                .unwrap_or(ChainSite::At(ctx.cursor_offset))
        };
        // Within one file the same text still means different things where
        // its names are read differently: `self::make()` in two classes,
        // or `make()` in two `namespace` blocks that import different
        // functions.  An entry shared across positions is shared only
        // where the names read the same.
        Some(ChainKey {
            file_id: self.file_id,
            names: *self.names.get_or_insert_with(|| NameScope::of(ctx)),
            chain,
            site,
        })
    }

    /// The occurrences a link shared across positions shares its entry
    /// with, or `None` when it depends on a scope that cannot be read.
    fn shared_site(&mut self, facts: &LinkFacts, vars: &[String], len: usize) -> Option<ChainSite> {
        let vars_disc = if vars.is_empty() {
            None
        } else {
            let disc = match &self.discriminator {
                Some((count, disc)) if *count == vars.len() => disc.clone(),
                _ => {
                    let disc = scope_type_discriminator(vars, self.ctx).map(std::rc::Rc::from);
                    self.discriminator = Some((vars.len(), disc.clone()));
                    disc
                }
            };
            Some(disc?)
        };

        let held = if facts.reads_scope {
            let (path, base_end, ctx) = (self.path, self.base_end, self.ctx);
            let held = self
                .held_links
                .get_or_insert_with(|| held_links(path, base_end, ctx))
                .as_ref()?;
            &held[..held.partition_point(|(end, _)| *end <= base_end + len)]
        } else {
            &[]
        };
        if held.is_empty() {
            return Some(vars_disc.map_or(ChainSite::Anywhere, ChainSite::Typed));
        }

        let mut disc = vars_disc.as_deref().unwrap_or_default().to_string();
        for (end, types) in held {
            // The chain's text is part of the key, so where a prefix ends
            // names it.
            disc.push_str("|@");
            disc.push_str(&end.to_string());
            disc.push('=');
            disc.push_str(types);
        }
        Some(ChainSite::Typed(disc.into()))
    }
}

/// What the scope holds for each prefix of the chain `path` from its base
/// outward, by where the prefix ends.  `None` when the scope cannot be read
/// cheaply (see [`scope_type_discriminator`]).
fn held_links(
    path: &str,
    base_end: usize,
    ctx: &ResolutionCtx<'_>,
) -> Option<Vec<(usize, String)>> {
    use crate::type_engine::scope_paths::link_ends;
    use crate::type_engine::variable::forward_walk;

    let mut held = Vec::new();
    if let Some(scope_resolver) = ctx.scope_var_resolver {
        for end in link_ends(path, base_end) {
            let types = scope_resolver(&path[..end]);
            if !types.is_empty() {
                held.push((end, type_identity(&types)));
            }
        }
        return Some(held);
    }
    forward_walk::with_diagnostic_snapshot(ctx.cursor_offset, |scope| {
        // A diagnostic pass asks about every link of a fluent chain, so the
        // chain is read no further than the longest path the scope holds.
        let mut longest = None;
        for (index, end) in link_ends(path, base_end).enumerate() {
            if let Some(types) = scope.get_named(&path[..end])
                && !types.is_empty()
            {
                held.push((end, type_identity(types)));
            }
            if index >= scope.compound_len() {
                let longest = *longest.get_or_insert_with(|| {
                    let lengths = scope.compound_keys().map(|key| key.len());
                    lengths.max().unwrap_or(0)
                });
                if end >= longest {
                    break;
                }
            }
        }
        held
    })
}

/// The keys each link of a receiver spine is looked up under: its chain
/// cache key and, when the forward walker can narrow it, its scope key.
///
/// Every link's subject text is a prefix of the outermost link's, and so,
/// mostly, is its scope key, so both are rendered once for the whole spine
/// and sliced per link.  What a link's key depends on below it is likewise
/// carried up from the base one link at a time ([`LinkFacts`]).
pub(super) struct SpineKeys {
    /// The outermost link's subject text; link `i`'s is `text[..ends[i]]`.
    text: String,
    ends: Vec<usize>,
    /// The base's scope key followed by the text the links add to it, when
    /// the base is spelled differently as a key than as text (`$rows["0"]`
    /// against `$rows[0]`).  The scope key of a link whose key runs down
    /// to the base is a prefix of this rather than of `text`.
    rebased: Option<String>,
    facts: Vec<LinkFacts>,
    cache_keys: Vec<Option<ChainKey>>,
}

impl SpineKeys {
    pub(super) fn new(spine: &[(&SubjectExpr, AccessKind)], ctx: &ResolutionCtx<'_>) -> Self {
        let base_index = spine.len() - 1;
        let (base, base_access) = spine[base_index];

        let mut facts = vec![LinkFacts::of_base(base, base_access); spine.len()];
        for index in (0..base_index).rev() {
            facts[index] = LinkFacts::of_link(spine[index].0, &facts[index + 1]);
        }

        // Which links the chain cache takes while it is active.
        let caching = CHAIN_CACHE.with(|cell| cell.borrow().is_some());
        let positional_allowed = positional_caching_allowed(ctx);
        let any_cached = caching
            && facts
                .iter()
                .any(|f| f.cacheable(positional_allowed).is_some());
        let any_narrowable = facts.iter().any(|f| f.narrowable);

        let mut keys = SpineKeys {
            text: String::new(),
            ends: vec![0; spine.len()],
            rebased: None,
            facts,
            cache_keys: vec![None; spine.len()],
        };
        if !any_narrowable && !any_cached {
            return keys;
        }

        let text = &mut keys.text;
        text.push_str(&base.to_subject_text());
        keys.ends[base_index] = text.len();
        for index in (0..base_index).rev() {
            push_link_text(spine[index].0, text);
            keys.ends[index] = text.len();
        }

        if any_narrowable {
            let base_key = subject_scope_key(base);
            let base_text = &keys.text[..keys.ends[base_index]];
            if base_key != base_text {
                let mut rebased = base_key;
                rebased.push_str(&keys.text[keys.ends[base_index]..]);
                keys.rebased = Some(rebased);
            }
        }

        if any_cached {
            keys.cache_keys = keys.cache_keys(spine, ctx);
        }
        keys
    }

    /// The chain cache key of every link, `None` for a link that must not
    /// be cached.
    ///
    /// The cache is NOT used for variable-only subjects (no `->` or `::`
    /// in the expression): those are answered straight from the scope.
    ///
    /// A chain rooted in a variable (`$this->pet`, `$obj->prop`,
    /// `$args[0]->value`, `$this->a->b`), and an argument-less instance
    /// call on one (`$job->data()`), resolves differently wherever the
    /// variable or a path through it was narrowed or written: `$this->pet`
    /// may be a `Dog` inside `if ($this->pet instanceof Dog)` and a `Cat`
    /// after `if (!$this->pet instanceof Cat) { return; }`.  So its text
    /// alone does not identify the answer, but its text where it is
    /// written does, whenever the scope at that position is fixed: outside
    /// a walk in progress, which can see one position on several scopes
    /// (each re-walk of a loop body).
    ///
    /// During a diagnostic pass the scope at a position is the snapshot the
    /// position reads, so the occurrences reading the same snapshot share
    /// an entry: every member access in one statement asks about the
    /// prefixes of the same chain, and would otherwise resolve each of them
    /// again.
    ///
    /// The same goes for a static property and a chain rooted in one.
    ///
    /// Class constants, static calls and calls that carry arguments are
    /// safe to share across positions: their types are deterministic
    /// (method signatures don't change based on narrowing context).
    fn cache_keys(
        &self,
        spine: &[(&SubjectExpr, AccessKind)],
        ctx: &ResolutionCtx<'_>,
    ) -> Vec<Option<ChainKey>> {
        let SpineKeys {
            text, ends, facts, ..
        } = self;
        let base_index = spine.len() - 1;
        let base_end = ends[base_index];
        let mut keys = vec![None; spine.len()];

        // Each link is numbered from the link below it, so the whole spine
        // is numbered even where some links go uncached.
        let mut chains = vec![0u32; spine.len()];
        CHAIN_CACHE.with(|cell| {
            let mut borrow = cell.borrow_mut();
            let Some(cache) = borrow.as_mut() else {
                return;
            };
            let mut scratch = String::new();
            let mut parent = None;
            let mut start = 0;
            for index in (0..spine.len()).rev() {
                let id = cache.intern(parent, &text[start..ends[index]], &mut scratch);
                chains[index] = id;
                parent = Some(id);
                start = ends[index];
            }
        });

        // A link's variables are those of the link below it plus the ones
        // it reads itself, so they are gathered on the way up.
        let path = self.rebased.as_deref().unwrap_or(text);
        let path_base_end = path.len() - (text.len() - base_end);
        let mut maker = ChainKeyMaker::new(ctx, path, path_base_end);
        let mut vars = Vec::new();
        push_base_paths(spine[base_index].0, &mut vars);
        for index in (0..spine.len()).rev() {
            if index < base_index {
                push_link_paths(spine[index].0, &mut vars);
            }
            keys[index] = maker.key(&facts[index], chains[index], &vars, ends[index] - base_end);
        }
        keys
    }

    pub(super) fn cache_key(&self, index: usize) -> Option<&ChainKey> {
        self.cache_keys[index].as_ref()
    }

    /// The forward-walker scope key of link `index`, or `None` when the
    /// walker never narrows that link.
    pub(super) fn scope_key(&self, index: usize) -> Option<&str> {
        let facts = &self.facts[index];
        if !facts.narrowable {
            return None;
        }
        let base_end = self.ends[self.ends.len() - 1];
        match &self.rebased {
            Some(rebased) if facts.reaches_base => {
                let base_key_len = rebased.len() - (self.text.len() - base_end);
                Some(&rebased[..base_key_len + self.ends[index] - base_end])
            }
            _ => Some(&self.text[..self.ends[index]]),
        }
    }
}

/// Builds a cache-key discriminator from what the scope holds for the
/// variables and paths an expression reads, so that two textually identical
/// chains resolve from separate cache entries when those hold different
/// types.
///
/// Returns `None` when the scope cannot be read cheaply (no forward-walk
/// scope resolver and no diagnostic scope snapshot for the position); the
/// caller then falls back to a per-site key.  A path the scope holds
/// nothing for reads as declared, which the types of its prefixes settle,
/// and an unresolvable receiver yields an empty chain result regardless,
/// so neither has to be told apart.
fn scope_type_discriminator(paths: &[String], ctx: &ResolutionCtx<'_>) -> Option<String> {
    use crate::type_engine::scope_paths::{for_each_held, for_each_prefix};
    use crate::type_engine::variable::forward_walk;

    // Prefixes repeat between paths, and what `for_each_held` finds inside
    // a path's arguments was collected as a path of its own.
    let mut held = std::collections::BTreeMap::new();
    if let Some(scope_resolver) = ctx.scope_var_resolver {
        for path in paths {
            for_each_prefix(path, |prefix| {
                if held.contains_key(prefix) {
                    return;
                }
                let types = scope_resolver(prefix);
                if !types.is_empty() {
                    held.insert(prefix.to_string(), type_identity(&types));
                }
            });
        }
    } else {
        forward_walk::with_diagnostic_snapshot(ctx.cursor_offset, |scope| {
            for path in paths {
                for_each_held(path, scope, |prefix, types| {
                    if !types.is_empty() && !held.contains_key(prefix) {
                        held.insert(prefix.to_string(), type_identity(types));
                    }
                });
            }
        })?;
    }

    let mut disc = String::new();
    for (path, types) in &held {
        disc.push('|');
        disc.push_str(path);
        disc.push('=');
        disc.push_str(types);
    }
    Some(disc)
}

/// What the scope at the cursor holds for `$this`, when that is not the
/// enclosing class `current`: the object a closure there is bound to, or a
/// subclass a check proved.
pub(super) fn rebound_this(
    current: &ClassInfo,
    ctx: &ResolutionCtx<'_>,
) -> Option<crate::atom::Atom> {
    use crate::type_engine::variable::forward_walk;

    let elsewhere = |types: &[ResolvedType]| {
        let fqn = current.fqn();
        types
            .iter()
            .any(|rt| {
                rt.class_info
                    .as_ref()
                    .is_some_and(|class| class.fqn() != fqn)
            })
            .then(|| crate::atom::atom(&type_identity(types)))
    };
    match ctx.scope_var_resolver {
        Some(scope_resolver) => elsewhere(&scope_resolver("$this")),
        None => forward_walk::with_diagnostic_snapshot(ctx.cursor_offset, |scope| {
            scope.get_named("$this").and_then(|types| elsewhere(types))
        })
        .flatten(),
    }
}

/// Spells `types` so that two sets of types read the same only when a chain
/// through either resolves the same.
///
/// The class alone does not say what a chain through a variable resolves
/// to: `Box<User>` and `Box<Post>` are both `Box`, and a bare `Closure` is
/// the same class as `Closure(): User`.  The type carries the generic
/// arguments and the callable signature, and the FQN tells apart two
/// classes the type may spell alike.
fn type_identity(types: &[ResolvedType]) -> String {
    let mut parts: Vec<String> = types
        .iter()
        .map(|rt| match &rt.class_info {
            Some(ci) => format!("{}:{}", ci.fqn(), rt.type_string),
            None => rt.type_string.to_string(),
        })
        .collect();
    parts.sort();
    parts.dedup();
    parts.join("&")
}

/// Whether a subject expression transitively roots in a variable
/// (`$var`, `$this`, `self`, `static`, or `parent`), possibly through
/// array accesses or nested property chains, or in a static property or a
/// global constant, whose properties are narrowed the same way.
///
/// Such expressions are subject to `instanceof`/`assert` narrowing that
/// changes their resolved type at different positions in the same method
/// body (e.g. `$args[0]->value instanceof Foo` in one `if` branch vs.
/// `instanceof Bar` in the following `elseif`).  Their resolution must
/// therefore never be cached by subject text alone.  Expressions rooted
/// in a call (`$this->make()->prop`) resolve deterministically and stay
/// cacheable.
fn base_roots_in_variable(expr: &SubjectExpr) -> bool {
    let mut node = expr;
    loop {
        node = match node {
            SubjectExpr::This
            | SubjectExpr::SelfKw
            | SubjectExpr::StaticKw
            | SubjectExpr::Parent
            | SubjectExpr::Variable(_)
            | SubjectExpr::ClassName(_) => return true,
            SubjectExpr::NewExpr { class_name } => {
                return crate::type_engine::subject_expr::names_class_at_runtime(class_name);
            }
            SubjectExpr::PropertyChain { base, .. } | SubjectExpr::ArrayAccess { base, .. } => base,
            _ => return node.is_static_property(),
        };
    }
}

/// Whether `expr` is a call that narrowing can key on: an argument-less
/// instance method call whose receiver roots in a variable (`$job->data()`,
/// `$this->getKernel()`, `$e->getExpr()->getExpr()`).  Everything else,
/// calls with arguments, function calls, static calls, resolves purely
/// from its signature and is never a narrowing subject.  The key itself is
/// [`subject_scope_key`], spelled exactly as the AST side spells it.
pub(crate) fn is_narrowable_call(expr: &SubjectExpr) -> bool {
    let SubjectExpr::CallExpr { callee, args_text } = expr else {
        return false;
    };
    args_text.trim().is_empty()
        && matches!(callee.as_ref(), SubjectExpr::MethodCall { base, .. } if base.scope_key_roots_in_variable())
}

/// Build the canonical forward-walker scope key for a subject
/// expression (e.g. `$row["page"]`, `$stmts["0"]`, `$args["0"]->value`).
///
/// Mirrors the format that `expr_to_subject_key` produces on the AST
/// side: property paths join with `->`, array keys use double quotes,
/// and integer indices are stringified so `$a[0]` and `$a["0"]` map to
/// the same key (matching PHP's integer/string key coercion).  Any
/// subject shape the forward walker does not key on falls back to
/// `to_subject_text`.
/// Walks the spine iteratively: a property or array-access chain nests one
/// node per link and there is no bound on how long a generated chain gets.
pub(super) fn subject_scope_key(expr: &SubjectExpr) -> String {
    // Collect the spine outermost-first, then render it from the base out.
    let mut spine = vec![expr];
    while let Some(base) = spine
        .last()
        .expect("spine is seeded with `expr`")
        .scope_key_base()
    {
        spine.push(base);
    }

    let mut key = match spine.last().expect("spine is seeded with `expr`") {
        // A global constant is keyed fully qualified, as
        // `condition_facts::expr_to_subject_key` keys it.
        SubjectExpr::ClassName(name) => format!("\\{}", crate::util::strip_fqn_prefix(name)),
        base => base.to_subject_text(),
    };
    for node in spine.iter().rev().skip(1) {
        match node {
            SubjectExpr::PropertyChain { property, .. } => {
                key.push_str("->");
                key.push_str(property);
            }
            SubjectExpr::ArrayAccess { segments, .. } => {
                for seg in segments {
                    match seg {
                        BracketSegment::StringKey(s) => key.push_str(&format!("[\"{}\"]", s)),
                        BracketSegment::IntKey(n) => key.push_str(&format!("[\"{}\"]", n)),
                        // A computed index keeps its written form, matching
                        // the `$types[$i]` / `$types[$count-2]` shape
                        // `expr_to_subject_key` writes, so a guard on one
                        // read narrows the next.
                        BracketSegment::ComputedIndex(index) => {
                            key.push_str(&format!("[{}]", index))
                        }
                        BracketSegment::ElementAccess => key.push_str("[]"),
                    }
                }
            }
            SubjectExpr::CallExpr { callee, .. } => {
                let SubjectExpr::MethodCall { method, .. } = callee.as_ref() else {
                    unreachable!("only a method call link is descended into")
                };
                key.push_str("->");
                key.push_str(method);
                key.push_str("()");
            }
            _ => unreachable!("the spine only descends through the links rendered here"),
        }
    }
    key
}

/// Consult the forward-walker scope for a narrowed type for a compound
/// subject key (property path like `$a->b->c`, an argument-less call like
/// `$a->b()`, or array access like `$a["k"]`).
///
/// The forward walker seeds and narrows these keys while walking the
/// enclosing body, so its scope at the subject's position is what every
/// check and write on the way there left the key holding.
///
/// Returns `Some(types)` only when the scope holds a non-empty type for
/// `key`; the caller then trusts it.  Returns `None` when the key was
/// never seeded, so the caller falls back to the declared type.
pub(in crate::type_engine) fn lookup_scope_for_subject(
    key: &str,
    ctx: &ResolutionCtx<'_>,
) -> Option<Vec<ResolvedType>> {
    use crate::type_engine::variable::forward_walk;

    // During diagnostic passes the forward walker records scope
    // snapshots for the whole method; these are the authority.  Skip
    // while the snapshots are still being built (the walker is the
    // authority then and re-entry would be incomplete).
    // A snapshot exists but this key was never seeded → fall through to
    // normal resolution rather than short-circuiting to empty.
    if forward_walk::is_diagnostic_scope_active()
        && !forward_walk::is_building_scopes()
        && let Some(types) = forward_walk::lookup_diagnostic_scope(key, ctx.cursor_offset)
        && !types.is_empty()
    {
        return Some(types);
    }

    // A resolution made inside a forward walk carries the walk's live
    // scope, which is the authority there.
    if let Some(resolver) = ctx.scope_var_resolver {
        let types = resolver(key);
        return (!types.is_empty()).then_some(types);
    }

    // A request made outside any walk (hover, completion, go-to-definition)
    // asks the walker what the key holds at the cursor, exactly as a
    // variable is resolved: the walk threads property and call keys
    // through every check and write on the way there.
    if !forward_walk::is_diagnostic_scope_active() {
        let types = ctx.resolve_variable_at_cursor(key);
        if !types.is_empty() {
            return Some(types);
        }
    }

    None
}
