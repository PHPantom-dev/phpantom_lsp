//! Replaying a query builder: the calls made on one bind their arguments
//! and build up the parts of the DQL that decide its result, which the
//! reader then types like any other query.

use crate::class_lookup::ResolvedClassLoader;
use crate::php_type::{PhpType, TypeKind};
use crate::types::ClassInfo;

use super::{ENTITY_MANAGER, EntityModel, query_of, query_type, string_literals};

/// The `TKey` and `TResult` of a query a builder in `state` builds.
pub(crate) fn builder_query_type(state: &QueryBuilderState, model: &dyn EntityModel) -> PhpType {
    match state.kind {
        StatementKind::Update | StatementKind::Delete => query_of(PhpType::void(), PhpType::void()),
        StatementKind::Select => query_type(&state.dql(), model),
    }
}

/// What a query builder's statement does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub(crate) enum StatementKind {
    #[default]
    Select,
    Update,
    Delete,
}

/// What a variable a query builder declares stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AliasRoot<'a> {
    /// The entity a range declaration, or a join of an entity, names.
    Entity(&'a str),
    /// The target of the association `field` of what the variable `alias`
    /// stands for.
    Association { alias: &'a str, field: &'a str },
}

/// A range declaration a builder's `from()` adds, with the joins attached
/// to it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
struct FromPart {
    entity: String,
    alias: String,
    index_by: Option<String>,
    joins: Vec<String>,
    /// The variable each join declares, with the association path or
    /// entity it joins.
    join_aliases: Vec<(String, String)>,
}

/// An argument a builder method is called with, as far as its value is
/// known.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum BuilderArg {
    /// The strings it holds: one for a string, each element for an array.
    Strings(Vec<String>),
    /// `null`.
    Null,
    /// `true` or `false`.
    Bool(bool),
    /// An object `new` makes of the class `class` with the arguments
    /// `args`: an expression object `add()` takes.
    New { class: String, args: Vec<CallArg> },
    /// A value that is not known.
    Unknown,
}

impl BuilderArg {
    /// What a value of type `ty` holds: `null`, the class a class string
    /// names, or a string.
    pub(crate) fn of_type(ty: &PhpType) -> Self {
        if ty.is_null() {
            return BuilderArg::Null;
        }
        if ty.is_true() || ty.is_false() {
            return BuilderArg::Bool(ty.is_true());
        }
        if let TypeKind::ClassString(Some(inner)) = ty.kind()
            && let TypeKind::Named(class) = inner.kind()
        {
            return BuilderArg::Strings(vec![class.to_string()]);
        }
        match string_literals(ty) {
            Some(strings) if strings.len() == 1 => BuilderArg::Strings(strings),
            _ => BuilderArg::Unknown,
        }
    }

    /// The one string the argument holds.
    fn single_string(&self) -> Option<String> {
        self.string().map(str::to_string)
    }

    fn string(&self) -> Option<&str> {
        match self {
            BuilderArg::Strings(strings) => match strings.as_slice() {
                [only] => Some(only),
                _ => None,
            },
            _ => None,
        }
    }

    /// The string an optional argument holds: `Some(None)` when left out or
    /// `null`, `None` when not known.
    fn optional_string(arg: Option<&Self>) -> Option<Option<String>> {
        match arg {
            None | Some(BuilderArg::Null) => Some(None),
            Some(arg) => arg.string().map(|s| Some(s.to_string())),
        }
    }
}

/// An argument of a builder call as written: its name when it is named,
/// whether it is spread, and what it holds.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CallArg {
    pub(crate) name: Option<String>,
    pub(crate) spread: bool,
    pub(crate) value: BuilderArg,
}

