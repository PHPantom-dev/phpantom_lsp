//! What a file's symbol map records for Doctrine: the DQL variables, class
//! names and fields its queries and query builders hold, and where its DQL
//! stops following the grammar.

/// A DQL identification variable a query or the query builder calls of a
/// function body declare, and what it stands for.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DqlAliasSite {
    /// Where the variable can be used: the query, or the function body.
    pub start: u32,
    pub end: u32,
    pub alias: crate::atom::Atom,
    /// The subject text of what the variable stands for: an entity class,
    /// or a repository whose entity it is.
    pub subject: Box<str>,
    /// The calls whose DQL declares the variable, and the variables it is
    /// joined from.
    pub calls: Box<[DqlCallRef]>,
}

/// Where a piece of DQL stops following the grammar, or uses a variable
/// nothing declares.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DqlSyntaxSite {
    /// The token the grammar does not allow, or the whole argument when
    /// the text ends too early or the token is not written out; or the
    /// variable.
    pub start: u32,
    pub end: u32,
    pub message: Box<str>,
    /// The diagnostic code the site is reported with.
    pub code: &'static str,
    /// Where the method name of the call that takes the DQL starts, or
    /// the class name of the `new` that does.
    pub call: u32,
    /// The class the call's receiver, or the object the `new` makes, must
    /// be for the DQL to be judged: a method of that name on anything else
    /// takes something else.
    pub receiver: &'static str,
    /// The calls of other methods that create or are handed the query
    /// builder the variable is used on.  The variable is undeclared only
    /// when each of them is known to declare what it declares, and the
    /// ones that declare the variable leave some path through the function
    /// body without it.
    pub requires: Box<[DqlProvider]>,
    /// Where the function body the variable is used in starts, when the
    /// paths through it are followed again once the calls in `requires`
    /// are known (see [`FileFacts::bodies`]).
    pub body: Option<u32>,
}

/// A PHP call that takes DQL: where its method name starts, or the class
/// name of the `new` that does, and the class its receiver, or the object
/// the `new` makes, must be for the text to be DQL.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DqlCallRef {
    pub call: u32,
    pub receiver: &'static str,
}

/// A class name or a field DQL text writes, with the calls whose DQL gives
/// it that meaning: the call that writes it and, for a field, the calls
/// declaring the variable it is read through.  DBAL's query builder shares
/// method names with the ORM's, so the span means what it says only where
/// each call is confirmed to be Doctrine ORM's.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DqlSpanSite {
    /// Where the span starts.
    pub start: u32,
    pub calls: Box<[DqlCallRef]>,
}

/// Where a method's query builder comes in or goes out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum DqlSlot {
    /// The builder the method returns.
    Returned,
    /// The builder passed as the argument at the index.
    Parameter(u32),
}

/// A call of another method that a query builder comes from or is passed
/// to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct DqlProvider {
    /// Where the method name of the call starts.
    pub call: u32,
    pub slot: DqlSlot,
}

/// The DQL variables a method declares on a query builder it creates and
/// returns, or is passed and keeps to itself.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DqlBuilderMethod {
    /// Where the method's name starts.
    pub name_offset: u32,
    pub slot: DqlSlot,
    /// The variables its own body declares.
    pub aliases: Box<[crate::atom::Atom]>,
    /// The variables its own body uses on the builder and leaves for the
    /// callers to declare, on some path through it.
    pub uses: Box<[crate::atom::Atom]>,
    /// The calls of other methods in its body that the builder comes from
    /// or is passed to, which declare variables on it too.
    pub requires: Box<[DqlProvider]>,
}

/// The DQL variables a function body's query builder calls declare, and
/// where, for following the paths through the body again once the other
/// methods it calls are known.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DqlBody {
    /// Where the body starts.
    pub start: u32,
    /// Where the method name of each declaring call starts, and the
    /// variable it declares.
    pub decls: Box<[(u32, crate::atom::Atom)]>,
}

/// A `getQuery()` call made on a query builder that other methods create
/// or are passed, where the variables those methods use on the builder
/// without declaring them must have been declared.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DqlRun {
    /// Where the method name of the call starts and ends.
    pub start: u32,
    pub end: u32,
    /// Where the function body the call is made in starts (see
    /// [`FileFacts::bodies`]).
    pub body: u32,
    /// The calls of other methods that create or are handed the builder.
    pub requires: Box<[DqlProvider]>,
}

