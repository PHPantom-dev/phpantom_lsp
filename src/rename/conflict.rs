//! Refusing a rename whose new name is already taken.
//!
//! A rename that lands on a name already in use either breaks the code
//! (two methods `load()` in one class, a function declared twice) or,
//! worse, keeps it compiling with a different meaning: a method that now
//! overrides an inherited one, or a local variable merged with a
//! parameter.  Each check here names the symbol already holding the name,
//! so the user knows what to rename instead.

use std::collections::{HashMap, HashSet};

use tower_lsp_server::gen_lsp_types::Location;

use crate::Backend;
use crate::class_lookup::Fqn;
use crate::inheritance::ancestry::find_declaring_ancestor;
use crate::references::MemberRefKind;
use crate::symbol_map::{SymbolKind, SymbolSpan, VarDefKind};
use crate::text_position::position_to_byte_offset;
use crate::types::{ANONYMOUS_CLASS_PREFIX, ClassInfo, ClassLikeKind, NamespaceSpan, Visibility};
use crate::util::short_name;

/// The variables PHP makes visible in every scope.
const SUPERGLOBALS: [&str; 9] = [
    "GLOBALS", "_SERVER", "_GET", "_POST", "_FILES", "_COOKIE", "_SESSION", "_REQUEST", "_ENV",
];

/// `fqn` as a message shows it: an anonymous class by the name PHP gives it
/// in its own errors, since its FQN here is an internal one.
pub(super) fn shown_class_name(fqn: &str) -> &str {
    if short_name(fqn).starts_with(ANONYMOUS_CLASS_PREFIX) {
        "class@anonymous"
    } else {
        fqn
    }
}

impl Backend {
    /// Why `new_name` cannot be given to the class, function, constant or
    /// class member `span` names, when another one already holds it.
    ///
    /// `class_fqn` is the class a class rename renames.  A move to another
    /// namespace is checked by the move itself, which also has a file to
    /// find room for.
    pub(super) fn declared_name_conflict(
        &self,
        uri: &str,
        content: &str,
        span: &SymbolSpan,
        class_fqn: Option<&str>,
        new_name: &str,
    ) -> Option<String> {
        if let Some(fqn) = class_fqn {
            return (!new_name.contains('\\'))
                .then(|| self.class_name_conflict(fqn, new_name))
                .flatten();
        }
        match &span.kind {
            SymbolKind::FunctionCall { name, .. } => {
                let fqn = self.function_fqn_at(uri, span.start, name);
                self.function_name_conflict(&fqn, new_name)
            }
            SymbolKind::ConstantReference { name, .. } => {
                let fqn = self.constant_fqn_at(uri, span.start, name);
                self.constant_name_conflict(&fqn, new_name)
            }
            SymbolKind::MemberDeclaration { .. }
            | SymbolKind::MemberAccess { .. }
            | SymbolKind::Variable { .. } => {
                self.member_name_conflict(uri, content, span, new_name)
            }
            _ => None,
        }
    }

    /// The class already declared as `new_name` in the namespace of the
    /// class `old_fqn` names.
    fn class_name_conflict(&self, old_fqn: &str, new_name: &str) -> Option<String> {
        let old_fqn = crate::util::strip_fqn_prefix(old_fqn);
        let new_fqn = sibling_fqn(old_fqn, new_name);
        if new_fqn.eq_ignore_ascii_case(old_fqn) {
            return None;
        }
        let existing = self.find_or_load_class(&new_fqn)?;
        let declared = existing.fqn();
        Some(
            match self.symbols.fqn_uri_index.read().get(declared.as_str()) {
                Some(uri) if uri.starts_with("file://") => format!(
                    "Cannot rename to `{new_name}`: `{declared}` is already declared in {}.",
                    display_uri(uri)
                ),
                _ => format!("Cannot rename to `{new_name}`: `{declared}` already exists."),
            },
        )
    }

