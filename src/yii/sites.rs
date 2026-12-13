//! What a file's symbol map records for Yii: the classes its DI
//! definitions build, the relations and queries its Active Record and
//! `yiisoft/db` calls name, and whether it shares view parameters in a way
//! that cannot be read.

use crate::atom::Atom;

/// What a file's symbol map records for Yii.
#[derive(Debug, Clone, Default)]
pub(crate) struct FileFacts {
    /// The classes the file's DI definitions bind and build, in source
    /// order.
    pub(crate) definitions: Vec<YiiDefinitionSite>,
    /// The file's DI definition arrays that build a known class.
    pub(crate) definition_bodies: Vec<YiiDefinitionBody>,
    /// The relations the file's Active Record calls name.
    pub(crate) relations: Vec<YiiRelationSite>,
    /// The `yiisoft/db` query chains the file writes, and the table and
    /// column names they write.
    pub(crate) queries: Vec<YiiQuerySite>,
    pub(crate) query_names: Vec<YiiQueryName>,
    /// Whether the file sets parameters every view shares in a way that
    /// cannot be read.
    pub(crate) sets_unread_view_parameters: bool,
}

impl FileFacts {
    /// Whether the file writes a DI definition.
    pub(crate) fn writes_definitions(&self) -> bool {
        !self.definitions.is_empty()
    }

    /// Whether the file sets parameters every view shares in a way that
    /// cannot be read.
    pub(crate) fn sets_unread_view_parameters(&self) -> bool {
        self.sets_unread_view_parameters
    }

    /// The bytes the facts hold on the heap.
    #[cfg(feature = "mem-audit")]
    pub(crate) fn heap_bytes(&self) -> usize {
        use std::mem::size_of;
        self.definitions.capacity() * size_of::<YiiDefinitionSite>()
            + self.definition_bodies.capacity() * size_of::<YiiDefinitionBody>()
            + self.relations.capacity() * size_of::<YiiRelationSite>()
            + self
                .relations
                .iter()
                .map(|site| site.subject.heap_bytes())
                .sum::<usize>()
            + self.queries.capacity() * size_of::<YiiQuerySite>()
            + self
                .queries
                .iter()
                .map(|site| {
                    site.subject.heap_bytes() + site.tables.capacity() * size_of::<YiiQueryTable>()
                })
                .sum::<usize>()
            + self.query_names.capacity() * size_of::<YiiQueryName>()
    }
}

/// A class a Yii DI definition names: the ID a definition is keyed by
/// (`MailerInterface::class => …`), or the class it builds
/// (`'class' => Mailer::class`).  The range is that of the class's name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct YiiDefinitionSite {
    pub start: u32,
    pub end: u32,
    /// The class, fully qualified, without the leading `\`.
    pub class: Atom,
}

/// A Yii DI definition array whose keys configure the class it builds,
/// kept so its keys and values can be checked against that class.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct YiiDefinitionBody {
    /// Where the array literal starts.
    pub start: u32,
    /// The class the definition builds, fully qualified, without the
    /// leading `\`.
    pub class: Atom,
}

/// A relation a Yii Active Record call names: `'author'` in
/// `$post->relation('author')` or `Post::query()->with('author')`, or one
/// segment of a path of them, `'author.profile'` (see
/// [`crate::yii::active_record`]).
///
/// Kept beside the spans rather than in them, since a relation is not a
/// member of the record: what declares it is an arm of the record's
/// `relationQuery()` or a `get{Name}Query()` method.
#[derive(Debug, Clone)]
pub(crate) struct YiiRelationSite {
    /// The byte range of the relation's name.
    pub start: u32,
    pub end: u32,
    /// The call's receiver: a record, or a query for one.
    pub subject: crate::symbol_map::SubjectText,
    /// Whether the receiver is a query, whose record the path starts from.
    pub on_query: bool,
    /// The relations before this one in its path, joined with `.`, which
    /// lead from the receiver's record to the one this is a relation of.
    /// Empty for the first.
    pub path: Atom,
}

/// A `yiisoft/db` query chain that names tables or columns (see
/// [`crate::yii::queries`]): `$query->from('post p')->where(['p.id' => 1])`.
#[derive(Debug, Clone)]
pub(crate) struct YiiQuerySite {
    /// The byte range of the whole chain, which completion finds the query
    /// it is typing in by.
    pub start: u32,
    pub end: u32,
    /// The receiver of the chain's first call that takes a table or a
    /// column: a query, or an Active Record query for a record.
    pub subject: crate::symbol_map::SubjectText,
    /// The tables `from()` and the joins name, in the order they are named.
    pub tables: Vec<YiiQueryTable>,
    /// Whether the chain sets its `FROM`, which replaces the table of the
    /// record an Active Record query is for.
    pub sets_from: bool,
    /// The alias an Active Record query's `alias()` gives the record's
    /// table.
    pub alias: Option<Atom>,
    /// Whether the chain takes rows from a table it does not name (a
    /// subquery, an expression, a relation `joinWith()` joins), so that a
    /// column not qualified by a table may be one of its columns.
    pub open: bool,
}

/// A table a `yiisoft/db` query reads from or joins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct YiiQueryTable {
    pub name: YiiTableName,
    /// The alias the query gives it (`p` in `'post p'`).
    pub alias: Option<Atom>,
}

/// How a query writes a table's name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum YiiTableName {
    /// As a string, without the `{{%…}}` that marks the table prefix.
    Literal(Atom),
    /// As a class constant that holds it (`Table::POST`): the class, fully
    /// qualified, and the constant.
    Constant { class: Atom, constant: Atom },
}

/// A table or column name a `yiisoft/db` query writes as a string.
#[derive(Debug, Clone)]
pub(crate) struct YiiQueryName {
    /// The byte range of the name, without the table qualifying a column.
    pub start: u32,
    pub end: u32,
    /// The query, as an index into [`SymbolMap::yii_queries`].
    ///
    /// [`SymbolMap::yii_queries`]: crate::symbol_map::SymbolMap::yii_queries
    pub query: u32,
    pub kind: YiiQueryNameKind,
}

/// What a [`YiiQueryName`] names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum YiiQueryNameKind {
    /// A table, in `from()` or a join.
    Table,
    /// A column, with the alias or table qualifying it (`p` in
    /// `'p.status'`).
    Column { qualifier: Option<Atom> },
}

// ─── Routes ─────────────────────────────────────────────────────────────────
