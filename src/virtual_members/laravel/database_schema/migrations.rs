use mago_allocator::LocalArena;
use mago_database::file::FileId;
use mago_span::HasSpan;
use mago_syntax::walker::Walker;

use super::*;

pub(super) fn apply_migration_file(index: &mut SchemaIndex, content: &str) {
    let arena = LocalArena::new();
    let file_id = FileId::new(b"migration.php");
    let program = mago_syntax::parser::parse_file_content(&arena, file_id, content.as_bytes());
    for stmt in program.statements.iter() {
        apply_migration_stmt(index, stmt, content, None);
    }
}

fn apply_migration_stmt(
    index: &mut SchemaIndex,
    stmt: &Statement<'_>,
    content: &str,
    inherited_connection: Option<&str>,
) {
    match stmt {
        Statement::Namespace(ns) => {
            for stmt in ns.statements().iter() {
                apply_migration_stmt(index, stmt, content, inherited_connection);
            }
        }
        Statement::Class(class) => {
            apply_migration_class(index, class, content, inherited_connection)
        }
        Statement::Return(ret) => {
            if let Some(Expression::AnonymousClass(class)) = ret.value {
                apply_anonymous_migration_class(index, class, content, inherited_connection);
            }
        }
        _ => {}
    }
}

fn apply_migration_class(
    index: &mut SchemaIndex,
    class: &class_like::Class<'_>,
    content: &str,
    inherited_connection: Option<&str>,
) {
    let connection = migration_class_connection(class, content)
        .or_else(|| inherited_connection.map(str::to_string))
        .or_else(|| index.default_connection.clone())
        .unwrap_or_else(|| UNNAMED_CONNECTION.to_string());
    apply_migration_members(index, class.members.iter(), content, &connection);
}

fn apply_anonymous_migration_class(
    index: &mut SchemaIndex,
    class: &AnonymousClass<'_>,
    content: &str,
    inherited_connection: Option<&str>,
) {
    let connection = migration_anonymous_class_connection(class, content)
        .or_else(|| inherited_connection.map(str::to_string))
        .or_else(|| index.default_connection.clone())
        .unwrap_or_else(|| UNNAMED_CONNECTION.to_string());
    apply_migration_members(index, class.members.iter(), content, &connection);
}

fn apply_migration_members<'a>(
    index: &mut SchemaIndex,
    members: impl Iterator<Item = &'a ClassLikeMember<'a>>,
    content: &str,
    connection: &str,
) {
    let members: Vec<_> = members.collect();
    let helpers = constant_string_methods(&members, content);
    for member in members {
        let ClassLikeMember::Method(method) = member else {
            continue;
        };
        let method_name = crate::atom::bytes_to_str(method.name.value);
        if method_name.eq_ignore_ascii_case("down") {
            continue;
        }
        if let MethodBody::Concrete(body) = &method.body {
            let mut context = MigrationContext {
                index,
                content,
                connection,
                helpers: &helpers,
                bindings: Vec::new(),
            };
            for stmt in body.statements.iter() {
                MigrationCalls.walk_statement(stmt, &mut context);
            }
        }
    }
}

fn migration_anonymous_class_connection(
    class: &AnonymousClass<'_>,
    content: &str,
) -> Option<String> {
    for member in class.members.iter() {
        if let Some(connection) = migration_connection_property(member, content) {
            return Some(connection);
        }
    }
    None
}

fn migration_class_connection(class: &class_like::Class<'_>, content: &str) -> Option<String> {
    for member in class.members.iter() {
        if let Some(connection) = migration_connection_property(member, content) {
            return Some(connection);
        }
    }
    None
}

fn migration_connection_property(member: &ClassLikeMember<'_>, content: &str) -> Option<String> {
    let ClassLikeMember::Property(Property::Plain(prop)) = member else {
        return None;
    };
    for item in prop.items.iter() {
        let PropertyItem::Concrete(concrete) = item else {
            continue;
        };
        if crate::atom::bytes_to_str(concrete.variable.name).trim_start_matches('$') != "connection"
        {
            continue;
        }
        if let Some(value) = string_literal_value(concrete.value, content) {
            return Some(value);
        }
    }
    None
}

/// Applies every schema change a migration method makes, wherever the call
/// sits: a branch, a loop body, a `try` block, or a closure handed to
/// another call such as `DB::transaction()`.
struct MigrationCalls;

struct MigrationContext<'a> {
    index: &'a mut SchemaIndex,
    content: &'a str,
    connection: &'a str,
    helpers: &'a HashMap<String, String>,
    /// The string each enclosing `foreach` over a literal list currently
    /// binds to its value variable (name with `$`, value), innermost last.
    bindings: Vec<(String, String)>,
}

