//! `class_alias()`: the names a file gives classes declared elsewhere, and
//! the workspace index that finds the class behind such a name.
//!
//! An alias is known from two sources.  Discovery finds the alias names a
//! file declares without parsing it, which is enough to know which file to
//! parse when the name is looked up: the full-scan
//! ([`crate::classmap_scanner::find_symbols`]) reads them with the rest, and
//! the scans that read class declarations only, or take them from
//! Composer's classmap, read them from the files that spell `class_alias`
//! ([`ScanResult::class_aliases`](crate::classmap_scanner::ScanResult::class_aliases)).  A parse of the file is authoritative: it
//! records the class each alias names and replaces whatever the scan found
//! there.

use std::collections::{HashMap, HashSet};

use mago_syntax::cst::*;

use crate::Backend;
use crate::atom::{bytes_to_str, literal_bytes_to_str};
use crate::ci_map::{CiMap, fold};
use crate::symbol_index::SymbolIndex;

/// A `class_alias()` call: `alias` is made a name of `class`.  Both are
/// fully qualified, without a leading `\`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ClassAlias {
    pub(crate) alias: String,
    pub(crate) class: String,
}

/// Where an alias is declared, and the class it names once a parse of that
/// file has read it.
#[derive(Debug, Clone)]
pub(crate) struct AliasSite {
    pub(crate) uri: String,
    pub(crate) class: Option<String>,
}

/// An alias a change dropped or pointed at another class.
pub(crate) struct ChangedAlias {
    pub(crate) alias: String,
    /// Whether the alias named a class before the change, so that what was
    /// resolved through it may be stale.
    pub(crate) was_resolved: bool,
}

/// Every alias the workspace declares, keyed case-insensitively like class
/// names.  When two files declare the same alias, the first one indexed
/// keeps it.
pub(crate) struct ClassAliasIndex {
    sites: CiMap<AliasSite>,
    /// The aliases each file holds in `sites`.
    by_uri: HashMap<String, Vec<String>>,
    /// The aliases in `sites` that name each class, by its folded name.
    by_class: HashMap<String, Vec<String>>,
}

impl Default for ClassAliasIndex {
    fn default() -> Self {
        Self {
            sites: CiMap::new(),
            by_uri: HashMap::new(),
            by_class: HashMap::new(),
        }
    }
}

impl ClassAliasIndex {
    pub(crate) fn get(&self, alias: &str) -> Option<&AliasSite> {
        self.sites.get(alias)
    }

    /// Every alias, with where it is declared.
    pub(crate) fn iter(&self) -> impl Iterator<Item = (&str, &AliasSite)> {
        self.sites.iter()
    }

    /// The aliases that name `class` itself, not through another alias.
    pub(crate) fn naming(&self, class: &str) -> &[String] {
        if self.by_class.is_empty() {
            return &[];
        }
        self.by_class
            .get(fold(class).as_ref())
            .map_or(&[], Vec::as_slice)
    }

    /// Drop the entry for `alias`, and return whether it named a class.
    fn remove(&mut self, alias: &str) -> bool {
        let Some(class) = self.sites.remove(alias).and_then(|site| site.class) else {
            return false;
        };
        self.forget_name(&class, alias);
        true
    }

    fn forget_name(&mut self, class: &str, alias: &str) {
        let class = fold(class);
        if let Some(names) = self.by_class.get_mut(class.as_ref()) {
            names.retain(|name| !name.eq_ignore_ascii_case(alias));
            if names.is_empty() {
                self.by_class.remove(class.as_ref());
            }
        }
    }

    fn record_name(&mut self, class: &str, alias: &str) {
        self.by_class
            .entry(fold(class).into_owned())
            .or_default()
            .push(alias.to_owned());
    }

    /// Whether `uri` holds any alias.
    pub(crate) fn declares_any(&self, uri: &str) -> bool {
        self.by_uri.contains_key(uri)
    }

