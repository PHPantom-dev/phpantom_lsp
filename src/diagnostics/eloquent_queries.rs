//! Literal column and relationship names in Eloquent queries.

use std::cell::LazyCell;
use std::collections::HashMap;
use std::sync::Arc;

use mago_span::HasSpan;
use mago_syntax::cst::{ArgumentList, Expression};
use tower_lsp_server::gen_lsp_types::{Diagnostic, DiagnosticSeverity};

use crate::Backend;
use crate::ast_walk::visit_method_calls;
use crate::atom::ascii_lowercase_atom;
use crate::call_args::argument_at;
use crate::class_lookup::{Fqn, ResolvedClassLoader, is_subtype_of_named};
use crate::inheritance::{ancestors, ancestors_load, find_declaring_ancestor};
use crate::parser::{unwrap_parens, with_parsed_program};
use crate::text_scan::{sql_column, sql_identifier};
use crate::type_engine::resolver::resolve_target_classes;
use crate::types::{ClassInfo, ELOQUENT_COLLECTION_FQN, ResolvedType};
use crate::virtual_members::laravel::helpers::extract_string_literal;
use crate::virtual_members::laravel::{
    ELOQUENT_BUILDER_FQN, ELOQUENT_MODEL_FQN, ELOQUENT_RELATION_FQN, model_connection_and_table,
    model_of_receiver, resolve_relation_chain_details,
};

use super::helpers::{FileDiagnosticContext, make_diagnostic};

mod arguments;
use arguments::{Names, query_names, visit_names};

fn query_model(
    receiver: &ResolvedType,
    method: &str,
    loader: &ResolvedClassLoader<'_>,
) -> Option<Arc<ClassInfo>> {
    let model = model_of_receiver(receiver, loader)?;
    let class = receiver.class_info.as_ref()?;
    if model.is_abstract || model.fqn() == ELOQUENT_MODEL_FQN {
        return None;
    }
    let direct = class.fqn() == model.fqn();
    if !direct {
        let collection = matches!(method, "load" | "loadmissing" | "loadcount")
            && is_subtype_of_named(&receiver.type_string, ELOQUENT_COLLECTION_FQN, loader);
        if !collection
            && ![ELOQUENT_BUILDER_FQN, ELOQUENT_RELATION_FQN]
                .iter()
                .any(|base| is_subtype_of_named(&receiver.type_string, base, loader))
        {
            return None;
        }
        if !collection
            && !matches!(receiver.type_string.kind(), crate::php_type::TypeKind::Generic(g) if g.args.first().and_then(|arg| arg.base_name()) == Some(&model.fqn()))
        {
            return None;
        }
    }
    // User-declared overrides can give a string parameter a different meaning.
    let declared = if direct {
        Arc::clone(&model)
    } else {
        loader(Fqn::new(&class.fqn()))?
    };
    if overrides_query_method(&declared, method, loader)
        || direct
            && crate::virtual_members::laravel::custom_builder_fqn(&model, loader)
                .and_then(|fqn| loader(Fqn::new(&fqn)))
                .is_some_and(|builder| overrides_query_method(&builder, method, loader))
    {
        return None;
    }
    Some(model)
}

fn overrides_query_method(
    class: &ClassInfo,
    method: &str,
    loader: &ResolvedClassLoader<'_>,
) -> bool {
    let framework = |c: &ClassInfo| c.fqn().starts_with("Illuminate\\Database\\Eloquent\\");
    let overrides = |c: &ClassInfo| c.get_method(method).is_some_and(|m| !m.is_virtual);
    !framework(class)
        && (overrides(class)
            || find_declaring_ancestor(class, loader, &|c| framework(c) || overrides(c))
                .is_some_and(|(_, owner)| !framework(&owner)))
}

#[derive(Default)]
struct Joins<'a> {
    tables: Vec<(&'a str, &'a str)>,
    open: bool,
}

impl<'a> Joins<'a> {
    fn record(&mut self, method: &str, args: &ArgumentList<'_>, content: &'a str) {
        let joined = matches!(method, "join" | "leftjoin" | "rightjoin" | "crossjoin")
            .then(|| argument_at(args, 0, b"table"))
            .flatten()
            .and_then(|expr| extract_string_literal(expr, content))
            .and_then(|(text, _, _)| {
                let mut words = text.split_ascii_whitespace();
                let table = words.next().filter(|s| sql_identifier(s))?;
                let alias = match words.next() {
                    None => table,
                    Some(as_) if as_.eq_ignore_ascii_case("as") => {
                        words.next().filter(|s| sql_identifier(s))?
                    }
                    _ => return None,
                };
                words.next().is_none().then_some((table, alias))
            });
        if let Some(joined) = joined {
            self.tables.push(joined);
        } else {
            self.open = true;
        }
    }