impl FileFacts {
    /// The heap the facts hold, for the memory audit.
    #[cfg(feature = "mem-audit")]
    pub(crate) fn heap_bytes(&self) -> usize {
        use std::mem::size_of;
        let calls = |calls: &[DqlCallRef]| std::mem::size_of_val(calls);
        let providers = |requires: &[DqlProvider]| std::mem::size_of_val(requires);
        self.aliases.capacity() * size_of::<DqlAliasSite>()
            + self
                .aliases
                .iter()
                .map(|site| site.subject.len() + calls(&site.calls))
                .sum::<usize>()
            + self.syntax_errors.capacity() * size_of::<DqlSyntaxSite>()
            + self
                .syntax_errors
                .iter()
                .map(|site| site.message.len() + providers(&site.requires))
                .sum::<usize>()
            + self.spans.capacity() * size_of::<DqlSpanSite>()
            + self
                .spans
                .iter()
                .map(|site| calls(&site.calls))
                .sum::<usize>()
            + self.builder_methods.capacity() * size_of::<DqlBuilderMethod>()
            + self
                .builder_methods
                .iter()
                .map(|method| {
                    std::mem::size_of_val(&*method.aliases)
                        + std::mem::size_of_val(&*method.uses)
                        + providers(&method.requires)
                })
                .sum::<usize>()
            + self.bodies.capacity() * size_of::<DqlBody>()
            + self
                .bodies
                .iter()
                .map(|body| std::mem::size_of_val(&*body.decls))
                .sum::<usize>()
            + self.runs.capacity() * size_of::<DqlRun>()
            + self
                .runs
                .iter()
                .map(|run| providers(&run.requires))
                .sum::<usize>()
    }

    /// Whether the file's DQL names a class, a field or a variable, whose
    /// meaning depends on its calls being Doctrine ORM's.
    pub(crate) fn has_dql_names(&self) -> bool {
        !self.spans.is_empty() || !self.aliases.is_empty()
    }

    /// What the DQL variable `alias` stands for at `offset`, as a subject
    /// text.
    pub(crate) fn dql_alias_subject(&self, alias: &str, offset: u32) -> Option<&str> {
        self.aliases
            .iter()
            .filter(|site| site.start <= offset && offset <= site.end && site.alias == alias)
            .min_by_key(|site| site.end - site.start)
            .map(|site| &*site.subject)
    }

    /// What the method whose name starts at `name_offset` declares on the
    /// builder in `slot`, when it is known to declare nothing else.
    pub(crate) fn dql_builder_method(
        &self,
        name_offset: u32,
        slot: DqlSlot,
    ) -> Option<&DqlBuilderMethod> {
        self.builder_methods
            .iter()
            .find(|method| method.name_offset == name_offset && method.slot == slot)
    }

    /// The DQL variables the function body starting at `start` declares.
    pub(crate) fn dql_body(&self, start: u32) -> Option<&DqlBody> {
        self.bodies.iter().find(|body| body.start == start)
    }
}

/// What a file's symbol map records for Doctrine.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct FileFacts {
    /// The DQL identification variables the file's queries and query
    /// builders declare, with what each stands for.  Empty for every file
    /// that declares none.
    pub(crate) aliases: Vec<DqlAliasSite>,
    /// Where the DQL the file's queries and query builders hold stops
    /// following the grammar, in source order.  Empty for every file whose
    /// DQL parses.
    pub(crate) syntax_errors: Vec<DqlSyntaxSite>,
    /// The class names and fields the file's DQL writes, with the calls
    /// their meaning depends on.  Empty for every file whose DQL writes
    /// none.
    pub(crate) spans: Vec<DqlSpanSite>,
    /// The DQL variables each method declares on a query builder it
    /// returns or is passed, for the callers that build a query on it.
    /// Empty for every file whose methods hand no builder on.
    pub(crate) builder_methods: Vec<DqlBuilderMethod>,
    /// The DQL variables declared in each function body whose undeclared
    /// variables wait on what other methods declare.  Empty for every file
    /// with no such body.
    pub(crate) bodies: Vec<DqlBody>,
    /// Each `getQuery()` call made on a query builder that other methods
    /// hand to the function body it is in, which keeps it to itself, for
    /// the variables those methods use and leave undeclared.  Empty for
    /// every file with no such call.
    pub(crate) runs: Vec<DqlRun>,
}