impl<'ast, 'arena: 'ast, 'a> Walker<'ast, 'arena, MigrationContext<'a>> for MigrationCalls {
    crate::ast_walk::iterative_binary_walk!(MigrationContext<'a>);

    fn walk_call(&self, call: &'ast Call<'arena>, context: &mut MigrationContext<'a>) {
        if !apply_migration_call(
            context.index,
            call,
            context.content,
            context.connection,
            context.helpers,
            &context.bindings,
        ) {
            mago_syntax::walker::walk_call(self, call, context);
        }
    }

    /// Unroll a loop over a literal list of strings, so a schema call that
    /// names its table through the loop variable changes each listed table.
    fn walk_foreach(&self, foreach: &'ast Foreach<'arena>, context: &mut MigrationContext<'a>) {
        if let Expression::Variable(Variable::Direct(variable)) = foreach.target.value()
            && let Some(values) = literal_string_list(foreach.expression, context.content)
        {
            let name = crate::atom::bytes_to_str(variable.name);
            for value in values {
                context.bindings.push((name.to_string(), value));
                for stmt in foreach.body.statements() {
                    self.walk_statement(stmt, context);
                }
                context.bindings.pop();
            }
            return;
        }
        mago_syntax::walker::walk_foreach(self, foreach, context);
    }
}

/// The values of an array literal whose every element is a string literal.
fn literal_string_list(expr: &Expression<'_>, content: &str) -> Option<Vec<String>> {
    let elements = match expr {
        Expression::Array(array) => &array.elements,
        Expression::LegacyArray(array) => &array.elements,
        _ => return None,
    };
    elements
        .iter()
        .map(|element| match element {
            ArrayElement::Value(element) => string_literal_value(element.value, content),
            ArrayElement::KeyValue(element) => string_literal_value(element.value, content),
            _ => None,
        })
        .collect()
}

/// A table name argument: a string literal, or a variable an enclosing
/// literal `foreach` binds.
fn table_name_value(
    expr: &Expression<'_>,
    content: &str,
    bindings: &[(String, String)],
) -> Option<String> {
    if let Expression::Variable(Variable::Direct(variable)) = expr {
        let name = crate::atom::bytes_to_str(variable.name);
        return bindings
            .iter()
            .rev()
            .find(|(bound, _)| bound == name)
            .map(|(_, value)| value.clone());
    }
    string_literal_value(expr, content)
}

/// Apply `call` when it is a `Schema` or raw-SQL `DB` call, returning
/// whether it was one.
fn apply_migration_call(
    index: &mut SchemaIndex,
    call: &Call<'_>,
    content: &str,
    connection: &str,
    helpers: &HashMap<String, String>,
    bindings: &[(String, String)],
) -> bool {
    match call {
        Call::StaticMethod(call) => {
            if let Some((method, args, call_connection)) =
                schema_static_call(call, content, connection)
            {
                apply_schema_call(index, &call_connection, method, args, content, bindings);
                return true;
            }
            if is_facade(call.class, "DB") && is_raw_sql_method(&call.method) {
                apply_raw_sql(index, connection, &call.argument_list, content, helpers);
                return true;
            }
        }
        Call::Method(call) => {
            if let Some((method, args, call_connection)) =
                schema_method_call(call, content, connection)
            {
                apply_schema_call(index, &call_connection, method, args, content, bindings);
                return true;
            }
            if is_raw_sql_method(&call.method)
                && let Some(call_connection) =
                    db_connection_receiver(call.object, content, connection)
            {
                apply_raw_sql(
                    index,
                    &call_connection,
                    &call.argument_list,
                    content,
                    helpers,
                );
                return true;
            }
        }
        _ => {}
    }
    false
}

/// Whether `method` hands its first argument to the database as SQL.
fn is_raw_sql_method(method: &ClassLikeMemberSelector<'_>) -> bool {
    let ClassLikeMemberSelector::Identifier(method) = method else {
        return false;
    };
    matches!(
        crate::atom::bytes_to_str(method.value),
        "statement" | "unprepared"
    )
}

/// The connection a `DB::connection(...)` receiver names.
fn db_connection_receiver(
    object: &Expression<'_>,
    content: &str,
    fallback_connection: &str,
) -> Option<String> {
    let Expression::Call(Call::StaticMethod(call)) = object else {
        return None;
    };
    let ClassLikeMemberSelector::Identifier(method) = &call.method else {
        return None;
    };
    if !is_facade(call.class, "DB") || crate::atom::bytes_to_str(method.value) != "connection" {
        return None;
    }
    Some(
        call.argument_list
            .arguments
            .iter()
            .next()
            .and_then(|arg| string_literal_value(arg.value(), content))
            .unwrap_or_else(|| fallback_connection.to_string()),
    )
}