    fn missing_column(
        &self,
        schema: &crate::virtual_members::laravel::database_schema::SchemaIndex,
        connection: &str,
        base: &str,
        qualifier: Option<&str>,
        column: &str,
    ) -> Option<String> {
        if self.open {
            return None;
        }
        let mut tables = std::iter::once((base, base))
            .chain(self.tables.iter().copied())
            .filter(|(_, alias)| qualifier.is_none_or(|q| q.eq_ignore_ascii_case(alias)));
        let (first, _) = tables.next()?;
        let missing = |name: &str| {
            schema
                .table(connection, name)
                .is_some_and(|t| !t.incomplete && t.column(column).is_none())
        };
        if !missing(first) || !tables.all(|(table, _)| missing(table)) {
            return None;
        }
        Some(if qualifier.is_none() && !self.tables.is_empty() {
            format!("Column '{column}' is not a column of the tables in this query")
        } else {
            format!("Column '{column}' is not a column of table '{first}'")
        })
    }
}

/// A builder supplied by another expression can carry joins and a custom FROM.
/// Only a chain rooted at a model proves its unqualified column namespace.
fn model_rooted(object: &Expression<'_>) -> bool {
    use mago_syntax::cst::{Call, ClassLikeMemberSelector};
    let mut base = unwrap_parens(object);
    loop {
        let (method, parent) = match base {
            Expression::Call(Call::Method(m)) => (&m.method, Some(m.object)),
            Expression::Call(Call::NullSafeMethod(m)) => (&m.method, Some(m.object)),
            Expression::Call(Call::StaticMethod(m)) => (&m.method, None),
            _ => return false,
        };
        let ClassLikeMemberSelector::Identifier(name) = method else {
            return false;
        };
        let name = crate::atom::ascii_lowercase_atom_bytes(name.value);
        // An application scope can change the FROM clause or add arbitrary joins.
        if !matches!(
            name.as_str(),
            "query" | "newquery" | "orderby" | "orderbydesc"
        ) && query_names(&name).is_none()
            && !changes_tables(&name)
        {
            return false;
        }
        let Some(parent) = parent else {
            return true;
        };
        base = unwrap_parens(parent);
    }
}

/// Whether an earlier call in the chain can add a result-set alias, such as
/// `posts_count` from `withCount('posts')` or `total` from `select('sum(x) as total')`,
/// which `pluck()` and `value()` read like a column.
fn adds_result_aliases(object: &Expression<'_>) -> bool {
    use mago_syntax::cst::{Call, ClassLikeMemberSelector};
    let mut base = unwrap_parens(object);
    loop {
        let (method, parent) = match base {
            Expression::Call(Call::Method(m)) => (&m.method, Some(m.object)),
            Expression::Call(Call::NullSafeMethod(m)) => (&m.method, Some(m.object)),
            Expression::Call(Call::StaticMethod(m)) => (&m.method, None),
            _ => return false,
        };
        if let ClassLikeMemberSelector::Identifier(name) = method {
            let name = crate::atom::ascii_lowercase_atom_bytes(name.value);
            if name.starts_with("select")
                || matches!(
                    name.as_str(),
                    "addselect"
                        | "withcount"
                        | "withsum"
                        | "withavg"
                        | "withmin"
                        | "withmax"
                        | "withexists"
                        | "withaggregate"
                )
            {
                return true;
            }
        }
        let Some(parent) = parent else {
            return false;
        };
        base = unwrap_parens(parent);
    }
}

fn changes_tables(method: &str) -> bool {
    method.contains("join") || matches!(method, "from" | "fromraw" | "fromsub")
}