    /// The function already declared as `new_name` in the namespace of the
    /// function `old_fqn`.
    fn function_name_conflict(&self, old_fqn: &str, new_name: &str) -> Option<String> {
        let new_fqn = sibling_fqn(old_fqn, new_name);
        if new_fqn.eq_ignore_ascii_case(old_fqn) {
            return None;
        }
        self.find_or_load_function(&[&new_fqn])?;
        let uri = self
            .symbols
            .global_functions
            .read()
            .get(&new_fqn)
            .map(|(uri, _)| uri.clone());
        Some(match uri {
            Some(uri) if uri.starts_with("file://") => format!(
                "Cannot rename to `{new_name}`: `{new_fqn}()` is already declared in {}.",
                display_uri(&uri)
            ),
            _ => format!("Cannot rename to `{new_name}`: `{new_fqn}()` already exists."),
        })
    }

    /// The constant already declared as `new_name` in the namespace of the
    /// constant `old_fqn`.  Constant names are case-sensitive.
    fn constant_name_conflict(&self, old_fqn: &str, new_name: &str) -> Option<String> {
        let new_fqn = sibling_fqn(old_fqn, new_name);
        if new_fqn == old_fqn {
            return None;
        }
        self.lookup_global_constant(&new_fqn)?;
        let uri = self
            .symbols
            .global_defines
            .read()
            .get(&new_fqn)
            .map(|define| define.file_uri.clone());
        Some(match uri {
            Some(uri) if uri.starts_with("file://") => format!(
                "Cannot rename to `{new_name}`: the constant `{new_fqn}` is already declared in {}.",
                display_uri(&uri)
            ),
            _ => format!("Cannot rename to `{new_name}`: the constant `{new_fqn}` already exists."),
        })
    }

    /// A name the rename writes that would reach another function or
    /// constant than the one renamed, or a name elsewhere that would start
    /// reaching the renamed one.
    ///
    /// `locations` are the rename's own occurrences.  Three ways the new
    /// name can be captured, none of which the declaring namespace shows:
    ///
    /// - a file the rename edits already imports `new_name` (`use function
    ///   Other\money;`), so the renamed call reaches the import, or two
    ///   imports claim the one name;
    /// - a global function called unqualified from a namespace falls back
    ///   to the global function only while that namespace declares none of
    ///   the name, so `money()` in `App` that reaches `\money()` today
    ///   would reach `App\money()` once a function there is renamed to it;
    /// - for a global function, the reverse: a call renamed from inside a
    ///   namespace reaches that namespace's function of the new name.
    pub(super) fn captured_name_conflict(
        &self,
        request_uri: &str,
        request_content: &str,
        locations: &[Location],
        old_fqn: &str,
        new_name: &str,
        is_function: bool,
    ) -> Option<String> {
        let old_fqn = crate::util::strip_fqn_prefix(old_fqn);
        let old_short = crate::util::short_name(old_fqn);
        let new_fqn = sibling_fqn(old_fqn, new_name);
        let same = |a: &str, b: &str| {
            let a = crate::util::strip_fqn_prefix(a);
            if is_function {
                a.eq_ignore_ascii_case(b)
            } else {
                a == b
            }
        };
        let exists = |fqn: &str| {
            if is_function {
                self.find_or_load_function(&[fqn]).is_some()
            } else {
                self.lookup_global_constant(fqn).is_some()
            }
        };
        let symbol = |fqn: &str| {
            if is_function {
                format!("`{fqn}()`")
            } else {
                format!("the constant `{fqn}`")
            }
        };

        for location in locations {
            let uri = location.uri.as_str();
            let content = if uri == request_uri {
                None
            } else {
                self.reference_file_content_arc(uri)
            };
            let content = content.as_deref().map_or(request_content, String::as_str);
            let Some(state) = self.file_state(uri) else {
                continue;
            };
            let offset = position_to_byte_offset(content, location.range.start) as u32;
            let Some(text) = super::prepare::import_aware_edit_text(
                Some(content),
                location.range,
                old_short,
                new_name,
                is_function,
            ) else {
                continue;
            };
            let unqualified = !text.contains('\\');

            let imports = state.symbol_imports_at(offset);
            let lookup = |alias: &str| {
                if is_function {
                    crate::names::lookup_import(&imports.functions, alias)
                } else {
                    imports.constants.get(alias)
                }
            };
            if let Some(imported) = lookup(new_name)
                && !same(imported, old_fqn)
                && !same(imported, &new_fqn)
                && (unqualified || lookup(old_short).is_some_and(|fqn| same(fqn, old_fqn)))
            {
                return Some(format!(
                    "Cannot rename to `{new_name}`: {} imports {} under that name.",
                    display_uri(uri),
                    symbol(crate::util::strip_fqn_prefix(imported))
                ));
            }

            if unqualified
                && !old_fqn.contains('\\')
                && let Some(namespace) = NamespaceSpan::containing(&state.namespaces, offset)
                    .and_then(|span| span.namespace.as_deref())
            {
                let local = format!("{namespace}\\{new_name}");
                if exists(&local) {
                    return Some(format!(
                        "Cannot rename to `{new_name}`: in {}, `{new_name}` would reach {} instead.",
                        display_uri(uri),
                        symbol(&local)
                    ));
                }
            }
        }

        if !old_fqn.contains('\\') || !exists(new_name) {
            return None;
        }
        let captured = if is_function {
            self.find_function_references(&new_fqn, new_name, false)
        } else {
            self.find_constant_references(&new_fqn, new_name, false)
        };
        captured.iter().find_map(|location| {
            let uri = location.uri.as_str();
            let content = self.reference_file_content_arc(uri)?;
            let start = position_to_byte_offset(&content, location.range.start);
            let end = position_to_byte_offset(&content, location.range.end);
            let written = content.get(start..end)?;
            let (global, kind) = if is_function {
                (format!("`{new_name}()`"), "function")
            } else {
                (format!("constant `{new_name}`"), "constant")
            };
            (!written.contains('\\')).then(|| {
                format!(
                    "Cannot rename to `{new_name}`: {} uses the global {global} by its short \
                     name, which would reach the renamed {kind} instead.",
                    display_uri(uri),
                )
            })
        })
    }

