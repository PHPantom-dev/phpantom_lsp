//! `get_parent_class()`: the parent of the class its argument names, or of
//! the class the call is written in when it has none. Mirrors PHPStan's
//! `GetParentClassDynamicFunctionReturnTypeExtension`.

use crate::atom::atom;
use crate::class_lookup::{Fqn, ResolvedClassLoader};
use crate::php_type::{LiteralValue, PhpType, TypeKind};
use crate::types::{ClassInfo, ClassLikeKind};

use super::CallArgs;

pub(super) fn return_type(
    args: &CallArgs<'_>,
    class_loader: Option<&ResolvedClassLoader<'_>>,
) -> Option<PhpType> {
    let class_loader = class_loader?;
    let Some(text) = args.text("$object_or_class") else {
        // The class the call is written in. A trait is only known once it
        // is used, so it may have any parent; outside a class the call
        // returns `false`.
        return Some(match enclosing_class(args, class_loader) {
            Enclosing::Nothing => PhpType::false_(),
            Enclosing::Class(class) => parent_of(&class),
            Enclosing::Unknown => unknown(),
        });
    };
    let subject = args.resolve(&text)?;
    let mut results: Vec<PhpType> = Vec::new();
    for member in subject.strip_benevolence().union_members() {
        let ty = member_parent(member, class_loader);
        if !results.contains(&ty) {
            results.push(ty);
        }
    }
    Some(PhpType::union(results))
}

/// The parent of the class one member of the argument's type names.
fn member_parent(member: &PhpType, class_loader: &ResolvedClassLoader<'_>) -> PhpType {
    let named = member
        .as_class_name_literal()
        .map(str::to_owned)
        .or_else(|| match member.as_literal()? {
            literal @ LiteralValue::String(_) => Some(
                literal
                    .string_content()?
                    .trim_start_matches('\\')
                    .to_owned(),
            ),
            _ => None,
        });
    if let Some(name) = named {
        // A class that is not loaded here may still be autoloaded at runtime.
        return class_loader(Fqn::new(&name)).map_or_else(unknown, |class| parent_of(&class));
    }
    // `class-string<Foo>` (`static::class` among them) names Foo or a class
    // below it, the same as an instance of Foo does.
    if let Some(inner) = member.unwrap_class_string_inner() {
        return member_parent(inner, class_loader);
    }
    // `$this` and `static` hold their class or one below it, the same as a
    // value declared with the class does.
    let class_name = match member.kind() {
        TypeKind::StaticType(bound, _) | TypeKind::ThisType(bound, _) => Some(bound.as_str()),
        _ => member.class_name().filter(|_| !member.is_self_ref()),
    };
    if let Some(name) = class_name
        && let Some(class) = class_loader(Fqn::new(name))
        && !matches!(class.kind, ClassLikeKind::Trait | ClassLikeKind::Interface)
    {
        let exact = parent_of(&class);
        if class.is_final_for_types() || class.kind == ClassLikeKind::Enum {
            return exact;
        }
        // An instance of a subclass has the declared class, or one below
        // it, as its parent.
        let below = PhpType::class_string(Some(PhpType::named(class.fqn())));
        return PhpType::union(vec![below, exact]);
    }
    if member.is_never() {
        return PhpType::never();
    }
    unknown()
}

/// `get_class()` without an argument: the name of the class it is written in,
/// or `false` outside any class. An argument is left to the declared
/// `class-string<T>`.
pub(super) fn get_class_return_type(
    args: &CallArgs<'_>,
    class_loader: Option<&ResolvedClassLoader<'_>>,
) -> Option<PhpType> {
    if args.text("$object").is_some() {
        return None;
    }
    Some(match enclosing_class(args, class_loader?) {
        Enclosing::Nothing => PhpType::false_(),
        Enclosing::Class(class) => PhpType::class_name_literal(class.fqn()),
        Enclosing::Unknown => PhpType::class_string(None),
    })
}

/// The class a call is written in, as far as a call without an argument
/// can name it.
enum Enclosing {
    /// Code outside any class-like.
    Nothing,
    Class(std::sync::Arc<ClassInfo>),
    /// A trait (whichever class uses it) or a class that cannot be loaded.
    Unknown,
}

fn enclosing_class(args: &CallArgs<'_>, class_loader: &ResolvedClassLoader<'_>) -> Enclosing {
    // `self::class` names the enclosing class, or nothing outside one; in a
    // trait it is a `class-string<…>` of whichever class uses it.
    let Some(name) = args
        .resolve("self::class")
        .and_then(|scope| scope.as_class_name_literal().map(str::to_owned))
    else {
        return Enclosing::Unknown;
    };
    if name.is_empty() {
        return Enclosing::Nothing;
    }
    match class_loader(Fqn::new(&name)) {
        Some(class) if class.kind != ClassLikeKind::Trait => Enclosing::Class(class),
        _ => Enclosing::Unknown,
    }
}

/// The exact answer for `class`: its parent's name, or `false` without one.
fn parent_of(class: &ClassInfo) -> PhpType {
    match &class.parent_class {
        Some(parent) => PhpType::class_name_literal(atom(parent.trim_start_matches('\\'))),
        None => PhpType::false_(),
    }
}

fn unknown() -> PhpType {
    PhpType::union(vec![PhpType::class_string(None), PhpType::false_()])
}
