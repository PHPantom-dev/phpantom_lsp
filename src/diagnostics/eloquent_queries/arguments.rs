//! Bind Eloquent query arguments to the column and relation names they contain.

use mago_syntax::cst::{Argument, ArgumentList, ArrayElement, Expression};

use crate::parser::{array_literal_elements, unwrap_parens};
use crate::virtual_members::laravel::helpers::extract_string_literal;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Names {
    Relations,
    Columns,
    Conditions,
    Compare,
    Pluck,
    BetweenColumns,
    ValueBetween,
}

/// Classify the case-folded PHP method name before resolving its receiver.
pub(super) fn query_names(method: &str) -> Option<Names> {
    Some(match method {
        "with" | "without" | "has" | "orhas" | "doesnthave" | "ordoesnthave" | "wherehas"
        | "orwherehas" | "wheredoesnthave" | "orwheredoesnthave" | "withwherehas" | "withcount"
        | "withsum" | "withavg" | "withmin" | "withmax" | "withexists" | "load" | "loadmissing"
        | "loadcount" => Names::Relations,
        "where" | "orwhere" | "wherenot" | "orwherenot" | "firstwhere" => Names::Conditions,
        "wherecolumn" | "orwherecolumn" => Names::Compare,
        "pluck" => Names::Pluck,
        "select" | "addselect" | "value" | "increment" | "decrement" => Names::Columns,
        _ => match method.strip_prefix("or").unwrap_or(method) {
            "wherebetweencolumns" | "wherenotbetweencolumns" => Names::BetweenColumns,
            "wherevaluebetween" | "wherevaluenotbetween" => Names::ValueBetween,
            "wherevectorsimilarto"
            | "wherevectordistancelessthan"
            | "wherepast"
            | "wherenoworpast"
            | "wherefuture"
            | "wherenoworfuture"
            | "wheretoday"
            | "wherebeforetoday"
            | "wheretodayorbefore"
            | "whereaftertoday"
            | "wheretodayorafter"
            | "wherein"
            | "wherenotin"
            | "whereintegerinraw"
            | "whereintegernotinraw"
            | "wherenull"
            | "wherenotnull"
            | "wherebetween"
            | "wherenotbetween"
            | "wheredate"
            | "whereday"
            | "wheremonth"
            | "whereyear"
            | "wheretime"
            | "wherelike"
            | "wherenotlike"
            | "wherejsoncontains"
            | "wherejsonlength"
            | "wherejsondoesntcontain"
            | "wherejsoncontainskey"
            | "wherejsondoesntcontainkey"
            | "wherejsonoverlaps"
            | "wherejsondoesntoverlap"
            | "whererowvalues"
            | "wherefulltext"
            | "whereall"
            | "whereany"
            | "wherenone"
            | "wherenullsafeequals" => Names::Columns,
            _ => return None,
        },
    })
}

/// Laravel nests eager-load arrays under their string key. Keep the prefix
/// separate from the literal so the diagnostic still points into the source.
fn visit_eager_names<'a>(
    expr: &'a Expression<'a>,
    content: &str,
    prefix: &str,
    visit: &mut impl FnMut(&'a Expression<'a>, &str),
) {
    let Some(items) = array_literal_elements(unwrap_parens(expr)) else {
        visit(expr, prefix);
        return;
    };
    for item in items.iter() {
        match item {
            ArrayElement::KeyValue(pair) => {
                visit(pair.key, prefix);
                if array_literal_elements(unwrap_parens(pair.value)).is_some()
                    && let Some((key, _, _)) = extract_string_literal(pair.key, content)
                {
                    let path = key.split(':').next().unwrap_or(key);
                    visit_eager_names(pair.value, content, &format!("{prefix}{path}."), visit);
                }
            }
            ArrayElement::Value(value) => visit(value.value, prefix),
            _ => {}
        }
    }
}

pub(super) fn visit_names<'a>(
    kind: Names,
    method: &str,
    args: &'a ArgumentList<'a>,
    content: &str,
    mut visit: impl FnMut(&'a Expression<'a>, &str),
) {
    for (index, arg) in args.arguments.iter().enumerate() {
        if arg.is_unpacked() {
            break;
        }
        let named = match arg {
            Argument::Named(n) => Some(crate::atom::bytes_to_str(n.name.value)),
            _ => None,
        };
        let takes = match named {
            Some(name) => match kind {
                Names::Relations => matches!(name, "relation" | "relations"),
                Names::Compare => {
                    matches!(name, "first" | "second")
                        || (name == "operator" && args.arguments.len() == 2)
                }
                Names::Pluck => matches!(name, "column" | "key"),
                Names::BetweenColumns => matches!(name, "column" | "values"),
                Names::ValueBetween => name == "columns",
                _ => matches!(name, "column" | "columns"),
            },
            None if kind == Names::ValueBetween => index == 1,
            None => {
                index == 0
                    || match kind {
                        Names::Compare => index == 2 || (index == 1 && args.arguments.len() == 2),
                        Names::Pluck | Names::BetweenColumns => index == 1,
                        _ => matches!(
                            method,
                            "select"
                                | "addselect"
                                | "with"
                                | "without"
                                | "load"
                                | "loadmissing"
                                | "withcount"
                                | "loadcount"
                        ),
                    }
            }
        };
        if !takes {
            continue;
        }
        let expr = unwrap_parens(arg.value());
        if kind == Names::Relations {
            visit_eager_names(expr, content, "", &mut visit);
        } else if let Some(items) = array_literal_elements(expr) {
            for item in items.iter() {
                match item {
                    ArrayElement::KeyValue(pair)
                        if matches!(kind, Names::Conditions | Names::Compare) =>
                    {
                        visit(pair.key, "");
                        if kind == Names::Compare {
                            visit(pair.value, "");
                        }
                    }
                    ArrayElement::Value(v)
                        if matches!(kind, Names::Conditions | Names::Compare) =>
                    {
                        // A condition tuple holds a column, an optional operator, and a value (or another column).
                        if let Some(tuple) = array_literal_elements(v.value) {
                            if let Some(ArrayElement::Value(first)) = tuple.first() {
                                visit(first.value, "");
                            }
                            if kind == Names::Compare
                                && (2..=3).contains(&tuple.len())
                                && let Some(ArrayElement::Value(last)) = tuple.last()
                            {
                                visit(last.value, "");
                            }
                        }
                    }
                    ArrayElement::Value(v) => visit(v.value, ""),
                    _ => {}
                }
            }
        } else {
            visit(expr, "");
        }
    }
}
