//! Which of a class's methods a call runs, where a name alone does not say.

use crate::types::{ClassInfo, MethodInfo};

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

    pub(crate) fn name(self) -> &'a str {
        match self {
            Self::Named(name) | Self::Virtual { name, .. } => name,
        }
    }

    /// The method on `class`, if it has it.
    pub(crate) fn on(self, class: &ClassInfo) -> Option<&MethodInfo> {
        match self {
            Self::Named(name) => class.get_method(name),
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
