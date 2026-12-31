//! Shared resolution helpers for type narrowing: subject-key
//! extraction and resolving class-name lists into `ClassInfo` unions.

use std::sync::Arc;

use crate::atom::{bytes_to_str, literal_bytes_to_str};
use crate::php_type::PhpType;
use crate::types::ClassInfo;

use mago_syntax::cst::*;

use crate::type_engine::resolver::VarResolutionCtx;

/// Resolve the classes an `instanceof`-style check names.
///
/// The same as [`type_hint_to_classes_typed`] except for one case it has
/// no way to answer: a trait.  No value is ever an instance of a trait,
/// so a check that resolves to one is really a check against the classes
/// that use it — which is what `instanceof self` inside a trait method
/// means, `self` there being the host class rather than the trait.
/// Narrowing to the trait instead loses every member the hosts declare
/// themselves, since a trait need not declare what its methods use.
///
/// `ty` is always resolved already: a class a check names as written is
/// resolved by [`WrittenNames::class_type`] where it is extracted, and the rest
/// (an `@phpstan-assert` type, an `in_array` haystack's classes, the
/// target of `$x instanceof $cls`) arrive resolved.
///
/// An interface is resolved without the class its
/// `@phpstan-require-extends` names.  The list returned here holds
/// alternatives, and the required class is not one: `instanceof Tagged`
/// passes for a `Tagged`, which is also a `Base`, but not for every `Base`.
///
/// [`type_hint_to_classes_typed`]: super::super::resolution::type_hint_to_classes_typed
/// [`WrittenNames::class_type`]: crate::type_engine::resolver::WrittenNames::class_type
pub(in crate::type_engine) fn resolve_narrowing_target(
    ty: &PhpType,
    ctx: &VarResolutionCtx<'_>,
) -> Vec<Arc<ClassInfo>> {
    let resolve = |ty: &PhpType| {
        super::super::resolution::type_hint_to_classes_typed(
            ty,
            &ctx.current_class.fqn(),
            ctx.file.all_classes,
            ctx.file.class_loader,
        )
    };
    let mut resolved = resolve(ty);
    // An interface carrying the tag resolves to itself followed by the
    // classes it requires, so only a list of more than one can hold them.
    if resolved.len() > 1
        && resolved
            .iter()
            .any(|c| c.kind == crate::types::ClassLikeKind::Interface)
    {
        resolved = Vec::with_capacity(resolved.len());
        for member in ty.union_members() {
            let mut classes = resolve(member);
            if !matches!(member.kind(), crate::php_type::TypeKind::Intersection(_))
                && let Some(first) = classes.first()
                && first.kind == crate::types::ClassLikeKind::Interface
                && classes.len() > 1
            {
                let required = crate::type_engine::trait_context::trait_required_classes(
                    first,
                    ctx.file.all_classes,
                    ctx.file.class_loader,
                );
                let first_fqn = first.fqn();
                classes.retain(|c| {
                    c.fqn() == first_fqn || !required.iter().any(|r| r.fqn() == c.fqn())
                });
            }
            ClassInfo::extend_unique_arc(&mut resolved, classes);
        }
    }
    let mut out: Vec<Arc<ClassInfo>> = Vec::with_capacity(resolved.len());
    for cls in resolved {
        let hosts = crate::type_engine::trait_context::trait_host_classes(
            &cls,
            ctx.file.all_classes,
            ctx.file.class_loader,
            ctx.file.backend,
        );
        match hosts.is_empty() {
            // Either not a trait, or one whose hosts we cannot enumerate;
            // the trait itself is still the best answer available.
            true => ClassInfo::push_unique_arc(&mut out, cls),
            false => ClassInfo::extend_unique_arc(&mut out, hosts),
        }
    }
    out
}

/// Resolve a list of `PhpType` values into a deduplicated class list.
///
/// This is a shared helper for the compound instanceof/assert narrowing
/// patterns that produce a union of classes from multiple branches.
pub(crate) fn resolve_class_names_to_union(
    classes: &[PhpType],
    ctx: &VarResolutionCtx<'_>,
) -> Vec<Arc<ClassInfo>> {
    let mut union = Vec::new();
    for ty in classes {
        for arc_cls in resolve_narrowing_target(ty, ctx) {
            ClassInfo::push_unique_arc(&mut union, arc_cls);
        }
    }
    union
}