/// `args` bound to the parameters `params`, in order.  `None` when an
/// argument is spread, or names no parameter.
fn bind(args: Vec<CallArg>, params: &[&str]) -> Option<Vec<Option<BuilderArg>>> {
    let mut bound: Vec<Option<BuilderArg>> = vec![None; params.len()];
    let mut position = 0;
    for arg in args {
        if arg.spread {
            return None;
        }
        let index = match &arg.name {
            Some(name) => params.iter().position(|p| p == name)?,
            None => {
                position += 1;
                position - 1
            }
        };
        *bound.get_mut(index)? = Some(arg.value);
    }
    Some(bound)
}

/// The arguments of a call of the builder method `method`, bound to its
/// parameters (every argument, in order, for a variadic method).  `None`
/// for a method whose effect is not known.
pub(crate) fn builder_args(method: &str, args: Vec<CallArg>) -> Option<Vec<Option<BuilderArg>>> {
    match builder_parameters(method)? {
        Some(params) => bind(args, params),
        // A spread argument holds values that are not known.
        None => Some(
            args.into_iter()
                .map(|arg| {
                    Some(if arg.spread || arg.name.is_some() {
                        BuilderArg::Unknown
                    } else {
                        arg.value
                    })
                })
                .collect(),
        ),
    }
}

/// The parts of the DQL a query builder has built so far that decide its
/// result.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct QueryBuilderState {
    kind: StatementKind,
    select: Vec<String>,
    from: Vec<FromPart>,
}

/// The builder methods that only filter, order, or page the rows, or set
/// the query's parameters or caching: the result's type is the same
/// whatever their arguments.
const RESULT_NEUTRAL_METHODS: &[&str] = &[
    "where",
    "andWhere",
    "orWhere",
    "having",
    "andHaving",
    "orHaving",
    "orderBy",
    "addOrderBy",
    "groupBy",
    "addGroupBy",
    "set",
    "setParameter",
    "setParameters",
    "setFirstResult",
    "setMaxResults",
    "addCriteria",
    "distinct",
    "setCacheable",
    "setCacheRegion",
    "setLifetime",
    "setCacheMode",
];

/// The parameter names of the builder methods that shape the result, in
/// order; a variadic method's names are `None`.
pub(crate) fn builder_parameters(method: &str) -> Option<Option<&'static [&'static str]>> {
    const METHODS: &[(&str, Option<&[&str]>)] = &[
        ("select", None),
        ("addSelect", None),
        ("from", Some(&["from", "alias", "indexBy"])),
        (
            "join",
            Some(&["join", "alias", "conditionType", "condition", "indexBy"]),
        ),
        (
            "innerJoin",
            Some(&["join", "alias", "conditionType", "condition", "indexBy"]),
        ),
        (
            "leftJoin",
            Some(&["join", "alias", "conditionType", "condition", "indexBy"]),
        ),
        ("indexBy", Some(&["alias", "indexBy"])),
        ("delete", Some(&["delete", "alias"])),
        ("update", Some(&["update", "alias"])),
        ("add", Some(&["dqlPartName", "dqlPart", "append"])),
    ];
    METHODS
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(method))
        .map(|&(_, params)| params)
}

/// Whether a call of `method` leaves the result's type as it was.
pub(crate) fn is_result_neutral(method: &str) -> bool {
    RESULT_NEUTRAL_METHODS
        .iter()
        .any(|name| name.eq_ignore_ascii_case(method))
}

/// Whether `method` is a builder method [`QueryBuilderState::apply`]
/// replays: one that returns the builder it was called on, changed or not.
pub(crate) fn is_replayed(method: &str) -> bool {
    is_result_neutral(method) || builder_parameters(method).is_some()
}

/// The DQL parts `add()` sets that only filter, order, or group the rows.
const RESULT_NEUTRAL_PARTS: &[&str] = &["distinct", "set", "where", "groupBy", "having", "orderBy"];

/// `Doctrine\ORM\Query\Expr\Select`, which `add('select', …)` takes.
const EXPR_SELECT: &str = "Doctrine\\ORM\\Query\\Expr\\Select";