    /// A class the member rename reaches that already has a member of the
    /// same kind named `new_name`: declared in the class itself, which
    /// covers a subclass the rename reaches, or inherited from a parent,
    /// trait or interface.
    pub(super) fn member_name_conflict(
        &self,
        uri: &str,
        content: &str,
        span: &SymbolSpan,
        new_name: &str,
    ) -> Option<String> {
        let target = self.member_rename_target(uri, content, span)?;
        let new_name = new_name.strip_prefix('$').unwrap_or(new_name);
        let same_name = |a: &str, b: &str| match target.kind {
            MemberRefKind::Method => a.eq_ignore_ascii_case(b),
            _ => a == b,
        };
        if matches!(target.kind, MemberRefKind::Either) || same_name(&target.name, new_name) {
            return None;
        }

        if target.kind == MemberRefKind::Method
            && self.shared_route_action(&target.classes, &target.name)
        {
            return Some(format!(
                "Cannot rename {}() because one route action calls it on multiple controllers.",
                target.name
            ));
        }

        // A private member of a parent is not inherited, but a trait's is
        // copied into the class that uses it.
        let declares = |class: &ClassInfo, inherited: bool| {
            let visible = |visibility: Visibility| {
                !inherited
                    || visibility != Visibility::Private
                    || class.kind == ClassLikeKind::Trait
            };
            match target.kind {
                MemberRefKind::Method => class
                    .methods
                    .iter()
                    .any(|m| same_name(&m.name, new_name) && visible(m.visibility)),
                MemberRefKind::Property => class
                    .properties
                    .iter()
                    .any(|p| same_name(&p.name, new_name) && visible(p.visibility)),
                MemberRefKind::Constant => class
                    .constants
                    .iter()
                    .any(|c| same_name(&c.name, new_name) && visible(c.visibility)),
                MemberRefKind::Either => false,
            }
        };
        let member = |class: &str| match target.kind {
            MemberRefKind::Method => format!("`{class}::{new_name}()`"),
            MemberRefKind::Property => format!("`{class}::${new_name}`"),
            _ => format!("`{class}::{new_name}`"),
        };

        let class_loader = |name: Fqn<'_>| self.find_or_load_receiver_class(&name);
        target.classes.iter().find_map(|fqn| {
            let class = class_loader(Fqn::new(fqn))?;
            let name = shown_class_name(fqn);
            if declares(&class, false) {
                return Some(format!(
                    "Cannot rename to `{new_name}`: `{name}` already declares {}.",
                    member(name)
                ));
            }
            let (_, ancestor) =
                find_declaring_ancestor(&class, &class_loader, &|a| declares(a, true))?;
            let how = if ancestor.kind == ClassLikeKind::Trait {
                "uses"
            } else {
                "inherits"
            };
            Some(format!(
                "Cannot rename to `{new_name}`: `{name}` already {how} {}.",
                member(&ancestor.fqn())
            ))
        })
    }