/// Mark the tables raw SQL changes as incomplete, or the whole index as
/// uncertain when the SQL could change a table the reader cannot name.
fn apply_raw_sql(
    index: &mut SchemaIndex,
    connection: &str,
    args: &ArgumentList<'_>,
    content: &str,
    helpers: &HashMap<String, String>,
) {
    let Some(arg) = args.arguments.iter().next() else {
        return;
    };
    let expr = arg.value();
    let offset = expr.span().start.offset;
    let (sql, literal) = match constant_string(expr, content, Some(helpers)) {
        Some(sql) => (std::borrow::Cow::Owned(sql), true),
        None => match node_text(expr, content) {
            Some(text) => (std::borrow::Cow::Borrowed(text), false),
            None => {
                index.uncertain = true;
                return;
            }
        },
    };
    let Some(changes) = raw_sql_table_changes(&sql) else {
        index.uncertain = true;
        return;
    };
    // An expression the reader cannot evaluate (a variable, interpolation,
    // concatenation) may produce any statement unless the source shows which
    // one it starts.  A visible ALTER, RENAME or CREATE TABLE was read above.
    if changes.is_empty() && !literal && !starts_with_visible_sql(&sql) {
        index.uncertain = true;
        return;
    }
    for (verb, table) in changes {
        if verb == RawTableChange::Create {
            // A raw CREATE TABLE only matters when it replaces a table the
            // index already describes.
            if index.table(connection, &table).is_none() {
                continue;
            }
        }
        index.record_table_migration(connection, &table, offset);
        index.get_or_create_table(connection, &table).incomplete = true;
    }
}

