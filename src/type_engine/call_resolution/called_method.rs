//! Which of a class's methods a call runs, where a name alone does not say.

use std::borrow::Cow;

use crate::php_type::PhpType;
use crate::text_scan::split_top_level_commas;
use crate::types::{ClassInfo, MethodInfo};

/// The text standing for the arguments of a first-class callable
/// (`$object->method(...)`), which are not known yet.
pub(crate) const UNKNOWN_ARGS: &str = "...";

/// The method a call runs, as something to look up on a class.
///
/// A class can hold two methods of one name: a private or protected one it
/// declares, and the public one a `@method` tag describes, which is what
/// `__call()` answers with for code that cannot see the first.  A lookup by
/// name finds the declared one.
#[derive(Clone, Copy)]
pub(crate) enum CalledMethod<'a> {
    /// The method a lookup by name finds.
    Named(&'a str),
    /// The virtual method of that name and staticness, whatever the class
    /// declares beside it.
    Virtual { name: &'a str, is_static: bool },
    /// The `__call` / `__callStatic` PHP runs for a call to `called`, a
    /// method the class lacks or the call cannot see.  Its arguments are not
    /// the call's own (see [`Self::handed_args`]), unlike those of a handler
    /// called by its name.
    Handler { handler: &'a str, called: &'a str },
}

impl<'a> CalledMethod<'a> {
    /// The way to find `method` again, on the class it came from or on
    /// another copy of it.
    pub(crate) fn of(method: &'a MethodInfo) -> Self {
        if method.is_virtual {
            Self::Virtual {
                name: &method.name,
                is_static: method.is_static,
            }
        } else {
            Self::Named(&method.name)
        }
    }

    /// What runs for a call to `called` that `answer` takes in its place:
    /// the virtual method describing it, or the magic call handler.
    pub(crate) fn answered_by(answer: &'a MethodInfo, called: &'a str) -> Self {
        if answer.is_virtual {
            Self::of(answer)
        } else {
            Self::Handler {
                handler: &answer.name,
                called,
            }
        }
    }

    /// This method, or the magic call handler of `class` when it lacks it.
    pub(crate) fn or_handler(self, class: &'a ClassInfo, is_static: bool) -> Self {
        let Self::Named(called) = self else {
            return self;
        };
        if self.on(class).is_some() {
            return self;
        }
        let magic_name = if is_static { "__callStatic" } else { "__call" };
        match class.get_method_ci(magic_name) {
            Some(handler) => Self::Handler {
                handler: &handler.name,
                called,
            },
            None => self,
        }
    }

    /// The name of the method that runs.
    pub(crate) fn name(self) -> &'a str {
        match self {
            Self::Named(name) | Self::Virtual { name, .. } => name,
            Self::Handler { handler, .. } => handler,
        }
    }

    /// The arguments `method`, the method this is, receives from a call
    /// written with `text_args`.  A handler whose type no argument decides
    /// is not worth rewriting them for.
    pub(crate) fn handed_args<'t>(self, method: &MethodInfo, text_args: &'t str) -> Cow<'t, str> {
        match self {
            Self::Handler { called, .. } if type_depends_on_args(method) => {
                Cow::Owned(handler_arg_texts(called, &split_top_level_commas(text_args)).join(", "))
            }
            _ => Cow::Borrowed(text_args),
        }
    }

    /// The method on `class`, if it has it.
    pub(crate) fn on(self, class: &ClassInfo) -> Option<&MethodInfo> {
        match self {
            Self::Named(name) => class.get_method(name),
            Self::Handler { handler, .. } => class.get_method_ci(handler),
            Self::Virtual { name, is_static } => {
                virtual_methods_named(class, name).find(|m| m.is_static == is_static)
            }
        }
    }
}

impl<'a> From<&'a str> for CalledMethod<'a> {
    fn from(name: &'a str) -> Self {
        Self::Named(name)
    }
}

/// The arguments PHP hands `__call` / `__callStatic` for a call to `called`
/// written with `args`: the name, then the arguments as one array.  The
/// array is left out where the arguments are not known.
pub(super) fn handler_arg_texts(called: &str, args: &[&str]) -> Vec<String> {
    // `$object->$name()` names the method by a value.
    let name = if called.starts_with('$') {
        called.to_owned()
    } else {
        format!("'{called}'")
    };
    if matches!(args, [UNKNOWN_ARGS]) {
        return vec![name];
    }
    let mut array = String::from("[");
    for (idx, arg) in args.iter().enumerate() {
        if idx > 0 {
            array.push_str(", ");
        }
        match crate::call_args::split_named_text_arg(arg) {
            (Some(label), value) => {
                array.push('\'');
                array.push_str(label);
                array.push_str("' => ");
                array.push_str(value);
            }
            (None, value) => array.push_str(value),
        }
    }
    array.push(']');
    vec![name, array]
}

/// Whether the arguments of a call to `method` decide a conditional in what
/// it returns or leaves its object as.
fn type_depends_on_args(method: &MethodInfo) -> bool {
    method.conditional_return().is_some()
        || method
            .return_type
            .as_ref()
            .is_some_and(PhpType::contains_conditional)
        || method.self_out().is_some_and(PhpType::contains_conditional)
}

/// The virtual method of `class` that describes a call to `name` its own
/// declaration is hidden from, one of the call's own staticness first.
pub(super) fn virtual_method_for_call<'c>(
    class: &'c ClassInfo,
    name: &str,
    is_static: bool,
) -> Option<&'c MethodInfo> {
    virtual_methods_named(class, name)
        .find(|m| m.is_static == is_static)
        .or_else(|| virtual_methods_named(class, name).next())
}

fn virtual_methods_named<'c>(
    class: &'c ClassInfo,
    name: &str,
) -> impl Iterator<Item = &'c MethodInfo> {
    class
        .methods
        .iter()
        .map(|m| &**m)
        .filter(move |m| m.is_virtual && m.name.eq_ignore_ascii_case(name))
}