    /// Record an alias a discovery scan found in `uri`, unless the name is
    /// already indexed.
    pub(crate) fn note_discovered(&mut self, alias: String, uri: String) {
        if self.sites.contains_key(&alias) {
            return;
        }
        self.by_uri
            .entry(uri.clone())
            .or_default()
            .push(alias.clone());
        self.sites.insert(alias, AliasSite { uri, class: None });
    }

    /// Replace the aliases `uri` declares with `aliases`, read by a parse of
    /// it, and return the ones whose meaning changed.
    pub(crate) fn publish(&mut self, uri: &str, aliases: Vec<ClassAlias>) -> Vec<ChangedAlias> {
        let mut changed = Vec::new();
        for old in self.by_uri.remove(uri).unwrap_or_default() {
            if aliases.iter().any(|a| a.alias.eq_ignore_ascii_case(&old)) {
                continue;
            }
            if let Some(site) = self.sites.get(&old)
                && site.uri == uri
            {
                let was_resolved = self.remove(&old);
                changed.push(ChangedAlias {
                    alias: old,
                    was_resolved,
                });
            }
        }
        let mut held = Vec::new();
        for ClassAlias { alias, class } in aliases {
            match self.sites.get_mut(&alias) {
                Some(site) if site.uri != uri => continue,
                Some(site) => {
                    if !site
                        .class
                        .as_deref()
                        .is_some_and(|old| old.eq_ignore_ascii_case(&class))
                    {
                        let old = site.class.replace(class.clone());
                        changed.push(ChangedAlias {
                            alias: alias.clone(),
                            was_resolved: old.is_some(),
                        });
                        if let Some(old) = old {
                            self.forget_name(&old, &alias);
                        }
                        self.record_name(&class, &alias);
                    }
                }
                None => {
                    changed.push(ChangedAlias {
                        alias: alias.clone(),
                        was_resolved: false,
                    });
                    self.record_name(&class, &alias);
                    self.sites.insert(
                        alias.clone(),
                        AliasSite {
                            uri: uri.to_owned(),
                            class: Some(class),
                        },
                    );
                }
            }
            if !held.iter().any(|h: &String| h.eq_ignore_ascii_case(&alias)) {
                held.push(alias);
            }
        }
        if !held.is_empty() {
            self.by_uri.insert(uri.to_owned(), held);
        }
        changed
    }

    /// Drop the aliases of every file `gone` accepts, and return them.
    pub(crate) fn withdraw(&mut self, gone: impl Fn(&str) -> bool) -> Vec<ChangedAlias> {
        let mut changed = Vec::new();
        for (uri, aliases) in self
            .by_uri
            .extract_if(|uri, _| gone(uri))
            .collect::<Vec<_>>()
        {
            for alias in aliases {
                if self.sites.get(&alias).is_some_and(|site| site.uri == uri) {
                    let was_resolved = self.remove(&alias);
                    changed.push(ChangedAlias {
                        alias,
                        was_resolved,
                    });
                }
            }
        }
        changed
    }
}

impl Backend {
    /// Record the aliases a parse of `uri` found, in place of what the
    /// index held for it.
    pub(crate) fn publish_class_aliases(&self, uri: &str, aliases: Vec<ClassAlias>) {
        if aliases.is_empty() && !self.symbols.class_aliases.read().declares_any(uri) {
            return;
        }
        let changed = self.symbols.class_aliases.write().publish(uri, aliases);
        self.note_class_aliases_changed(&changed);
    }