/// The methods among `members` whose body is a single `return` of a
/// constant string, keyed by lowercased name, with that string.  A
/// migration often keeps long raw SQL in such a helper.
fn constant_string_methods(
    members: &[&ClassLikeMember<'_>],
    content: &str,
) -> HashMap<String, String> {
    let mut helpers = HashMap::new();
    for member in members {
        let ClassLikeMember::Method(method) = member else {
            continue;
        };
        let MethodBody::Concrete(body) = &method.body else {
            continue;
        };
        let [Statement::Return(ret)] = body.statements.as_slice() else {
            continue;
        };
        if let Some(value) = ret
            .value
            .and_then(|value| constant_string(value, content, None))
        {
            helpers.insert(
                crate::atom::bytes_to_str(method.name.value).to_ascii_lowercase(),
                value,
            );
        }
    }
    helpers
}

/// The value of a string expression that involves no runtime data: a
/// literal, an interpolation-free double-quoted string, heredoc or nowdoc,
/// or a call to one of the class's `helpers` returning such a string.
fn constant_string(
    expr: &Expression<'_>,
    content: &str,
    helpers: Option<&HashMap<String, String>>,
) -> Option<String> {
    match expr {
        Expression::Literal(literal::Literal::String(_)) => string_literal_value(expr, content),
        Expression::CompositeString(string)
            if !matches!(string, CompositeString::ShellExecute(_)) =>
        {
            let mut value = String::new();
            for part in string.parts().iter() {
                let StringPart::Literal(part) = part else {
                    return None;
                };
                value.push_str(node_text(part, content)?);
            }
            Some(value)
        }
        Expression::Call(Call::Method(call)) => {
            let Expression::Variable(Variable::Direct(var)) = call.object else {
                return None;
            };
            if var.name != b"$this" {
                return None;
            }
            let ClassLikeMemberSelector::Identifier(method) = &call.method else {
                return None;
            };
            helpers?
                .get(&crate::atom::bytes_to_str(method.value).to_ascii_lowercase())
                .cloned()
        }
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RawTableChange {
    Alter,
    Create,
}

/// The tables raw SQL alters, renames, or creates, or `None` when one of
/// those statements names its table in a way the reader cannot follow.
fn raw_sql_table_changes(sql: &str) -> Option<Vec<(RawTableChange, String)>> {
    let mut changes = Vec::new();
    let mut at = 0;
    while let Some((word, end)) = next_sql_word(sql, at) {
        at = end;
        let change = if word.eq_ignore_ascii_case("alter") || word.eq_ignore_ascii_case("rename") {
            RawTableChange::Alter
        } else if word.eq_ignore_ascii_case("create") {
            RawTableChange::Create
        } else {
            continue;
        };
        let mut cursor = end;
        // `CREATE TEMPORARY TABLE`, `CREATE OR REPLACE TABLE`, ...
        let mut next = next_sql_word(sql, cursor);
        while let Some((modifier, modifier_end)) = next
            && change == RawTableChange::Create
            && [
                "temporary",
                "temp",
                "or",
                "replace",
                "unlogged",
                "global",
                "local",
            ]
            .iter()
            .any(|m| modifier.eq_ignore_ascii_case(m))
        {
            cursor = modifier_end;
            next = next_sql_word(sql, cursor);
        }
        let Some((table_word, table_end)) = next else {
            continue;
        };
        if !table_word.eq_ignore_ascii_case("table")
            || !sql[cursor..table_end - table_word.len()].trim().is_empty()
        {
            continue;
        }
        cursor = table_end;
        while let Some((modifier, modifier_end)) = next_sql_word(sql, cursor)
            && sql[cursor..modifier_end - modifier.len()].trim().is_empty()
            && ["if", "not", "exists", "only"]
                .iter()
                .any(|m| modifier.eq_ignore_ascii_case(m))
        {
            cursor = modifier_end;
        }
        let (name, name_end) = sql_table_name(sql, cursor)?;
        at = name_end;
        changes.push((change, name));
    }
    Some(changes)
}

/// The next run of SQL word characters at or after `at`, with its end.
fn next_sql_word(sql: &str, at: usize) -> Option<(&str, usize)> {
    let bytes = sql.as_bytes();
    let start = at + bytes.get(at..)?.iter().position(|b| is_sql_word_byte(*b))?;
    let len = bytes[start..]
        .iter()
        .position(|b| !is_sql_word_byte(*b))
        .unwrap_or(bytes.len() - start);
    Some((&sql[start..start + len], start + len))
}

fn is_sql_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// The table name at `at` (after whitespace), unqualified, with its end.
/// `None` when no plain or quoted identifier starts there.
fn sql_table_name(sql: &str, at: usize) -> Option<(String, usize)> {
    let mut cursor = at + (sql.len() - at - sql[at..].trim_start().len());
    let mut name;
    loop {
        let rest = &sql[cursor..];
        let close = match rest.as_bytes().first()? {
            b'"' => '"',
            b'`' => '`',
            b'[' => ']',
            _ => '\0',
        };
        if close == '\0' {
            let len = rest
                .bytes()
                .position(|b| !is_sql_word_byte(b))
                .unwrap_or(rest.len());
            if len == 0 {
                return None;
            }
            name = rest[..len].to_string();
            cursor += len;
        } else {
            let end = rest[1..].find(close)? + 1;
            name = rest[1..end].to_string();
            if name.is_empty() {
                return None;
            }
            cursor += end + 1;
        }
        if sql.as_bytes().get(cursor) != Some(&b'.') {
            return Some((name, cursor));
        }
        cursor += 1;
    }
}

/// Whether the SQL an unevaluated expression produces visibly starts with
/// a keyword, so the statement it runs is the one the source shows.
fn starts_with_visible_sql(text: &str) -> bool {
    let body = match text.strip_prefix("<<<") {
        Some(heredoc) => heredoc.split_once('\n').map_or("", |(_, body)| body),
        None => text.strip_prefix(['"', '\'']).unwrap_or(""),
    };
    body.trim_start()
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic())
}

fn schema_static_call<'a>(
    call: &'a call::StaticMethodCall<'a>,
    _content: &str,
    connection: &str,
) -> Option<(&'a str, &'a ArgumentList<'a>, String)> {
    if !is_schema_class(call.class) {
        return None;
    }
    let ClassLikeMemberSelector::Identifier(method) = &call.method else {
        return None;
    };
    let method = crate::atom::bytes_to_str(method.value);
    if matches!(method, "connection" | "setConnection") {
        return None;
    }
    Some((method, &call.argument_list, connection.to_string()))
}

fn schema_method_call<'a>(
    call: &'a call::MethodCall<'a>,
    content: &str,
    fallback_connection: &str,
) -> Option<(&'a str, &'a ArgumentList<'a>, String)> {
    let ClassLikeMemberSelector::Identifier(method) = &call.method else {
        return None;
    };
    let Expression::Call(Call::StaticMethod(static_call)) = call.object else {
        return None;
    };
    if !is_schema_class(static_call.class) {
        return None;
    }
    let ClassLikeMemberSelector::Identifier(connection_method) = &static_call.method else {
        return None;
    };
    let connection_method = crate::atom::bytes_to_str(connection_method.value);
    if !matches!(connection_method, "connection" | "setConnection") {
        return None;
    }
    let connection = static_call
        .argument_list
        .arguments
        .iter()
        .next()
        .and_then(|arg| string_literal_value(arg.value(), content))
        .unwrap_or_else(|| fallback_connection.to_string());
    Some((
        crate::atom::bytes_to_str(method.value),
        &call.argument_list,
        connection,
    ))
}

fn is_schema_class(expr: &Expression<'_>) -> bool {
    is_facade(expr, "Schema")
}

