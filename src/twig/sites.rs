//! What a file's symbol map records for Twig: the filters and functions it
//! declares, and the variables its renders hand templates.

use crate::atom::Atom;
use crate::symbol_map::StringKeyKind;

/// What a file's symbol map records for Twig.
#[derive(Debug, Clone, Default)]
pub(crate) struct FileFacts {
    /// The Twig filters and functions the file declares, in source order.
    /// Empty for every file that declares none.
    pub(crate) callables: Vec<TwigCallableSite>,
    /// The variables the file's renders hand the Twig templates they
    /// render, in source order.  Empty for every file that renders none.
    pub(crate) contexts: Vec<TwigContextSite>,
}

impl FileFacts {
    #[cfg(feature = "mem-audit")]
    pub(crate) fn heap_bytes(&self) -> usize {
        self.callables.capacity() * size_of::<TwigCallableSite>()
            + self.contexts.capacity() * size_of::<TwigContextSite>()
            + self
                .contexts
                .iter()
                .map(|site| site.vars.capacity() * size_of::<TwigContextVar>())
                .sum::<usize>()
    }
}

/// A Twig filter or function an extension declares, and the PHP callable
/// behind it.
///
/// Kept beside the declaring [`SymbolKind::StringKey`] span, which only
/// holds the name: what a template's `|price` runs is a fact about the
/// declaration, read by the definition and hover of the name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TwigCallableSite {
    /// [`StringKeyKind::TwigFilter`] or [`StringKeyKind::TwigFunction`].
    pub kind: StringKeyKind,
    pub name: Atom,
    /// The byte range of the name, inside its quotes.
    pub start: u32,
    pub end: u32,
    pub target: TwigCallableTarget,
}

/// The PHP callable a Twig filter or function runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TwigCallableTarget {
    /// A method, of the class fully qualified.
    Method { class: Atom, method: Atom },
    /// A function, fully qualified.
    Function(Atom),
    /// A closure, or a callable that names nothing (a filter Twig compiles
    /// itself, such as `raw`).
    Inline,
}

/// The variables one render of a Twig template hands it: the keys of a
/// `render()`'s context array, of a templated email's `context()`, of
/// what a `#[Template]` action returns, or the `#` keys of a Drupal render
/// array, without the `#`.
///
/// Keyed by the template name it renders, whose span (or typed receiver
/// site, for a `render()` only its receiver's type confirms) starts at
/// [`Self::template_start`]; a render array's by the theme hook its
/// `#theme` names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TwigContextSite {
    pub template_start: u32,
    /// The names passed, each with the byte range it is written at.
    pub vars: Vec<TwigContextVar>,
    /// The byte range of a context no literal spells out (`render('…',
    /// $params)`), whose names only its type tells.
    pub shape: Option<(u32, u32)>,
}

/// One variable a [`TwigContextSite`] passes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TwigContextVar {
    pub name: Atom,
    pub start: u32,
    pub end: u32,
    pub value: TwigContextValue,
}

/// Where the value a [`TwigContextVar`] passes is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TwigContextValue {
    /// The expression spanning `start..end`.
    Expression { start: u32, end: u32 },
    /// The PHP variable of the same name, as it stands at `offset`: what a
    /// `compact()` copies, and an action's argument.
    Variable { offset: u32 },
}