/// `Doctrine\ORM\Query\Expr\From`, which `add('from', …)` takes.
const EXPR_FROM: &str = "Doctrine\\ORM\\Query\\Expr\\From";

/// Whether `arg` is an object `new` makes of `class`, and with which
/// arguments.
fn new_of<'a>(arg: &'a BuilderArg, class: &str) -> Option<&'a [CallArg]> {
    match arg {
        BuilderArg::New { class: name, args }
            if name
                .strip_prefix('\\')
                .unwrap_or(name)
                .eq_ignore_ascii_case(class) =>
        {
            Some(args)
        }
        _ => None,
    }
}

impl QueryBuilderState {
    /// The builder `EntityRepository::createQueryBuilder($alias, $indexBy)`
    /// returns for `entity`, given the call's arguments.
    pub(crate) fn for_repository(entity: &str, args: Vec<CallArg>) -> Option<Self> {
        let args = bind(args, &["alias", "indexBy"])?;
        let alias = args.first()?.as_ref()?.single_string()?;
        let index_by = BuilderArg::optional_string(args.get(1).and_then(Option::as_ref))?;
        Some(Self {
            kind: StatementKind::Select,
            select: vec![alias.clone()],
            from: vec![FromPart {
                entity: entity.to_string(),
                alias,
                index_by,
                ..FromPart::default()
            }],
        })
    }

    /// Apply a call of `method`, given its arguments bound to the
    /// parameters [`builder_parameters`] lists (every positional argument
    /// for a variadic method).  `None` when the call's effect on the result
    /// is not known.
    pub(crate) fn apply(&mut self, method: &str, args: &[Option<BuilderArg>]) -> Option<()> {
        if is_result_neutral(method) {
            return Some(());
        }
        let is = |name: &str| method.eq_ignore_ascii_case(name);
        let arg = |i: usize| args.get(i).and_then(Option::as_ref);
        let required = |i: usize| arg(i).and_then(BuilderArg::string).map(str::to_string);
        if is("select") || is("addSelect") {
            self.kind = StatementKind::Select;
            let mut selects = Vec::new();
            for arg in args {
                match arg.as_ref()? {
                    BuilderArg::Strings(strings) => selects.extend(strings.iter().cloned()),
                    _ => return None,
                }
            }
            if is("select") {
                if selects.is_empty() {
                    return Some(());
                }
                self.select = selects;
            } else {
                self.select.extend(selects);
            }
        } else if is("from") {
            self.from.push(FromPart {
                entity: required(0)?,
                alias: required(1)?,
                index_by: BuilderArg::optional_string(arg(2))?,
                ..FromPart::default()
            });
        } else if is("join") || is("innerJoin") || is("leftJoin") {
            let join = required(0)?;
            let alias = required(1)?;
            let index_by = BuilderArg::optional_string(arg(4))?;
            let parent = join.split_once('.').map(|(parent, _)| parent);
            let root = self
                .from
                .iter()
                .position(|f| Some(f.alias.as_str()) == parent)
                .or_else(|| {
                    self.from.iter().position(|f| {
                        f.join_aliases
                            .iter()
                            .any(|(a, _)| Some(a.as_str()) == parent)
                    })
                })
                .or_else(|| (!self.from.is_empty()).then_some(0))?;
            let kind = if is("leftJoin") { "LEFT" } else { "INNER" };
            let mut text = format!("{kind} JOIN {join} {alias}");
            if let Some(index_by) = index_by {
                text.push_str(" INDEX BY ");
                text.push_str(&index_by);
            }
            let part = &mut self.from[root];
            part.joins.push(text);
            part.join_aliases.push((alias, join));
        } else if is("indexBy") {
            let alias = required(0)?;
            let index_by = required(1)?;
            self.from.iter_mut().find(|f| f.alias == alias)?.index_by = Some(index_by);
        } else if is("delete") || is("update") {
            self.kind = if is("delete") {
                StatementKind::Delete
            } else {
                StatementKind::Update
            };
        } else if is("add") {
            return self.add(&required(0)?, arg(1)?, arg(2));
        } else {
            return None;
        }
        Some(())
    }

