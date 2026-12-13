//! What the extraction walk records of a file's Doctrine code: the DQL
//! its queries and query builders hold, and the field names its
//! repository calls take.

pub(crate) mod dql;
pub(crate) mod fields;

use crate::doctrine::sites::{
    DqlAliasSite, DqlBody, DqlBuilderMethod, DqlRun, DqlSpanSite, DqlSyntaxSite, FileFacts,
};

/// What the walk keeps for Doctrine while it reads a file.
pub(crate) struct ExtractionState<'a> {
    /// Whether the project uses Doctrine, which gates reading DQL.
    pub(crate) enabled: bool,
    /// The DQL variables and fields read so far.
    pub(crate) pending: dql::DqlPending<'a>,
    /// The DQL variables settled once the file is read.
    pub(crate) aliases: Vec<DqlAliasSite>,
    /// Where the DQL the file holds stops following the grammar.
    pub(crate) syntax_errors: Vec<DqlSyntaxSite>,
    /// DQL class names and fields, and the calls their meaning depends on.
    pub(crate) spans: Vec<DqlSpanSite>,
    /// What each method declares on the builders it hands on.
    pub(crate) builder_methods: Vec<DqlBuilderMethod>,
    /// The DQL variables declared in each body whose undeclared variables
    /// wait on other methods.
    pub(crate) bodies: Vec<DqlBody>,
    /// The `getQuery()` calls made on builders other methods hand on.
    pub(crate) runs: Vec<DqlRun>,
}

impl ExtractionState<'_> {
    pub(crate) fn new(enabled: bool) -> Self {
        Self {
            enabled,
            pending: Default::default(),
            aliases: Vec::new(),
            syntax_errors: Vec::new(),
            spans: Vec::new(),
            builder_methods: Vec::new(),
            bodies: Vec::new(),
            runs: Vec::new(),
        }
    }

    /// What the file records for Doctrine, once the walk is done.
    pub(crate) fn finish(self) -> FileFacts {
        FileFacts {
            aliases: self.aliases,
            syntax_errors: self.syntax_errors,
            spans: self.spans,
            builder_methods: self.builder_methods,
            bodies: self.bodies,
            runs: self.runs,
        }
    }
}