    /// Retire what was looked up through the aliases in `changed`.
    ///
    /// An alias nothing has resolved yet only needs the memoised lookups
    /// retired.  One that resolved to a class, or whose lookup missed,
    /// may have left classes resolved through it in the resolved-class
    /// cache, and those are evicted.
    pub(crate) fn note_class_aliases_changed(&self, changed: &[ChangedAlias]) {
        if changed.is_empty() {
            return;
        }
        let mut stale: Vec<&str> = changed
            .iter()
            .filter(|c| c.was_resolved)
            .map(|c| c.alias.as_str())
            .collect();
        {
            let mut nf_cache = self.symbols.class_not_found_cache.write();
            for change in changed {
                if nf_cache.remove(&change.alias) && !change.was_resolved {
                    stale.push(&change.alias);
                }
            }
        }
        self.symbols.note_class_lookup_change();
        if self.symbols.any_names_a_parent(changed) {
            self.symbols.note_subtype_change();
        }
        if stale.is_empty() {
            return;
        }
        {
            let mut cache = self.resolved_class_cache.write();
            for alias in stale {
                let _ = crate::virtual_members::evict_fqn(&mut cache, alias);
            }
        }
        self.static_writes.clear();
        self.diag.epoch.note_change();
    }

    /// Every other name the classes in `targets` go by, through
    /// `class_alias()` or a framework's own alias table.  `targets` holds
    /// case-folded names, and the aliases are returned as declared.
    ///
    /// Waits for the workspace index, which finds the aliases.
    pub(crate) fn class_aliases_of(&self, targets: &HashSet<String>) -> Vec<String> {
        self.ensure_workspace_index_ready_for_request();
        self.read_discovered_aliases();

        let mut names = targets.clone();
        let mut found: Vec<String> = targets
            .iter()
            .flat_map(|target| self.known_aliases_of(target))
            .filter(|alias| names.insert(fold(alias).into_owned()))
            .collect();
        // A class declared under the name wins over the alias.
        found.retain(|alias| {
            self.find_or_load_class(alias)
                .is_some_and(|class| targets.contains(fold(&class.fqn()).as_ref()))
        });
        found
    }

    /// The other names `class` goes by, through `class_alias()` calls that
    /// have been read or a framework's own alias table, those that name it
    /// through another alias included.  A name a class is declared under is
    /// that class's, as it is when the name is looked up.
    ///
    /// Loads no class, so it can be asked while one is being loaded.
    pub(crate) fn known_aliases_of(&self, class: &str) -> Vec<String> {
        let mut found: Vec<String> = Vec::new();
        let mut next = 0;
        let mut name = class.to_owned();
        loop {
            let mut aliases = self.symbols.class_aliases.read().naming(&name).to_vec();
            aliases.extend(crate::resolution::framework_aliases_of(self, &name));
            for alias in aliases {
                if !alias.eq_ignore_ascii_case(class)
                    && !found.iter().any(|f| f.eq_ignore_ascii_case(&alias))
                    && !self.symbols.fqn_uri_index.read().contains_key(&alias)
                    && !self.stub_index.read().contains_key(&alias)
                {
                    found.push(alias);
                }
            }
            let Some(alias) = found.get(next) else {
                return found;
            };
            name.clone_from(alias);
            next += 1;
        }
    }

    /// Call `visit` with each class the reverse inheritance index lists
    /// directly below `parent`, whichever of its names the class extends,
    /// implements or uses it by.  A class that spells it two ways comes up
    /// twice.
    ///
    /// The index is locked while `visit` runs, so it must not load a class.
    pub(crate) fn for_each_indexed_child(&self, parent: &str, mut visit: impl FnMut(&str)) {
        let aliases = self.known_aliases_of(parent);
        let gti = self.symbols.gti_index.read();
        for name in std::iter::once(parent).chain(aliases.iter().map(String::as_str)) {
            for child in gti.get(name).into_iter().flatten() {
                visit(child);
            }
        }
    }

    /// Read the class each alias names in the files only a discovery scan
    /// has seen, such as those of installed packages.
    ///
    /// Each file is read once: publishing leaves none of its aliases
    /// without a class.
    pub(crate) fn read_discovered_aliases(&self) {
        let unread: HashSet<String> = self
            .symbols
            .class_aliases
            .read()
            .iter()
            .filter(|(_, site)| site.class.is_none())
            .map(|(_, site)| site.uri.clone())
            .collect();
        self.read_aliases_in(unread.into_iter().collect());
    }

