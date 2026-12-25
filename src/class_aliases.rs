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
}

impl Default for ClassAliasIndex {
    fn default() -> Self {
        Self {
            sites: CiMap::new(),
            by_uri: HashMap::new(),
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
                let was_resolved = site.class.is_some();
                self.sites.remove(&old);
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
                        changed.push(ChangedAlias {
                            alias: alias.clone(),
                            was_resolved: site.class.is_some(),
                        });
                        site.class = Some(class);
                    }
                }
                None => {
                    changed.push(ChangedAlias {
                        alias: alias.clone(),
                        was_resolved: false,
                    });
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
        self.by_uri.retain(|uri, aliases| {
            if !gone(uri) {
                return true;
            }
            for alias in aliases.drain(..) {
                if let Some(site) = self.sites.get(&alias)
                    && site.uri == *uri
                {
                    let was_resolved = site.class.is_some();
                    self.sites.remove(&alias);
                    changed.push(ChangedAlias {
                        alias,
                        was_resolved,
                    });
                }
            }
            false
        });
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

        let framework = crate::resolution::framework_aliases(self);

        let mut found: Vec<String> = Vec::new();
        {
            let index = self.symbols.class_aliases.read();
            let mut names = targets.clone();
            // An alias may name another alias, so go on until a pass adds
            // nothing.
            loop {
                let before = found.len();
                let declared = index
                    .iter()
                    .filter_map(|(alias, site)| Some((alias, site.class.as_deref()?)));
                let given = framework
                    .iter()
                    .map(|a| (a.alias.as_str(), a.class.as_str()));
                for (alias, class) in declared.chain(given) {
                    if names.contains(fold(class).as_ref())
                        && names.insert(fold(alias).into_owned())
                    {
                        found.push(alias.to_owned());
                    }
                }
                if found.len() == before {
                    break;
                }
            }
        }
        // A class declared under the name wins over the alias.
        found.retain(|alias| {
            self.find_or_load_class(alias)
                .is_some_and(|class| targets.contains(fold(&class.fqn()).as_ref()))
        });
        found
    }

    /// Read the class each alias names in the files only a discovery scan
    /// has seen, such as those of installed packages.
    ///
    /// Each file is read once: publishing leaves none of its aliases
    /// without a class.
    fn read_discovered_aliases(&self) {
        let uris: Vec<String> = {
            let index = self.symbols.class_aliases.read();
            let unread: HashSet<&str> = index
                .iter()
                .filter(|(_, site)| site.class.is_none())
                .map(|(_, site)| site.uri.as_str())
                .collect();
            unread.into_iter().map(str::to_owned).collect()
        };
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