/// Whether `expr` names the Laravel facade `short`, imported or qualified.
fn is_facade(expr: &Expression<'_>, short: &str) -> bool {
    let Expression::Identifier(identifier) = expr else {
        return false;
    };
    let name = crate::atom::bytes_to_str(identifier.value()).trim_start_matches('\\');
    name == short
        || name
            .strip_prefix("Illuminate\\Support\\Facades\\")
            .is_some_and(|rest| rest == short)
}

fn apply_schema_call(
    index: &mut SchemaIndex,
    connection: &str,
    method: &str,
    args: &ArgumentList<'_>,
    content: &str,
    bindings: &[(String, String)],
) {
    let table_arg = |arg: &Argument<'_>| table_name_value(arg.value(), content, bindings);
    match method {
        "create" | "table" => {
            let Some((table_name, offset)) = args.arguments.iter().next().and_then(|arg| {
                let name = table_arg(arg)?;
                Some((name, arg.value().span().start.offset))
            }) else {
                index.uncertain = true;
                return;
            };
            index.record_table_migration(connection, &table_name, offset);
            if method == "create" {
                index.insert_table(SchemaTable::new(
                    connection.to_string(),
                    table_name.clone(),
                    Vec::new(),
                ));
            }
            for arg in args.arguments.iter().skip(1) {
                if let Expression::Closure(closure) = arg.value() {
                    process_blueprint_closure(index, connection, &table_name, closure, content);
                    return;
                }
            }
            index
                .get_or_create_table(connection, &table_name)
                .incomplete = true;
        }
        "drop" | "dropIfExists" => {
            if let Some(table_name) = args.arguments.iter().next().and_then(table_arg) {
                index.drop_table(connection, &table_name);
            }
        }
        "rename" => {
            let mut names = args.arguments.iter().map(table_arg);
            if let (Some(Some(old_name)), Some(Some(new_name))) = (names.next(), names.next()) {
                index.rename_table(connection, &old_name, &new_name);
            } else {
                index.uncertain = true;
            }
        }
        _ => {}
    }
}

fn process_blueprint_closure(
    index: &mut SchemaIndex,
    connection: &str,
    table_name: &str,
    closure: &function_like::closure::Closure<'_>,
    content: &str,
) {
    for stmt in closure.body.statements.iter() {
        process_blueprint_stmt(index, connection, table_name, stmt, content);
    }
}

fn process_blueprint_stmt(
    index: &mut SchemaIndex,
    connection: &str,
    table_name: &str,
    stmt: &Statement<'_>,
    content: &str,
) {
    match stmt {
        Statement::Expression(expr) => {
            if let Expression::Call(Call::Method(call)) = expr.expression {
                process_blueprint_call(index, connection, table_name, call, content);
            } else {
                index.get_or_create_table(connection, table_name).incomplete = true;
            }
        }
        Statement::If(if_stmt) => {
            crate::parser::for_each_if_branch(if_stmt, |statements| {
                for stmt in statements {
                    process_blueprint_stmt(index, connection, table_name, stmt, content);
                }
            });
        }
        _ => index.get_or_create_table(connection, table_name).incomplete = true,
    }
}

fn process_blueprint_call(
    index: &mut SchemaIndex,
    connection: &str,
    table_name: &str,
    call: &call::MethodCall<'_>,
    content: &str,
) {
    let root = root_method_call(call);
    let ClassLikeMemberSelector::Identifier(method) = &root.method else {
        index.get_or_create_table(connection, table_name).incomplete = true;
        return;
    };
    let method = crate::atom::bytes_to_str(method.value);
    let chain = node_text(call, content).unwrap_or_default();
    let args = node_text(&root.argument_list, content).unwrap_or_default();
    if method == "after" {
        for arg in root.argument_list.arguments.iter() {
            if let Expression::Closure(closure) = arg.value() {
                process_blueprint_closure(index, connection, table_name, closure, content);
            }
        }
        return;
    }
    if let Some(closure_text) = index.blueprint_macros.get(method).cloned() {
        expand_blueprint_macro(index, connection, table_name, &closure_text);
        return;
    }
    if !blueprint_columns_known(method, &root.argument_list) {
        index.get_or_create_table(connection, table_name).incomplete = true;
    }
    apply_blueprint_statement(index, connection, table_name, method, args, chain);
}

