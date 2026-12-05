//! The magic accessors of Magento's data objects.
//!
//! `DataObject::__call()` answers any method whose name starts with `get`,
//! `set`, `uns`, or `has`, reading, writing, removing, or testing the data
//! key the rest of the name spells, and throws for any other name.  The
//! setters and unsetters return the object, and `has*()` a `bool`; what a
//! getter returns is declared nowhere, so it stays the `mixed` `__call`
//! declares.  `SessionManager::__call()` forwards the same four prefixes to
//! its storage, a data object, and hands back the session where the
//! storage returns itself.
//!
//! A class that declares its own `__call` answers its own way, so these
//! rules hold only where one of those two declarations is the `__call` a
//! call runs.

use crate::atom::atom;
use crate::class_lookup::ResolvedClassLoader;
use crate::php_type::PhpType;
use crate::types::ClassInfo;

/// The classes whose `__call` answers the magic accessors.
const ACCESSOR_HANDLERS: &[&str] = &[
    "Magento\\Framework\\DataObject",
    "Magento\\Framework\\Session\\SessionManager",
];

/// What a magic accessor does with its data key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Accessor {
    Get,
    Set,
    Unset,
    Has,
}

impl Accessor {
    /// The accessor a call to `method` is.  `__call` compares the first
    /// three characters as written, so `GetName()` is none of them.
    pub(crate) fn of(method: &str) -> Option<Self> {
        Some(match method.get(..3)? {
            "get" => Self::Get,
            "set" => Self::Set,
            "uns" => Self::Unset,
            "has" => Self::Has,
            _ => return None,
        })
    }

    /// What the accessor returns, `None` for a getter, which returns the
    /// `mixed` `__call` declares.
    fn return_type(self) -> Option<PhpType> {
        match self {
            Self::Get => None,
            Self::Set | Self::Unset => Some(PhpType::named(atom("static"))),
            Self::Has => Some(PhpType::bool()),
        }
    }
}

/// Whether a call on `class` to a method it does not declare runs the
/// `__call` of a data object or of a session manager.
pub(crate) fn answers_magic_accessors(
    class: &ClassInfo,
    class_loader: &ResolvedClassLoader<'_>,
) -> bool {
    crate::inheritance::magic_method_declarer(class, "__call", class_loader)
        .is_some_and(|declaring| ACCESSOR_HANDLERS.contains(&declaring.fqn().as_str()))
}

/// The type a call to `method`, which `class` does not declare, returns
/// through a magic accessor: `static` for a setter or an unsetter, `bool`
/// for `has*()`.  `None` for a getter, for a name no accessor answers, and
/// when `class`'s `__call` is not the data object's.
pub(crate) fn magic_accessor_return_type(
    class: &ClassInfo,
    method: &str,
    class_loader: &ResolvedClassLoader<'_>,
) -> Option<PhpType> {
    let ty = Accessor::of(method)?.return_type()?;
    answers_magic_accessors(class, class_loader).then_some(ty)
}

/// Whether the magic accessors' `__call` throws for a call to `method` on
/// `class`, a method `class` does not declare.
pub(crate) fn rejects_magic_call(
    class: &ClassInfo,
    method: &str,
    class_loader: &ResolvedClassLoader<'_>,
) -> bool {
    Accessor::of(method).is_none() && answers_magic_accessors(class, class_loader)
}