    /// [`read_discovered_aliases`](Self::read_discovered_aliases) for the
    /// aliases a class extends, implements or uses, which are the ones a
    /// walk down the inheritance index has to know the class of.  A package
    /// can declare thousands that nothing does.
    pub(crate) fn read_extended_aliases(&self) {
        loop {
            let unread = self.symbols.unread_parent_aliases();
            if unread.is_empty() {
                return;
            }
            self.read_aliases_in(unread.iter().cloned().collect());
            // An alias just read may name another one.  Files that could
            // not be read are still there, and are not tried again.
            if self.symbols.unread_parent_aliases().is_subset(&unread) {
                return;
            }
        }
    }

    fn read_aliases_in(&self, uris: Vec<String>) {
        if uris.is_empty() {
            return;
        }
        crate::parallel::map_indexed("class-aliases", uris.len(), |_, i| {
            let uri = &uris[i];
            match self.get_file_content_arc(uri) {
                // The classes the file declares are not needed, so they are
                // not kept.
                Some(content) => {
                    let aliases = crate::parser::with_parsed_program(
                        &content,
                        "class_aliases",
                        |program, _| extract_class_aliases(program.statements.iter()),
                    );
                    self.publish_class_aliases(uri, aliases);
                }
                // An entry of a phar archive is only read by its parse.
                None => {
                    self.parse_and_cache_uri(uri);
                }
            }
            None::<()>
        });
    }
}

impl SymbolIndex {
    /// Whether a class is known to name `alias` as its parent, interface or
    /// trait.
    fn names_a_parent(&self, alias: &str) -> bool {
        self.gti_index.read().contains_key(alias)
            || self
                .header_subtypes
                .get()
                .is_some_and(|headers| headers.has_children(alias))
    }

    /// Whether what `changed` names can have changed the subtypes of a
    /// class: something extends one of the aliases, or one of them is what
    /// another alias names.
    fn any_names_a_parent(&self, changed: &[ChangedAlias]) -> bool {
        changed.iter().any(|change| {
            !self.class_aliases.read().naming(&change.alias).is_empty()
                || self.names_a_parent(&change.alias)
        })
    }

    /// The files declaring the aliases that only a discovery scan has seen
    /// and that a class names as a parent, or that another alias names.
    fn unread_parent_aliases(&self) -> HashSet<String> {
        let unread: Vec<(String, String, bool)> = {
            let index = self.class_aliases.read();
            index
                .iter()
                .filter(|(_, site)| site.class.is_none())
                .map(|(alias, site)| {
                    let named = !index.naming(alias).is_empty();
                    (alias.to_owned(), site.uri.clone(), named)
                })
                .collect()
        };
        unread
            .into_iter()
            .filter(|(alias, _, named)| *named || self.names_a_parent(alias))
            .map(|(_, uri, _)| uri)
            .collect()
    }
}

/// The `class_alias()` calls among `statements` whose class and alias can
/// be read without running the code: string literals, `X::class`, and
/// `__NAMESPACE__` joined to either with `.`.
///
/// Calls are read wherever they run when the file is included: at the top
/// level, in a namespace, and inside a block, `if` (the common
/// `if (! class_exists(...))` guard), loop, `switch` or `try`.  A call
/// inside a function or method runs only when that is called, and is left
/// out.
pub(crate) fn extract_class_aliases<'s, 'ast: 's>(
    statements: impl Iterator<Item = &'s Statement<'ast>>,
) -> Vec<ClassAlias> {
    let mut aliases = Vec::new();
    let mut scope = Scope::default();
    walk(statements, &mut scope, &mut aliases);
    aliases
}

/// The namespace and class imports in force where a call sits.
#[derive(Default)]
struct Scope {
    namespace: Option<String>,
    use_map: HashMap<String, String>,
}