/// Whether the migration reader accounts for every column name this call can introduce.
fn blueprint_columns_known(method: &str, args: &ArgumentList<'_>) -> bool {
    let literal = |index| {
        args.arguments.iter().nth(index).is_some_and(|arg| {
            matches!(
                arg.value(),
                Expression::Literal(literal::Literal::String(_))
            )
        })
    };
    match method {
        "renameColumn" | "addColumn" => literal(0) && literal(1),
        "timestamps"
        | "timestampsTz"
        | "nullableTimestamps"
        | "nullableTimestampsTz"
        | "rememberToken"
        | "index"
        | "unique"
        | "primary"
        | "foreign"
        | "comment"
        | "fullText"
        | "spatialIndex" => true,
        "softDeletes" | "softDeletesTz" | "softDeletesDatetime" => {
            args.arguments.is_empty() || literal(0)
        }
        // The column name depends on the related model's conventions.
        "foreignIdFor" => false,
        _ if method.starts_with("drop") => true,
        _ => {
            migration_database_type(method).is_some()
                && (literal(0)
                    || args.arguments.is_empty() && default_column_name(method).is_some())
        }
    }
}

fn expand_blueprint_macro(
    index: &mut SchemaIndex,
    connection: &str,
    table_name: &str,
    closure_text: &str,
) {
    let synthetic = format!("<?php $__fn = {closure_text};");
    let arena = LocalArena::new();
    let file_id = FileId::new(b"macro.php");
    let program = mago_syntax::parser::parse_file_content(&arena, file_id, synthetic.as_bytes());

    for stmt in program.statements.iter() {
        if let Statement::Expression(expr) = stmt {
            let assign_rhs = match expr.expression {
                Expression::Assignment(op) => Some(op.rhs),
                _ => None,
            };
            if let Some(Expression::Closure(closure)) = assign_rhs {
                let saved = std::mem::take(&mut index.blueprint_macros);
                for body_stmt in closure.body.statements.iter() {
                    process_blueprint_stmt(index, connection, table_name, body_stmt, &synthetic);
                }
                index.blueprint_macros = saved;
                return;
            }
        }
    }
}

fn root_method_call<'a>(call: &'a call::MethodCall<'a>) -> &'a call::MethodCall<'a> {
    let mut root = call;
    while let Expression::Call(Call::Method(parent)) = root.object {
        root = parent;
    }
    root
}

fn string_literal_value(expr: &Expression<'_>, content: &str) -> Option<String> {
    let Expression::Literal(literal::Literal::String(s)) = expr else {
        return None;
    };
    if let Some(value) = s.value {
        return crate::atom::literal_bytes_to_str(value).map(str::to_string);
    }
    let start = s.span.start.offset as usize + 1;
    let end = s.span.end.offset as usize - 1;
    if start <= end && end <= content.len() {
        Some(content[start..end].to_string())
    } else {
        None
    }
}

fn node_text<'a>(node: &impl HasSpan, content: &'a str) -> Option<&'a str> {
    let span = node.span();
    let start = span.start.offset as usize;
    let end = span.end.offset as usize;
    content.get(start..end)
}