    /// Apply `add($part, $dqlPart, $append)`: an expression object, or the
    /// text of a select expression, for the DQL part `part`.
    fn add(
        &mut self,
        part: &str,
        dql_part: &BuilderArg,
        append: Option<&BuilderArg>,
    ) -> Option<()> {
        if RESULT_NEUTRAL_PARTS
            .iter()
            .any(|name| name.eq_ignore_ascii_case(part))
        {
            return Some(());
        }
        let append = match append {
            None | Some(BuilderArg::Null) => false,
            Some(BuilderArg::Bool(append)) => *append,
            Some(_) => return None,
        };
        if part == "select" {
            let selects = match dql_part {
                BuilderArg::Strings(strings) => strings.clone(),
                _ => {
                    let args = bind(new_of(dql_part, EXPR_SELECT)?.to_vec(), &["args"])?;
                    match args.into_iter().next().flatten() {
                        None => Vec::new(),
                        Some(BuilderArg::Strings(strings)) => strings,
                        Some(_) => return None,
                    }
                }
            };
            self.kind = StatementKind::Select;
            if !append {
                self.select.clear();
            }
            self.select.extend(selects);
        } else if part == "from" {
            let args = bind(
                new_of(dql_part, EXPR_FROM)?.to_vec(),
                &["from", "alias", "indexBy"],
            )?;
            let arg = |i: usize| args.get(i).and_then(Option::as_ref);
            let from = FromPart {
                entity: arg(0)?.single_string()?,
                alias: arg(1)?.single_string()?,
                index_by: BuilderArg::optional_string(arg(2))?,
                ..FromPart::default()
            };
            if !append {
                // The joins are kept apart from the ranges they hang off,
                // so replacing the ranges under them is not followed.
                if self.from.iter().any(|f| !f.joins.is_empty()) {
                    return None;
                }
                self.from.clear();
            }
            self.from.push(from);
        } else {
            return None;
        }
        Some(())
    }

    /// What the variable `alias` the builder has declared stands for.
    pub(crate) fn alias_root(&self, alias: &str) -> Option<AliasRoot<'_>> {
        for from in &self.from {
            if from.alias == alias {
                return Some(AliasRoot::Entity(&from.entity));
            }
            for (joined, join) in &from.join_aliases {
                if joined == alias {
                    return Some(match join.split_once('.') {
                        Some((alias, field)) => AliasRoot::Association { alias, field },
                        None => AliasRoot::Entity(join),
                    });
                }
            }
        }
        None
    }

    /// How many variables the builder has declared.
    pub(crate) fn alias_count(&self) -> usize {
        self.from.iter().map(|f| 1 + f.join_aliases.len()).sum()
    }

    /// The DQL of the `SELECT` built so far.
    fn dql(&self) -> String {
        let mut dql = format!("SELECT {} FROM ", self.select.join(", "));
        for (i, from) in self.from.iter().enumerate() {
            if i > 0 {
                dql.push_str(", ");
            }
            dql.push_str(&from.entity);
            dql.push(' ');
            dql.push_str(&from.alias);
            if let Some(index_by) = &from.index_by {
                dql.push_str(" INDEX BY ");
                dql.push_str(index_by);
            }
            for join in &from.joins {
                dql.push(' ');
                dql.push_str(join);
            }
        }
        dql
    }
}