    /// A variable named `new_name` that is already visible in a scope the
    /// variable rename reaches, so that the two would become one.
    ///
    /// `locations` are the rename's own occurrences.  A rename started on a
    /// label or a promoted property reaches a parameter in another file, so
    /// each occurrence is read against its own file.  A property
    /// declaration is not a variable and holds no scope of its own.
    pub(super) fn variable_name_conflict(
        &self,
        locations: &[Location],
        new_name: &str,
    ) -> Option<String> {
        let new_name = new_name.strip_prefix('$').unwrap_or(new_name);
        let mut by_file: HashMap<&str, Vec<&Location>> = HashMap::new();
        for location in locations {
            by_file
                .entry(location.uri.as_str())
                .or_default()
                .push(location);
        }

        let mut variable_found = false;
        for (uri, file_locations) in by_file {
            let (Some(map), Some(content)) = (
                self.symbol_map_for(uri),
                self.reference_file_content_arc(uri),
            ) else {
                continue;
            };
            let is_variable = |name: &str, offset: u32| {
                map.var_def_kind_at(name, offset) != Some(&VarDefKind::Property)
            };
            let scopes: HashSet<u32> = file_locations
                .iter()
                .filter_map(|location| {
                    let offset = position_to_byte_offset(&content, location.range.start) as u32;
                    let name = match &map.lookup(offset)?.kind {
                        SymbolKind::Variable { name } | SymbolKind::CompactVariable { name } => {
                            name
                        }
                        _ => return None,
                    };
                    is_variable(name, offset).then(|| map.find_variable_scope(name, offset))
                })
                .collect();
            if scopes.is_empty() {
                continue;
            }
            variable_found = true;

            let taken = map.spans.iter().any(|span| match &span.kind {
                SymbolKind::Variable { name } | SymbolKind::CompactVariable { name } => {
                    name == new_name
                        && is_variable(name, span.start)
                        && scopes.contains(&map.find_variable_scope(name, span.start))
                }
                _ => false,
            }) || map.var_defs.iter().any(|def| {
                def.name == new_name
                    && def.kind != VarDefKind::Property
                    && scopes.contains(&def.scope_start)
            });
            if taken {
                return Some(format!(
                    "Cannot rename to `${new_name}`: a variable `${new_name}` is already used in this scope."
                ));
            }
        }

        (variable_found && SUPERGLOBALS.contains(&new_name))
            .then(|| format!("Cannot rename to `${new_name}`: `${new_name}` is a superglobal."))
    }

    /// For a rename that reaches a promoted constructor parameter from
    /// somewhere other than the parameter itself (a named argument), the
    /// property it declares is renamed too, so that property's class must
    /// not already have one of the new name.
    pub(super) fn promoted_property_conflict(
        &self,
        locations: &[Location],
        new_name: &str,
    ) -> Option<String> {
        locations.iter().find_map(|location| {
            let uri = location.uri.as_str();
            let content = self.reference_file_content_arc(uri)?;
            let offset = position_to_byte_offset(&content, location.range.start) as u32;
            if !self.is_promoted_property_param(uri, offset) {
                return None;
            }
            let span = self.symbol_map_for(uri)?.lookup(offset)?.clone();
            self.member_name_conflict(uri, &content, &span, new_name)
        })
    }
}

/// A file URI as the path a refusal names.
fn display_uri(uri: &str) -> String {
    crate::util::uri_to_path(uri)
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| uri.to_string())
}

/// `new_name` in the namespace `fqn` is declared in.
fn sibling_fqn(fqn: &str, new_name: &str) -> String {
    let fqn = crate::util::strip_fqn_prefix(fqn);
    match fqn.rsplit_once('\\') {
        Some((namespace, _)) => format!("{namespace}\\{new_name}"),
        None => new_name.to_string(),
    }
}