fn apply_blueprint_statement(
    index: &mut SchemaIndex,
    connection: &str,
    table_name: &str,
    method: &str,
    args: &str,
    chain: &str,
) {
    let nullable = chain_contains_nullable(chain);
    match method {
        "dropColumn" | "removeColumn" => {
            let table = index.get_or_create_table(connection, table_name);
            for column in string_args(args) {
                table.drop_column(&column);
            }
        }
        "renameColumn" => {
            let strings = string_args(args);
            if strings.len() >= 2 {
                let table = index.get_or_create_table(connection, table_name);
                table.rename_column(&strings[0], &strings[1]);
            }
        }
        "rename" => {
            if let Some(new_name) = first_string_arg(args) {
                index.rename_table(connection, table_name, &new_name);
            }
        }
        "timestamps" | "timestampsTz" | "nullableTimestamps" | "nullableTimestampsTz" => {
            let table = index.get_or_create_table(connection, table_name);
            table.set_column(migration_column("created_at", "TIMESTAMP", true));
            table.set_column(migration_column("updated_at", "TIMESTAMP", true));
        }
        "dropTimestamps" | "dropTimestampsTz" => {
            let table = index.get_or_create_table(connection, table_name);
            table.drop_column("created_at");
            table.drop_column("updated_at");
        }
        "softDeletes" | "softDeletesTz" | "softDeletesDatetime" => {
            let column = first_string_arg(args).unwrap_or_else(|| "deleted_at".to_string());
            let table = index.get_or_create_table(connection, table_name);
            table.set_column(migration_column(&column, "TIMESTAMP", true));
        }
        "dropSoftDeletes" | "dropSoftDeletesTz" => {
            let column = first_string_arg(args).unwrap_or_else(|| "deleted_at".to_string());
            let table = index.get_or_create_table(connection, table_name);
            table.drop_column(&column);
        }
        "rememberToken" => {
            let table = index.get_or_create_table(connection, table_name);
            // `rememberToken()` is `string('remember_token', 100)->nullable()`.
            table.set_column(migration_column_with_chain(
                "remember_token",
                "VARCHAR",
                true,
                chain,
            ))
        }
        "dropRememberToken" => {
            let table = index.get_or_create_table(connection, table_name);
            table.drop_column("remember_token")
        }
        "morphs" | "nullableMorphs" => {
            if let Some(prefix) = first_string_arg(args) {
                let nullable = nullable || method == "nullableMorphs";
                let table = index.get_or_create_table(connection, table_name);
                table.set_column(migration_column(
                    &format!("{prefix}_type"),
                    "VARCHAR",
                    nullable,
                ));
                table.set_column(migration_column(
                    &format!("{prefix}_id"),
                    "BIGINT",
                    nullable,
                ));
            }
        }
        "uuidMorphs"
        | "nullableUuidMorphs"
        | "numericMorphs"
        | "nullableNumericMorphs"
        | "ulidMorphs"
        | "nullableUlidMorphs" => {
            if let Some(prefix) = first_string_arg(args) {
                let nullable = nullable || method.starts_with("nullable");
                let id_type = match method {
                    "uuidMorphs" | "nullableUuidMorphs" => "UUID",
                    "numericMorphs" | "nullableNumericMorphs" => "BIGINT",
                    _ => "CHAR(26)",
                };
                let table = index.get_or_create_table(connection, table_name);
                table.set_column(migration_column(
                    &format!("{prefix}_type"),
                    "VARCHAR",
                    nullable,
                ));
                table.set_column(migration_column(&format!("{prefix}_id"), id_type, nullable));
            }
        }
        "dropMorphs" => {
            if let Some(prefix) = first_string_arg(args) {
                let table = index.get_or_create_table(connection, table_name);
                table.drop_column(&format!("{prefix}_type"));
                table.drop_column(&format!("{prefix}_id"));
            }
        }
        "addColumn" => {
            let strings = string_args(args);
            if strings.len() >= 2 {
                // A type the column-method table does not know is still a
                // column: `addColumn()` accepts any grammar type name.
                let database_type = migration_database_type(&strings[0]).unwrap_or("TEXT");
                let table = index.get_or_create_table(connection, table_name);
                table.set_column(migration_column_with_chain(
                    &strings[1],
                    database_type,
                    nullable,
                    chain,
                ));
            }
        }
        _ => {
            if let Some((column, database_type)) =
                migration_column_from_blueprint_method(method, args)
            {
                let table = index.get_or_create_table(connection, table_name);
                table.set_column(migration_column_with_chain(
                    &column,
                    database_type,
                    nullable,
                    chain,
                ));
            }
        }
    }
}

fn migration_column_from_blueprint_method<'a>(
    method: &'a str,
    args: &str,
) -> Option<(String, &'a str)> {
    let database_type = migration_database_type(method)?;
    let column = first_string_arg(args).or_else(|| default_column_name(method))?;
    Some((column, database_type))
}

fn default_column_name(method: &str) -> Option<String> {
    match method {
        "id" => Some("id".to_string()),
        "uuid" => Some("uuid".to_string()),
        "ulid" => Some("ulid".to_string()),
        "ipAddress" => Some("ip_address".to_string()),
        "macAddress" => Some("mac_address".to_string()),
        _ => None,
    }
}

/// The database type a Blueprint column method defines, or `None` for a method
/// that defines no column.
///
/// Every Blueprint method that takes a column name is not a column definition:
/// `index('email')`, `foreign('author_id')`, and `comment('…')` name a column or
/// the table without adding one, so only the methods that reach
/// `Blueprint::addColumn()` are listed here.
pub(super) fn migration_database_type(method: &str) -> Option<&'static str> {
    match method.to_ascii_lowercase().as_str() {
        "bigincrements" | "biginteger" | "foreignid" | "foreignidfor" | "id"
        | "unsignedbiginteger" => Some("BIGINT"),
        "increments" | "integer" | "integerincrements" | "unsignedinteger" => Some("INTEGER"),
        "mediumincrements" | "mediuminteger" | "unsignedmediuminteger" => Some("MEDIUMINT"),
        "smallincrements" | "smallinteger" | "unsignedsmallinteger" => Some("SMALLINT"),
        "tinyincrements" | "tinyinteger" | "unsignedtinyinteger" => Some("TINYINT"),
        "boolean" => Some("BOOLEAN"),
        "decimal" | "unsigneddecimal" => Some("DECIMAL"),
        "double" => Some("DOUBLE"),
        "float" => Some("FLOAT"),
        "uuid" | "foreignuuid" => Some("UUID"),
        "ulid" | "foreignulid" => Some("CHAR(26)"),
        "ipaddress" | "macaddress" => Some("VARCHAR"),
        "json" => Some("JSON"),
        "jsonb" => Some("JSONB"),
        "date" => Some("DATE"),
        "datetime" | "datetimetz" => Some("DATETIME"),
        "time" | "timetz" => Some("TIME"),
        "timestamp" | "timestamptz" | "timestampstz" | "softdeletes" | "softdeletestz" => {
            Some("TIMESTAMP")
        }
        "year" => Some("YEAR"),
        "binary" | "mediumbinary" | "largebinary" => Some("BLOB"),
        "computed" => Some("MIXED"),
        "enum" | "set" => Some("VARCHAR"),
        "morphs"
        | "nullablemorphs"
        | "uuidmorphs"
        | "nullableuuidmorphs"
        | "numericmorphs"
        | "nullablenumericmorphs"
        | "ulidmorphs"
        | "nullableulidmorphs" => Some("MIXED"),
        "string" | "char" | "tinytext" => Some("VARCHAR"),
        "text" | "mediumtext" | "longtext" => Some("TEXT"),
        "geometry" | "geography" | "tsvector" | "vector" | "rawcolumn" => Some("MIXED"),
        _ => None,
    }
}