/// Convert an AST expression to a subject key string for narrowing comparison.
///
/// Handles:
/// - `$var` → `"$var"`
/// - `$this->prop` → `"$this->prop"`
/// - `$this?->prop` → `"$this->prop"` (null-safe normalised)
/// - `$this->get()` → `"$this->get()"`
/// - `$this->option('from')` → `"$this->option('from')"`
/// - `mb_strpos($s, $m)` → `"mb_strpos($s,$m)"`
/// - `Carbon::parse($s)` → `"Carbon::parse($s)"`
///
/// Returns `None` for expressions that are not supported as narrowing subjects.
///
/// A chain of property reads and method calls nests one node per link, so
/// it is rendered from its base outward into a single buffer: recursing
/// into each receiver and formatting its key again would cost the length
/// of the chain at every link of it.
pub(in crate::type_engine) fn expr_to_subject_key(expr: &Expression<'_>) -> Option<String> {
    // The links above the chain's base, outermost first.  `->` and `?->`
    // read the same storage, so both key under `->`.
    let mut links: Vec<(&[u8], Option<&ArgumentList<'_>>)> = Vec::new();
    let mut base = expr;
    loop {
        let (object, member, arguments) = match base {
            Expression::Access(
                Access::Property(PropertyAccess {
                    object, property, ..
                })
                | Access::NullSafeProperty(NullSafePropertyAccess {
                    object, property, ..
                }),
            ) => (*object, property, None),
            // A call keyed under its own written form: checking one call
            // and using another is the idiom the check is written for
            // (`if ($h->get() instanceof Foo) { $h->get()->m(); }`), so
            // the two occurrences share a key.
            Expression::Call(
                Call::Method(MethodCall {
                    object,
                    method,
                    argument_list,
                    ..
                })
                | Call::NullSafeMethod(NullSafeMethodCall {
                    object,
                    method,
                    argument_list,
                    ..
                }),
            ) => (*object, method, Some(argument_list)),
            _ => break,
        };
        let ClassLikeMemberSelector::Identifier(ident) = member else {
            return None;
        };
        links.push((ident.value, arguments));
        base = object;
    }
    if links.is_empty() {
        return non_chain_subject_key(expr);
    }

    let mut key = non_chain_subject_key(base)?;
    for (name, arguments) in links.into_iter().rev() {
        push_link_key(&mut key, name, arguments)?;
    }
    Some(key)
}

/// Extend `key`, the [`expr_to_subject_key`] of a member access's receiver,
/// to the key of the access (a method call when it has an `argument_list`,
/// else a property read), or `None` when the access has none.  `key` is
/// left as it was in that case.
///
/// A chain resolved outward from its base asks for the key of every link
/// in it, and rendering each from scratch would cost the length of the
/// chain at every link, so the key is carried outward instead.
pub(in crate::type_engine) fn push_member_key(
    key: &mut String,
    member: &ClassLikeMemberSelector<'_>,
    argument_list: Option<&ArgumentList<'_>>,
) -> Option<()> {
    let ClassLikeMemberSelector::Identifier(ident) = member else {
        return None;
    };
    push_link_key(key, ident.value, argument_list)
}

/// Append a property read (`arguments` is `None`) or a method call to a
/// chain's key.
fn push_link_key(
    key: &mut String,
    name: &[u8],
    arguments: Option<&ArgumentList<'_>>,
) -> Option<()> {
    let arguments = match arguments {
        Some(arguments) => Some(argument_list_key(arguments)?),
        None => None,
    };
    key.push_str("->");
    key.push_str(bytes_to_str(name));
    if let Some(arguments) = arguments {
        key.push('(');
        key.push_str(&arguments);
        key.push(')');
    }
    Some(())
}

/// [`expr_to_subject_key`] for an expression that is not a property read
/// or a method call.
fn non_chain_subject_key(expr: &Expression<'_>) -> Option<String> {
    match expr {
        Expression::Variable(Variable::Direct(dv)) => Some(bytes_to_str(dv.name).to_string()),
        // `self::$repo`, `static::$repo`, `Foo::$repo` — keyed under the
        // class as the source names it.  Two spellings of the same
        // storage (`self::$x` in `Foo` and `Foo::$x`) get different keys,
        // which costs a narrowing but never claims a wrong one.
        Expression::Access(Access::StaticProperty(sp)) => {
            let class = static_class_key(sp.class)?;
            let Variable::Direct(dv) = &sp.property else {
                return None;
            };
            Some(format!("{}::{}", class, bytes_to_str(dv.name)))
        }
        Expression::ArrayAccess(aa) => array_access_subject_key(aa),
        // A constant holds one value for the whole run, so a check on it
        // proves what every later read of it gives.  It is keyed fully
        // qualified, which no variable's name can be.  `true`, `false` and
        // `null` are literals some parsers read as constants.
        Expression::ConstantAccess(ca) => {
            let name = crate::util::strip_fqn_prefix(bytes_to_str(ca.name.value()));
            (!["true", "false", "null"]
                .iter()
                .any(|literal| name.eq_ignore_ascii_case(literal)))
            .then(|| format!("\\{name}"))
        }
        // A call keyed under its own written form, like a method call
        // (`if (mb_strpos($s, $m) !== false) { mb_substr($s, 0,
        // mb_strpos($s, $m)); }`).  The arguments are part of the key, and
        // each of them has to be a subject in its own right — a call whose
        // argument is itself a statement (an assignment, an increment) is
        // not the same call twice.
        Expression::Call(Call::StaticMethod(sc)) => {
            let class = static_class_key(sc.class)?;
            let ClassLikeMemberSelector::Identifier(ident) = &sc.method else {
                return None;
            };
            let method = bytes_to_str(ident.value);
            if !is_deterministic_static_method(&class, method) {
                return None;
            }
            let args = argument_list_key(&sc.argument_list)?;
            Some(format!("{}::{}({})", class, method, args))
        }
        Expression::Call(Call::Function(fc)) => {
            let Expression::Identifier(ident) = fc.function else {
                return None;
            };
            let name = crate::util::strip_fqn_prefix(bytes_to_str(ident.value()));
            if !is_deterministic_function(name) {
                return None;
            }
            let args = argument_list_key(&fc.argument_list)?;
            // PHP function names are case-insensitive, so `STRPOS(...)` and
            // `strpos(...)` are the same call.
            let mut key = String::with_capacity(name.len() + args.len() + 2);
            key.push_str(&crate::ci_map::fold(name));
            key.push('(');
            key.push_str(&args);
            key.push(')');
            Some(key)
        }
        // A scalar cast is the conversion function it stands for, so
        // `(string) $x` and `strval($x)` share a key and a check on one
        // narrows a later read of either.
        Expression::UnaryPrefix(prefix) => {
            let function = match prefix.operator {
                UnaryPrefixOperator::StringCast(..) | UnaryPrefixOperator::BinaryCast(..) => {
                    "strval"
                }
                UnaryPrefixOperator::IntCast(..) | UnaryPrefixOperator::IntegerCast(..) => "intval",
                UnaryPrefixOperator::FloatCast(..)
                | UnaryPrefixOperator::DoubleCast(..)
                | UnaryPrefixOperator::RealCast(..) => "floatval",
                UnaryPrefixOperator::BoolCast(..) | UnaryPrefixOperator::BooleanCast(..) => {
                    "boolval"
                }
                _ => return None,
            };
            conversion_call_key(function, prefix.operand)
        }
        // See through parentheses so `($x instanceof Foo)` and grouped
        // subjects resolve to the same key as the bare form.
        Expression::Parenthesized(inner) => expr_to_subject_key(inner.expression),
        // Inline assignment as a subject: `($node = expr()) instanceof Foo`
        // narrows the assigned variable, so key on the assignment target.
        Expression::Assignment(assign) => expr_to_subject_key(assign.lhs),
        _ => None,
    }
}

/// Whether a scope key names a call rather than a variable or a
/// property/array path.
///
/// Every call key ends in the closing parenthesis of its argument list,
/// which no other key shape does.
pub(in crate::type_engine) fn is_call_key(key: &str) -> bool {
    key.ends_with(')')
}

/// Whether a call key carries arguments (`$this->option('from')`) rather
/// than being the argument-less form (`$this->get()`).
///
/// The two are seeded into the forward walker's scope by different
/// routes: an argument-less call key is re-resolved from the key text,
/// while an argument-carrying one is resolved from the expression it was
/// built from.
pub(in crate::type_engine) fn is_call_key_with_arguments(key: &str) -> bool {
    is_call_key(key) && !key.ends_with("()")
}

/// Whether a scope key names a path through a member rather than a bare
/// variable: `$a->b`, `$a["k"]`, `self::$b`.
///
/// These are the keys the walker seeds and strips as *narrowing* rather
/// than tracking as locals, so every gate that asks "is this a compound
/// subject?" has to agree on the answer.
pub(in crate::type_engine) fn is_member_path_key(key: &str) -> bool {
    key.contains("->") || key.contains('[') || key.contains("::$")
}

/// Split a subject key's trailing bracket segment off its base:
/// `$a["x"][$i]` → `("$a[\"x\"]", "$i")`.
///
/// Returns `None` unless the key *ends* in a bracket segment, so a key
/// that only reads through one (`$a["x"]->b`, `f($a["x"])`) is left to
/// the dispatcher arm that owns its trailing access. Brackets nest
/// (`$a[$b["k"]]`) and a literal key may itself contain one, so the scan
/// tracks depth and quoting rather than searching for `["`.
pub(in crate::type_engine) fn split_trailing_bracket(key: &str) -> Option<(&str, &str)> {
    if !key.ends_with(']') {
        return None;
    }
    let mut depth = 0usize;
    let mut quoted = false;
    let mut escaped = false;
    let mut last_open = None;
    for (index, byte) in key.bytes().enumerate() {
        if quoted {
            match byte {
                _ if escaped => escaped = false,
                b'\\' => escaped = true,
                b'"' => quoted = false,
                _ => {}
            }
            continue;
        }
        match byte {
            b'"' => quoted = true,
            b'[' => {
                if depth == 0 {
                    last_open = Some(index);
                }
                depth += 1;
            }
            b']' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    if depth != 0 || quoted {
        return None;
    }
    let open = last_open?;
    Some((&key[..open], &key[open + 1..key.len() - 1]))
}

/// The literal key a bracket segment names, or `None` when the segment is
/// a variable index (`[$path]`) that addresses an element the shape
/// cannot name.
pub(in crate::type_engine) fn bracket_segment_literal(segment: &str) -> Option<&str> {
    segment
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
}

/// Whether `key` reads `var_name`, so that writing to the variable makes
/// whatever was tracked for the key stale.
///
/// A key rooted at the variable (`$row->id`, `$row["k"]`, `$cls::$id`) is
/// caught by a prefix test; a call key mentions its inputs anywhere inside
/// the argument list (`findPos($slug, $marker)`), so those are matched on
/// a token boundary — `$slug` must not match `$slugger`.
///
/// A variable index is read the same way (`$state["files"][$path]` stops
/// describing anything once `$path` moves), but only inside the brackets:
/// scanning the whole key would make writing `$repo` invalidate
/// `self::$repo`, which is different storage.
pub(in crate::type_engine) fn key_reads_variable(key: &str, var_name: &str) -> bool {
    if var_name.is_empty() {
        return false;
    }
    if let Some(rest) = key.strip_prefix(var_name)
        && (rest.starts_with("->") || rest.starts_with('[') || rest.starts_with("::"))
    {
        return true;
    }
    let bracketed_only = !is_call_key(key);
    if bracketed_only && !key.contains('[') {
        return false;
    }
    let mut depth = 0usize;
    let mut offset = 0;
    let mut rest = key;
    while let Some(pos) = find_name(rest, var_name) {
        if bracketed_only {
            depth = bracket_depth_at(key, offset, offset + pos, depth);
            offset += pos;
        }
        rest = &rest[pos + var_name.len()..];
        if (!bracketed_only || depth > 0) && !rest.starts_with(is_name_char) {
            return true;
        }
        if bracketed_only {
            offset += var_name.len();
        }
    }
    false
}

/// Where `name` first occurs in `text`.
///
/// Looks for its first character, the `$` hardly any key holds twice,
/// which spares a short key the set-up of a substring search.
fn find_name(text: &str, name: &str) -> Option<usize> {
    let first = *name.as_bytes().first()?;
    memchr::memchr_iter(first, text.as_bytes())
        .find(|&at| text.as_bytes()[at..].starts_with(name.as_bytes()))
}

/// The function a call key calls and the position at which it passes
/// `var_name` itself, when that is the only place the key reads it:
/// `array_key_exists(1,$a)` gives `("array_key_exists", 1)`.
///
/// `None` for a method or static call, and for a key that reads the
/// variable anywhere else too (`f($a,$a["k"])`, `f(g($a))`).
pub(in crate::type_engine) fn sole_call_argument<'k>(
    key: &'k str,
    var_name: &str,
) -> Option<(&'k str, usize)> {
    let open = key.find('(')?;
    let function = &key[..open];
    if function.is_empty()
        || !function
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'\\')
    {
        return None;
    }
    let arguments = key[open + 1..].strip_suffix(')')?;
    let mut position = None;
    for (index, argument) in split_key_arguments(arguments).into_iter().enumerate() {
        if argument == var_name {
            if position.replace(index).is_some() {
                return None;
            }
        } else if key_reads_variable(argument, var_name) {
            return None;
        }
    }
    position.map(|position| (function, position))
}

/// The arguments of a call key's argument list, split at the commas that
/// separate them rather than those inside a nested call, an index or a
/// quoted literal.
fn split_key_arguments(arguments: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    if arguments.is_empty() {
        return parts;
    }
    let mut depth = 0usize;
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    let mut start = 0;
    for (index, byte) in arguments.bytes().enumerate() {
        if let Some(open) = quote {
            match byte {
                _ if escaped => escaped = false,
                b'\\' => escaped = true,
                _ if byte == open => quote = None,
                _ => {}
            }
            continue;
        }
        match byte {
            b'\'' | b'"' => quote = Some(byte),
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => {
                parts.push(&arguments[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }
    parts.push(&arguments[start..]);
    parts
}

/// Advance a running bracket-nesting depth across `key[from..to]`.
fn bracket_depth_at(key: &str, from: usize, to: usize, mut depth: usize) -> usize {
    for byte in key.as_bytes()[from..to].iter() {
        match byte {
            b'[' => depth += 1,
            b']' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    depth
}

/// Whether `c` can continue a PHP identifier, so `$slug` is not found
/// inside `$slugger`.
fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || !c.is_ascii()
}

/// Build the subject key for an array access: `$a["k"]` for a literal
/// index, `$a[$i]` or `$a[$count-2]` for a computed one.
///
/// A computed index addresses one element just as a literal one does, for
/// as long as every variable it reads holds the value it held at the
/// check. Writing to one of them drops the key — [`key_reads_variable`]
/// sees the index inside the brackets — which is the rule a call key's
/// arguments already follow. That is also why an index with no variable
/// in it is left out: it buys nothing the literal form does not already
/// cover. The index is left unquoted so it cannot collide with a literal
/// key that happens to spell a variable name.
///
/// Kept out of [`expr_to_subject_key`] so its frame stays small: a subject
/// nested through array accesses recurses once per access and pays for
/// every local the match arms declare.
#[inline(never)]
fn array_access_subject_key(aa: &mago_syntax::cst::ArrayAccess<'_>) -> Option<String> {
    let mut subject = expr_to_subject_key(aa.array)?;
    if let Some(key) = array_access_key_as_string(aa) {
        subject.reserve(key.len() + 4);
        subject.push_str("[\"");
        subject.push_str(&key);
        subject.push_str("\"]");
        return Some(subject);
    }
    let index = array_index_key(aa.index)?;
    index.contains('$').then(|| {
        subject.reserve(index.len() + 2);
        subject.push('[');
        subject.push_str(&index);
        subject.push(']');
        subject
    })
}

/// Render an index expression that is not a literal key.
///
/// A bare variable (`$i`) is the common case; an offset computed from one
/// (`$count - 2`, `$i + 1`) is the same read written with arithmetic, so
/// it renders to a key too. Spaces are dropped so `$count - 2` and
/// `$count-2` are one subject, and parentheses are kept so `1-($i-2)` and
/// `(1-$i)-2` are not.
///
/// Only the arithmetic operators are rendered. An index that writes
/// (`$i++`), concatenates, or compares is not the same read twice, and
/// falls back to whatever [`expr_to_subject_key`] makes of it — for those
/// shapes, nothing.
pub(crate) fn array_index_key(expr: &Expression<'_>) -> Option<String> {
    match expr {
        Expression::Binary(bin) => {
            let operator = arithmetic_operator_text(&bin.operator)?;
            let mut key = array_index_key(bin.lhs)?;
            let rhs = array_index_key(bin.rhs)?;
            key.push_str(operator);
            key.push_str(&rhs);
            Some(key)
        }
        Expression::UnaryPrefix(unary) => {
            use mago_syntax::cst::unary::UnaryPrefixOperator;
            let sign = match unary.operator {
                UnaryPrefixOperator::Negation(_) => '-',
                UnaryPrefixOperator::Plus(_) => '+',
                _ => return None,
            };
            Some(format!("{}{}", sign, array_index_key(unary.operand)?))
        }
        Expression::Parenthesized(inner) => {
            let rendered = array_index_key(inner.expression)?;
            // Only a compound operand needs its grouping recorded; `($i)`
            // and `$i` are the same read and should share a key.
            Some(match inner.expression {
                Expression::Binary(_) => format!("({})", rendered),
                _ => rendered,
            })
        }
        Expression::Literal(Literal::Integer(i)) => Some(
            i.value
                .map(|v| v.to_string())
                .unwrap_or_else(|| bytes_to_str(i.raw).to_string()),
        ),
        Expression::CompositeString(string)
            if !matches!(
                string,
                mago_syntax::cst::string::CompositeString::ShellExecute(_)
            ) =>
        {
            interpolated_index_key(string)
        }
        other => expr_to_subject_key(other),
    }
}

/// Render an interpolated string index (`"x$k"`, `"x{$k}"`, a heredoc)
/// as its literal pieces and embedded reads joined with `.`, so every
/// spelling of the same string shares one key.
///
/// Literal text is written as `"…"` with every byte that is not a letter,
/// digit or `_` hex-escaped, so it can never contain a bracket, quote or
/// `$` that [`key_reads_variable`] would mistake for structure.
fn interpolated_index_key(
    string: &mago_syntax::cst::string::CompositeString<'_>,
) -> Option<String> {
    use mago_syntax::cst::string::StringPart;
    use std::fmt::Write;
    let mut key = String::new();
    let mut in_literal = false;
    for part in string.parts().iter() {
        let expression = match part {
            StringPart::Literal(literal) => {
                if !in_literal {
                    if !key.is_empty() {
                        key.push('.');
                    }
                    key.push('"');
                    in_literal = true;
                }
                for &byte in literal.value? {
                    if byte.is_ascii_alphanumeric() || byte == b'_' {
                        key.push(byte as char);
                    } else {
                        let _ = write!(key, "\\x{byte:02x}");
                    }
                }
                continue;
            }
            StringPart::Expression(expression) => *expression,
            StringPart::BracedExpression(braced) => braced.expression,
        };
        if in_literal {
            key.push('"');
            in_literal = false;
        }
        if !key.is_empty() {
            key.push('.');
        }
        key.push_str(&array_index_key(expression)?);
    }
    if in_literal {
        key.push('"');
    }
    Some(key)
}

/// The written form of an operator that computes an offset, or `None` for
/// one that does something else with its operands.
fn arithmetic_operator_text(operator: &BinaryOperator<'_>) -> Option<&'static str> {
    match operator {
        BinaryOperator::Addition(_) => Some("+"),
        BinaryOperator::Subtraction(_) => Some("-"),
        BinaryOperator::Multiplication(_) => Some("*"),
        BinaryOperator::Division(_) => Some("/"),
        BinaryOperator::Modulo(_) => Some("%"),
        BinaryOperator::Exponentiation(_) => Some("**"),
        _ => None,
    }
}

/// The key for the class side of a static call: a written class name, one
/// of the class keywords, or an expression that is a subject in its own
/// right (`$class::make(…)`).
fn static_class_key(class: &Expression<'_>) -> Option<String> {
    match class {
        // A leading `\` stays: `\Store` and an unqualified `Store` are
        // different classes inside a namespace, and whoever resolves the
        // key has to see which one was written.
        Expression::Identifier(ident) => Some(bytes_to_str(ident.value()).to_string()),
        Expression::Self_(_) => Some("self".to_string()),
        Expression::Static(_) => Some("static".to_string()),
        Expression::Parent(_) => Some("parent".to_string()),
        other => expr_to_subject_key(other),
    }
}

/// Render an argument list into the comma-separated form a call key uses,
/// or `None` when any argument is not something two occurrences of the
/// call can be compared on.
fn argument_list_key(argument_list: &ArgumentList<'_>) -> Option<String> {
    let mut out = String::new();
    for (index, argument) in argument_list.arguments.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        match argument {
            Argument::Positional(positional) => {
                // `f(...$args)` spreads an array of unknown length, so the
                // written form does not say what the call receives.
                positional.ellipsis.is_none().then_some(())?;
                out.push_str(&argument_value_key(positional.value)?);
            }
            Argument::Named(named) => {
                out.push_str(bytes_to_str(named.name.value));
                out.push(':');
                out.push_str(&argument_value_key(named.value)?);
            }
        }
    }
    Some(out)
}

/// The key of a call to the one-argument conversion function `function`
/// (`intval`, `strval`, …), which a scalar cast of `operand` shares.
pub(super) fn conversion_call_key(function: &str, operand: &Expression<'_>) -> Option<String> {
    Some(format!("{}({})", function, argument_value_key(operand)?))
}

/// Render one argument value, or `None` when it is not deterministic.
///
/// Literals and constants render to their value; everything else has to
/// be a subject key in its own right, which is what makes a nested call
/// (`f(g($x))`) and a property argument (`f($this->name)`) usable and
/// rules out anything that writes (`f($i++)`, `f($x = 1)`).
fn argument_value_key(expr: &Expression<'_>) -> Option<String> {
    match expr {
        Expression::Literal(Literal::String(s)) => {
            let raw_str = bytes_to_str(s.raw);
            let value = match s.value {
                Some(bytes) => literal_bytes_to_str(bytes)?,
                None => crate::text_scan::unquote_php_string(raw_str).unwrap_or(raw_str),
            };
            // Escape so that two different strings cannot render to the
            // same key: `f("a'b")` and `f("a", "b")` must stay distinct.
            let mut out = String::with_capacity(value.len() + 2);
            out.push('\'');
            for c in value.chars() {
                if c == '\\' || c == '\'' {
                    out.push('\\');
                }
                out.push(c);
            }
            out.push('\'');
            Some(out)
        }
        Expression::Literal(Literal::Integer(i)) => Some(
            i.value
                .map(|v| v.to_string())
                .unwrap_or_else(|| bytes_to_str(i.raw).to_string()),
        ),
        Expression::Literal(Literal::Float(f)) => Some(bytes_to_str(f.raw).to_string()),
        Expression::Literal(Literal::True(_)) => Some("true".to_string()),
        Expression::Literal(Literal::False(_)) => Some("false".to_string()),
        Expression::Literal(Literal::Null(_)) => Some("null".to_string()),
        // Kept as written: inside a namespace `X` and `\X` may be two
        // constants.  Only the literals mean the same either way.
        Expression::ConstantAccess(ca) => {
            let name = bytes_to_str(ca.name.value());
            let bare = crate::util::strip_fqn_prefix(name);
            let is_literal = ["true", "false", "null"]
                .iter()
                .any(|literal| bare.eq_ignore_ascii_case(literal));
            Some(if is_literal { bare } else { name }.to_string())
        }
        Expression::Access(Access::ClassConstant(cc)) => {
            let class = static_class_key(cc.class)?;
            match &cc.constant {
                ClassLikeConstantSelector::Identifier(ident) => {
                    Some(format!("{}::{}", class, bytes_to_str(ident.value)))
                }
                _ => None,
            }
        }
        Expression::Parenthesized(inner) => argument_value_key(inner.expression),
        other => expr_to_subject_key(other),
    }
}

/// Whether repeating a call to `name` in the same scope yields the same
/// value, so that a check on one occurrence describes the next.
///
/// Almost every function qualifies; the ones that do not either advance a
/// cursor they read from (`fgets`, `array_shift`, `next`), consult the
/// clock, or draw a random number.  Reusing a check across two of those
/// is exactly the case that would report a type the second call cannot be
/// relied on to have.
fn is_deterministic_function(name: &str) -> bool {
    // Matched case-insensitively because PHP function names are.
    !NON_DETERMINISTIC_FUNCTIONS
        .iter()
        .any(|candidate| candidate.eq_ignore_ascii_case(name))
}

/// [`is_deterministic_function`] for a static method, `class` as written.
///
/// The class is matched on its short name: the key is built before any
/// name is resolved, and a project class that shares the name only loses
/// a remembered result.
fn is_deterministic_static_method(class: &str, method: &str) -> bool {
    let short = class.rsplit('\\').next().unwrap_or(class);
    !NON_DETERMINISTIC_STATIC_METHODS
        .iter()
        .any(|(c, m)| c.eq_ignore_ascii_case(short) && m.eq_ignore_ascii_case(method))
}

/// Built-in static methods that read the clock.
const NON_DETERMINISTIC_STATIC_METHODS: &[(&str, &str)] = &[
    ("IntlCalendar", "getNow"),
    ("IntlGregorianCalendar", "getNow"),
];

/// Functions whose result depends on something other than their
/// arguments: the position of a stream or array cursor, the clock, a
/// source of randomness, or what lies outside the program.
const NON_DETERMINISTIC_FUNCTIONS: &[&str] = &[
    // Stream and file cursors.
    "fgetc",
    "fgetcsv",
    "fgets",
    "fgetss",
    "fread",
    "fscanf",
    "fpassthru",
    "feof",
    "ftell",
    "readline",
    "stream_get_contents",
    "stream_get_line",
    "readdir",
    "socket_read",
    "curl_exec",
    "curl_multi_getcontent",
    // Array cursors, and array mutators that return an element or the
    // array's new size.  `end()` and `reset()` are not here: they move the
    // cursor to the same element every time.
    "array_pop",
    "array_push",
    "array_shift",
    "array_splice",
    "array_unshift",
    "current",
    "each",
    "key",
    "next",
    "pos",
    "prev",
    // Iterator and generator state.
    "iterator_to_array",
    // Databases, sessions and output buffers hand back the next row or
    // the buffer as it stands right now.
    "mysqli_fetch_array",
    "mysqli_fetch_assoc",
    "mysqli_fetch_object",
    "mysqli_fetch_row",
    "pg_fetch_array",
    "pg_fetch_assoc",
    "pg_fetch_object",
    "pg_fetch_row",
    "ob_get_clean",
    "ob_get_contents",
    "ob_get_flush",
    "session_id",
    // The clock.
    "date",
    "getdate",
    "gettimeofday",
    "gmdate",
    "hrtime",
    "idate",
    "localtime",
    "microtime",
    "mktime",
    "gmmktime",
    "strtotime",
    "time",
    // Randomness.
    "lcg_value",
    "mt_rand",
    "rand",
    "random_bytes",
    "random_int",
    "shuffle",
    "str_shuffle",
    "uniqid",
    "array_rand",
    // Files, processes and the machine, which can change between two
    // calls without the program writing them.  The stat-cached checks
    // (`is_file()`, `filesize()`) are not here: they hold until a
    // filesystem write clears them.
    "disk_free_space",
    "disk_total_space",
    "diskfreespace",
    "exec",
    "file",
    "file_get_contents",
    "fopen",
    "fstat",
    "getcwd",
    "get_headers",
    "get_meta_tags",
    "getrusage",
    "glob",
    "intlcal_get_now",
    "md5_file",
    "memory_get_peak_usage",
    "memory_get_usage",
    "parse_ini_file",
    "popen",
    "posix_getcwd",
    "proc_open",
    "readlink",
    "realpath",
    "sha1_file",
    "shell_exec",
    "sys_getloadavg",
    "system",
    "tempnam",
    "tmpfile",
];

/// Extract a literal key from an array access expression.
///
/// Returns the key string for `$a["test"]`, `$a['test']`, and `$a[0]`
/// (integer indices are stringified, matching PHP's integer/string key
/// coercion so `$a[0]` and `$a["0"]` narrow the same subject).  A bool, a
/// float and `null` name the key PHP casts them to.  Returns `None` for
/// non-literal keys like `$a[$i]`.
pub(in crate::type_engine) fn array_access_key_as_string(
    aa: &mago_syntax::cst::ArrayAccess<'_>,
) -> Option<String> {
    array_index_literal_key(aa.index)
}

/// The same literal-key extraction [`array_access_key_as_string`] does,
/// taken directly from an index expression rather than the `ArrayAccess`
/// node that wraps it. Lets a caller that only has the index (e.g. one
/// key of a write's flattened `key_chain`) render it the same way a read
/// through the full `ArrayAccess` would.
pub(in crate::type_engine) fn array_index_literal_key(index: &Expression<'_>) -> Option<String> {
    use mago_syntax::cst::Literal;
    match index {
        Expression::Literal(Literal::String(s)) => {
            // `value` is the unquoted content; fall back to stripping
            // quotes from `raw`.
            let key = match s.value {
                Some(bytes) => literal_bytes_to_str(bytes)?.to_string(),
                None => {
                    let raw_str = bytes_to_str(s.raw);
                    crate::text_scan::unquote_php_string(raw_str)
                        .unwrap_or(raw_str)
                        .to_string()
                }
            };
            Some(key)
        }
        Expression::Literal(Literal::Integer(i)) => {
            // PHP normalises integer-like keys, so `$a[0]` narrows the
            // same subject as `$a["0"]`.  Prefer the parsed value; fall
            // back to the raw token when it overflowed.
            i.value
                .map(|v| v.to_string())
                .or_else(|| Some(bytes_to_str(i.raw).to_string()))
        }
        Expression::Literal(Literal::True(_)) => Some("1".to_string()),
        Expression::Literal(Literal::False(_)) => Some("0".to_string()),
        Expression::Literal(Literal::Null(_)) => Some(String::new()),
        // A float key is truncated toward zero.
        Expression::Literal(Literal::Float(f)) => {
            let value = f.value.0;
            (value.is_finite() && value.abs() < i64::MAX as f64)
                .then(|| (value.trunc() as i64).to_string())
        }
        // A heredoc or nowdoc with nothing interpolated spells a plain
        // string, the same key as the quoted one.
        Expression::CompositeString(string)
            if !matches!(
                string,
                mago_syntax::cst::string::CompositeString::ShellExecute(_)
            ) =>
        {
            let mut key = String::new();
            for part in string.parts().iter() {
                let mago_syntax::cst::string::StringPart::Literal(literal) = part else {
                    return None;
                };
                key.push_str(literal_bytes_to_str(literal.value?)?);
            }
            Some(key)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_rooted_at_the_variable_reads_it() {
        assert!(key_reads_variable("$row->id", "$row"));
        assert!(key_reads_variable("$row[\"id\"]", "$row"));
        assert!(key_reads_variable("$this->a->b", "$this->a"));
    }

    #[test]
    fn an_interpolated_index_reads_the_variables_it_embeds() {
        assert!(key_reads_variable("$m[\"x\".$k]", "$k"));
        assert!(!key_reads_variable("$m[\"x\".$k]", "$x"));
    }

    #[test]
    fn a_sibling_variable_with_a_shared_prefix_is_not_read() {
        assert!(!key_reads_variable("$rows->id", "$row"));
        assert!(!key_reads_variable("$row", "$row"));
        assert!(!key_reads_variable("findPos($slugger,$m)", "$slug"));
        assert!(!key_reads_variable("findPos($x,$marker2)", "$marker"));
    }

    #[test]
    fn a_call_key_reads_every_argument_it_names() {
        assert!(key_reads_variable("findPos($slug,$marker)", "$slug"));
        assert!(key_reads_variable("findPos($slug,$marker)", "$marker"));
        assert!(key_reads_variable("$opts->option('k')", "$opts"));
        assert!(key_reads_variable("f(g($x))", "$x"));
        assert!(!key_reads_variable("findPos($slug,$marker)", "$other"));
    }

    #[test]
    fn a_call_key_names_where_it_passes_the_variable() {
        assert_eq!(
            sole_call_argument("array_key_exists(1,$a)", "$a"),
            Some(("array_key_exists", 1))
        );
        assert_eq!(sole_call_argument("count($a)", "$a"), Some(("count", 0)));
        assert_eq!(
            sole_call_argument("in_array('x,$a',$a,true)", "$a"),
            Some(("in_array", 1))
        );
        assert_eq!(
            sole_call_argument("count($this->items)", "$this->items"),
            Some(("count", 0))
        );
    }

    #[test]
    fn a_call_key_reading_the_variable_elsewhere_names_no_position() {
        assert_eq!(sole_call_argument("f($a,$a[\"k\"])", "$a"), None);
        assert_eq!(sole_call_argument("f($a,$a)", "$a"), None);
        assert_eq!(sole_call_argument("count(g($a))", "$a"), None);
        assert_eq!(sole_call_argument("count($ab)", "$a"), None);
        assert_eq!(sole_call_argument("$o->count($a)", "$a"), None);
        assert_eq!(sole_call_argument("count(value:$a)", "$a"), None);
    }

    #[test]
    fn only_a_call_key_ends_in_a_parenthesis() {
        assert!(is_call_key("$h->get()"));
        assert!(is_call_key("mb_strpos($s,$m)"));
        assert!(!is_call_key("$this->handle"));
        assert!(!is_call_key("$row[\"id\"]"));

        assert!(!is_call_key_with_arguments("$h->get()"));
        assert!(is_call_key_with_arguments("mb_strpos($s,$m)"));
        assert!(!is_call_key_with_arguments("$this->handle"));
    }

    #[test]
    fn a_variable_index_is_read_by_the_key_that_brackets_it() {
        assert!(key_reads_variable("$state[\"files\"][$path]", "$path"));
        assert!(key_reads_variable("$state[$path][\"violations\"]", "$path"));
        assert!(key_reads_variable("$a[$b[\"k\"]]", "$b"));
        assert!(!key_reads_variable("$state[\"files\"][$pathname]", "$path"));
        assert!(!key_reads_variable("$state[\"files\"][$other]", "$path"));
        // Different storage that merely spells the same name outside any
        // bracket: writing the local must not drop the static property.
        assert!(!key_reads_variable("self::$repo", "$repo"));
        assert!(!key_reads_variable("$this->path", "$path"));
    }

    #[test]
    fn the_trailing_bracket_segment_splits_off_its_base() {
        assert_eq!(
            split_trailing_bracket("$a[\"x\"][\"y\"]"),
            Some(("$a[\"x\"]", "\"y\""))
        );
        assert_eq!(
            split_trailing_bracket("$a[\"x\"][$i]"),
            Some(("$a[\"x\"]", "$i"))
        );
        assert_eq!(
            split_trailing_bracket("$a[$b[\"k\"]]"),
            Some(("$a", "$b[\"k\"]"))
        );
        // Not a trailing bracket: the key's last access is something else.
        assert_eq!(split_trailing_bracket("$a[\"x\"]->b"), None);
        assert_eq!(split_trailing_bracket("f($a[\"x\"])"), None);
        assert_eq!(split_trailing_bracket("$a"), None);

        assert_eq!(bracket_segment_literal("\"y\""), Some("y"));
        assert_eq!(bracket_segment_literal("$i"), None);
    }

    #[test]
    fn a_state_advancing_function_is_not_deterministic() {
        assert!(!is_deterministic_function("fgets"));
        assert!(!is_deterministic_function("FGETS"));
        assert!(!is_deterministic_function("array_shift"));
        assert!(!is_deterministic_function("time"));
        assert!(is_deterministic_function("mb_strpos"));
        assert!(is_deterministic_function("myOwnHelper"));
    }

    #[test]
    fn a_function_reading_outside_the_program_is_not_deterministic() {
        assert!(!is_deterministic_function("file_get_contents"));
        assert!(!is_deterministic_function("shell_exec"));
        assert!(is_deterministic_function("is_file"));
    }

    #[test]
    fn a_clock_reading_static_method_is_not_deterministic() {
        assert!(!is_deterministic_static_method("IntlCalendar", "getNow"));
        assert!(!is_deterministic_static_method("\\IntlCalendar", "GETNOW"));
        assert!(!is_deterministic_static_method(
            "IntlGregorianCalendar",
            "getNow"
        ));
        assert!(is_deterministic_static_method(
            "IntlCalendar",
            "createInstance"
        ));
        assert!(is_deterministic_static_method("Carbon", "parse"));
    }
}