fn walk<'s, 'ast: 's>(
    statements: impl Iterator<Item = &'s Statement<'ast>>,
    scope: &mut Scope,
    aliases: &mut Vec<ClassAlias>,
) {
    for statement in statements {
        match statement {
            Statement::Namespace(ns) => {
                let mut inner = Scope {
                    namespace: ns
                        .name
                        .as_ref()
                        .map(|ident| bytes_to_str(ident.value()).to_string())
                        .filter(|name| !name.is_empty()),
                    use_map: HashMap::new(),
                };
                walk(ns.statements().iter(), &mut inner, aliases);
            }
            Statement::Use(use_stmt) => {
                Backend::extract_use_items(&use_stmt.items, &mut scope.use_map, None);
            }
            Statement::Expression(expr_stmt) => {
                if let Some(alias) = class_alias_call(expr_stmt.expression, scope) {
                    aliases.push(alias);
                }
            }
            _ => crate::parser::for_each_nested_statement_list(statement, |nested| {
                walk(nested.iter(), scope, aliases);
            }),
        }
    }
}

/// The alias `expr` declares, when it is a `class_alias()` call whose
/// class and alias can be read.
fn class_alias_call(expr: &Expression<'_>, scope: &Scope) -> Option<ClassAlias> {
    let Expression::Call(Call::Function(call)) = expr else {
        return None;
    };
    let Expression::Identifier(function) = call.function else {
        return None;
    };
    let function = bytes_to_str(function.value());
    if !function
        .strip_prefix('\\')
        .unwrap_or(function)
        .eq_ignore_ascii_case("class_alias")
    {
        return None;
    }
    let mut class = None;
    let mut alias = None;
    for (position, argument) in call.argument_list.arguments.iter().enumerate() {
        match argument {
            Argument::Positional(arg) if position == 0 => class = Some(arg.value),
            Argument::Positional(arg) if position == 1 => alias = Some(arg.value),
            Argument::Named(arg) if arg.name.value == b"class" => class = Some(arg.value),
            Argument::Named(arg) if arg.name.value == b"alias" => alias = Some(arg.value),
            _ => {}
        }
    }
    let class = class_name(class?, scope)?;
    let alias = class_name(alias?, scope)?;
    (!class.eq_ignore_ascii_case(&alias)).then_some(ClassAlias { alias, class })
}

/// The fully-qualified class name `expr` spells, without a leading `\`.
fn class_name(expr: &Expression<'_>, scope: &Scope) -> Option<String> {
    let name = static_name(expr, scope)?;
    let name = name.strip_prefix('\\').unwrap_or(&name);
    let valid = !name.is_empty()
        && name.split('\\').all(|segment| {
            !segment.is_empty()
                && !segment.as_bytes()[0].is_ascii_digit()
                && segment
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80)
        });
    valid.then(|| name.to_string())
}

/// The string `expr` evaluates to, for the forms a class name is written
/// in: a string literal, `X::class`, `__NAMESPACE__`, and a `.` joining
/// them.
fn static_name(expr: &Expression<'_>, scope: &Scope) -> Option<String> {
    match expr {
        Expression::Parenthesized(inner) => static_name(inner.expression, scope),
        Expression::Literal(Literal::String(literal)) => literal
            .value
            .and_then(literal_bytes_to_str)
            .map(str::to_string),
        Expression::MagicConstant(MagicConstant::Namespace(_)) => {
            Some(scope.namespace.clone().unwrap_or_default())
        }
        Expression::Binary(binary)
            if matches!(binary.operator, BinaryOperator::StringConcat(_)) =>
        {
            let mut joined = static_name(binary.lhs, scope)?;
            joined.push_str(&static_name(binary.rhs, scope)?);
            Some(joined)
        }
        _ => {
            let ident = crate::parser::class_fetch_identifier(expr)?;
            Some(crate::names::resolve_to_fqn(
                bytes_to_str(ident.value()),
                &scope.use_map,
                &scope.namespace,
            ))
        }
    }
}

#[cfg(test)]
#[path = "class_aliases_tests.rs"]
mod tests;