fn migration_column(name: &str, database_type: &str, nullable: bool) -> SchemaColumn {
    migration_column_with_chain(name, database_type, nullable, "")
}

fn migration_column_with_chain(
    name: &str,
    database_type: &str,
    nullable: bool,
    chain: &str,
) -> SchemaColumn {
    let (generated_expression, generated_mode) = generated_column_from_chain(chain);
    SchemaColumn {
        name: name.to_string(),
        database_type: database_type.to_string(),
        nullable,
        default: None,
        generated_expression,
        generated_mode,
        php_type: database_type_to_php_type(database_type, nullable),
    }
}

fn generated_column_from_chain(chain: &str) -> (Option<String>, Option<String>) {
    if let Some(expression) = chain_string_arg_after_method(chain, "virtualAs") {
        return (Some(expression), Some("virtual".to_string()));
    }
    if let Some(expression) = chain_string_arg_after_method(chain, "storedAs") {
        return (Some(expression), Some("stored".to_string()));
    }
    if let Some(expression) = chain_string_arg_after_method(chain, "computed") {
        return (Some(expression), None);
    }
    (None, None)
}

fn chain_string_arg_after_method(chain: &str, method: &str) -> Option<String> {
    let needle = format!("->{method}");
    let start = find_ascii_case_insensitive(chain.as_bytes(), needle.as_bytes(), 0)?;
    let open = skip_php_whitespace(chain, start + needle.len());
    if chain.as_bytes().get(open) != Some(&b'(') {
        return None;
    }
    let close = find_matching_paren(chain, open)?;
    first_string_arg(&chain[open + 1..close])
}

fn chain_contains_nullable(chain: &str) -> bool {
    let Some(nullable) = find_ascii_case_insensitive(chain.as_bytes(), b"->nullable", 0) else {
        return false;
    };
    let after = skip_php_whitespace(chain, nullable + "->nullable".len());
    if chain.as_bytes().get(after) != Some(&b'(') {
        return true;
    }
    let Some(close) = find_matching_paren(chain, after) else {
        return true;
    };
    !chain[after + 1..close].trim().eq_ignore_ascii_case("false")
}

fn first_string_arg(args: &str) -> Option<String> {
    string_args(args).into_iter().next()
}

fn string_args(args: &str) -> Vec<String> {
    let mut values = Vec::new();
    let mut offset = 0usize;
    while offset < args.len() {
        let rest = &args[offset..];
        let Some(relative_quote) = rest.find(['\'', '"']) else {
            break;
        };
        let quote = offset + relative_quote;
        if let Some((value, consumed)) = parse_php_string(&args[quote..]) {
            values.push(value);
            offset = quote + consumed;
        } else {
            offset = quote + 1;
        }
    }
    values
}

fn parse_php_string(input: &str) -> Option<(String, usize)> {
    let quote = input.chars().next()?;
    if quote != '\'' && quote != '"' {
        return None;
    }
    let mut value = String::new();
    let mut escaped = false;
    for (index, ch) in input[quote.len_utf8()..].char_indices() {
        let consumed = quote.len_utf8() + index + ch.len_utf8();
        if escaped {
            value.push(ch);
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
            continue;
        }
        if ch == quote {
            return Some((value, consumed));
        }
        value.push(ch);
    }
    None
}

fn skip_php_whitespace(input: &str, mut offset: usize) -> usize {
    while let Some(ch) = input[offset..].chars().next() {
        if !ch.is_whitespace() {
            break;
        }
        offset += ch.len_utf8();
        if offset >= input.len() {
            break;
        }
    }
    offset
}