impl Backend {
    /// Check names only after confirming that the receiver queries a concrete model.
    pub(super) fn collect_eloquent_query_diagnostics(
        &self,
        ctx: &FileDiagnosticContext,
        uri: &str,
        content: &str,
        out: &mut Vec<Diagnostic>,
    ) {
        let members = &ctx.symbol_map.member_access_indices;
        if !members
            .keys()
            .any(|m| query_names(&ascii_lowercase_atom(m)).is_some())
        {
            return;
        }
        let loaders = self.file_loaders(&ctx.file);
        let loader = loaders.resolved_class_loader();
        with_parsed_program(content, "eloquent_query_names", |program, content| {
            // A later join in the same fluent chain contributes columns to earlier calls, too.
            let mut joins = HashMap::<u32, Joins>::new();
            if members
                .keys()
                .any(|m| changes_tables(&ascii_lowercase_atom(m)))
            {
                visit_method_calls(program, |object, method, _, args| {
                    let method = ascii_lowercase_atom(method);
                    if !changes_tables(&method) {
                        return;
                    }
                    joins
                        .entry(object.span().start.offset)
                        .or_default()
                        .record(&method, args, content);
                });
            }
            visit_method_calls(program, |object, method, access, args| {
                let method = ascii_lowercase_atom(method);
                let Some(kind) = query_names(&method) else {
                    return;
                };
                let span = object.span();
                if !super::incremental::reports_site(args.span().start.offset) {
                    return;
                }
                let model = LazyCell::new(|| {
                    let subject = &content[span.start.offset as usize..span.end.offset as usize];
                    let rctx = loaders.resolution_ctx_at(content, span.start.offset);
                    let targets = resolve_target_classes(subject, access, &rctx);
                    let [receiver] = targets.as_slice() else {
                        return None;
                    };
                    let model = query_model(receiver, &method, loader)?;
                    let direct = receiver
                        .class_info
                        .as_ref()
                        .is_some_and(|c| c.fqn() == model.fqn());
                    Some((model, direct))
                });
                let table = LazyCell::new(|| {
                    // Table and connection settings can be inherited from a base model or trait.
                    let merged = crate::virtual_members::resolve_class_fully_cached(
                        &model.as_ref()?.0,
                        loader,
                        &self.resolved_class_cache,
                    );
                    model_connection_and_table(&merged, Some(&self.resolved_class_cache))
                });
                visit_names(kind, &method, args, content, |expr, prefix| {
                    let Some((text, start, _)) = extract_string_literal(expr, content) else {
                        return;
                    };
                    let (code, at, name, message) = if kind == Names::Relations {
                        // Eager loads can select columns (author:id,name) or alias an aggregate.
                        let path = text.split([':', ' ']).next().unwrap_or(text);
                        if !path.split('.').all(sql_identifier) {
                            return;
                        }
                        let Some((model, _)) = model.as_ref() else {
                            return;
                        };
                        let joined;
                        let full_path = if prefix.is_empty() {
                            path
                        } else {
                            joined = format!("{prefix}{path}");
                            &joined
                        };
                        let Some((offset, segment, owner)) =
                            self.missing_eloquent_relation(model, full_path, loader)
                        else {
                            return;
                        };
                        // A missing parent was already reported at the enclosing array key.
                        let Some(local) = offset.checked_sub(prefix.len()) else {
                            return;
                        };
                        (
                            "invalid_eloquent_relation",
                            start + local,
                            &path[local..local + segment.len()],
                            format!("Relation '{segment}' is not declared by model {owner}"),
                        )
                    } else {
                        let Some((qualifier, offset, column)) = sql_column(text) else {
                            return;
                        };
                        if qualifier.is_none()
                            && !model.as_ref().is_some_and(|(_, direct)| *direct)
                            && !model_rooted(object)
                        {
                            return;
                        }
                        if qualifier.is_none()
                            && matches!(method.as_str(), "pluck" | "value")
                            && adds_result_aliases(object)
                        {
                            return;
                        }
                        let Some((connection, base)) = table.as_ref() else {
                            return;
                        };
                        let schema = self.laravel.schema_index.read();
                        let empty = Joins::default();
                        let joins = joins.get(&span.start.offset).unwrap_or(&empty);
                        let Some(message) =
                            joins.missing_column(&schema, connection, base, qualifier, column)
                        else {
                            return;
                        };
                        ("invalid_eloquent_column", start + offset, column, message)
                    };
                    if let Some(range) =
                        self.offset_range_to_lsp_range(uri, content, at, at + name.len())
                    {
                        out.push(make_diagnostic(
                            range,
                            DiagnosticSeverity::Warning,
                            code,
                            message,
                        ));
                    }
                });
            });
        });
    }

    fn missing_eloquent_relation<'a>(
        &self,
        root: &Arc<ClassInfo>,
        path: &'a str,
        loader: &ResolvedClassLoader<'_>,
    ) -> Option<(usize, &'a str, String)> {
        let mut owners = Vec::new();
        let mut offset = 0;
        let mut segments = path.split('.').peekable();
        loop {
            let segment = segments.next()?;
            let models = if owners.is_empty() {
                std::slice::from_ref(root)
            } else {
                &owners
            };
            let mut next = Vec::new();
            let mut all_missing = true;
            for model in models {
                // A morphTo() relation names the base model, and an abstract or
                // interface target stands for subclasses that may declare more.
                if model.is_abstract
                    || model.kind != crate::types::ClassLikeKind::Class
                    || model.fqn() == ELOQUENT_MODEL_FQN
                {
                    return None;
                }
                let resolved = crate::virtual_members::resolve_class_fully_cached(
                    model,
                    loader,
                    &self.resolved_class_cache,
                );
                if resolved.get_method(segment).is_none() {
                    let fqn = model.fqn();
                    // A related model may already contain inherited methods with its
                    // generic arguments substituted. Only its declarations can override __call.
                    let declared = loader(Fqn::new(&fqn))?;
                    if !ancestors_load(&declared, loader)
                        || overrides_query_method(&declared, "__call", loader)
                        || self.laravel.macros.read().may_answer_call(&fqn, segment)
                        || ancestors(model, loader).any(|(parent, _)| {
                            self.laravel.macros.read().may_answer_call(&parent, segment)
                        })
                    {
                        return None;
                    }
                } else {
                    all_missing = false;
                    segments.peek()?;
                    let related = resolve_relation_chain_details(
                        model,
                        segment,
                        loader,
                        Some(&self.resolved_class_cache),
                    )?;
                    if next.is_empty() {
                        next = related.models;
                    } else {
                        next.extend(related.models);
                    }
                }
            }
            if all_missing {
                return Some((offset, segment, models.first()?.fqn().to_string()));
            }
            owners = next;
            offset += segment.len() + 1;
        }
    }
}

#[cfg(test)]
mod tests;