/// The state of the builder `createQueryBuilder()` returns on `owner`,
/// `generic_args` the type arguments the receiver carries, given the call's
/// arguments: an empty builder from an entity manager, or one selecting the
/// entity from a repository.
pub(crate) fn root_state(
    owner: &ClassInfo,
    generic_args: &[PhpType],
    args: Vec<CallArg>,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<QueryBuilderState> {
    if crate::class_lookup::is_subtype_of(owner, ENTITY_MANAGER, class_loader) {
        return args.is_empty().then(QueryBuilderState::default);
    }
    let entity = crate::doctrine::repository_entity_type(owner, generic_args, class_loader)?;
    let TypeKind::Named(entity) = entity.kind() else {
        return None;
    };
    QueryBuilderState::for_repository(entity, args)
}

#[cfg(test)]
mod tests {
    use super::super::QUERY_BUILDER;
    use super::super::tests::Model;
    use super::*;
    use crate::atom::atom;

    #[test]
    fn builder_replay() {
        let mut state = QueryBuilderState::default();
        let s = |v: &str| Some(BuilderArg::Strings(vec![v.to_string()]));
        state
            .apply(
                "select",
                &[Some(BuilderArg::Strings(vec![
                    "u.id".into(),
                    "a.city".into(),
                ]))],
            )
            .unwrap();
        state.apply("from", &[s("App\\User"), s("u")]).unwrap();
        state.apply("leftJoin", &[s("u.address"), s("a")]).unwrap();
        state
            .apply("andWhere", &[Some(BuilderArg::Unknown)])
            .unwrap();
        state.apply("indexBy", &[s("u"), s("u.email")]).unwrap();
        assert_eq!(
            builder_query_type(&state, &Model).to_string(),
            "Doctrine\\ORM\\Query<null, array{id: int, city: string|null}>"
        );
        assert!(
            state
                .apply("from", &[Some(BuilderArg::Unknown), s("x")])
                .is_none()
        );
        assert!(state.apply("expr", &[]).is_none());
    }

    #[test]
    fn builder_add_replay() {
        let s = |v: &str| Some(BuilderArg::Strings(vec![v.to_string()]));
        let arg = |v: &str| CallArg {
            name: None,
            spread: false,
            value: BuilderArg::Strings(vec![v.to_string()]),
        };
        let mut state = QueryBuilderState::default();
        state.apply("select", &[s("u.email")]).unwrap();
        let from = BuilderArg::New {
            class: format!("\\{EXPR_FROM}"),
            args: vec![arg("App\\User"), arg("u")],
        };
        state
            .apply(
                "add",
                &[s("from"), Some(from), Some(BuilderArg::Bool(true))],
            )
            .unwrap();
        state
            .apply("add", &[s("where"), Some(BuilderArg::Unknown), None])
            .unwrap();
        assert_eq!(
            builder_query_type(&state, &Model).to_string(),
            "Doctrine\\ORM\\Query<null, array{email: string}>"
        );
        state.apply("add", &[s("select"), s("u"), None]).unwrap();
        assert_eq!(
            builder_query_type(&state, &Model).to_string(),
            "Doctrine\\ORM\\Query<null, App\\User>"
        );
        assert!(
            state
                .apply("add", &[s("join"), Some(BuilderArg::Unknown), None])
                .is_none()
        );
        assert!(
            state
                .apply("add", &[s("select"), s("u"), Some(BuilderArg::Unknown)])
                .is_none()
        );
    }

    #[test]
    fn builders_of_different_dql_are_different_values() {
        let class = PhpType::named(atom(QUERY_BUILDER));
        let s = |v: &str| Some(BuilderArg::Strings(vec![v.to_string()]));
        let mut first = QueryBuilderState::default();
        first.apply("select", &[s("u")]).unwrap();
        let mut second = first.clone();
        second.apply("from", &[s("App\\User"), s("u")]).unwrap();
        let a = PhpType::dql_builder(class.clone(), first.clone());
        let b = PhpType::dql_builder(class.clone(), second);

        assert_eq!(a.to_string(), QUERY_BUILDER);
        assert_eq!(a, PhpType::dql_builder(class.clone(), first));
        assert_eq!(
            PhpType::union(vec![a.clone(), b.clone()])
                .union_members()
                .len(),
            2
        );
        assert!(a.is_subset_of(&class));
        assert!(!class.is_subset_of(&a));
        assert!(!a.is_subset_of(&b));
    }
}
