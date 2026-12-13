//! [`SymbolMap`], the per-file map of symbol spans, variable definition
//! sites and scopes, and its lookups.

use super::*;

// ─── Nested range index ─────────────────────────────────────────────────────

/// Ranges `(start, end)`, both inclusive, sorted by start and indexed so
/// the innermost one containing an offset is found without testing every
/// range in the file.
///
/// A long top-level script holds thousands of sibling blocks, and the
/// diagnostic pass asks for the innermost one at every member access, so
/// a linear scan here makes the pass quadratic in the file's length.
#[derive(Debug, Clone, Default)]
pub(crate) struct NestedRanges {
    ranges: Vec<(u32, u32)>,
    /// For each range, the index of the closest earlier range that ends
    /// after it does, or [`Self::NONE`].  A range that ends before an
    /// offset rules out every range between it and this one, since those
    /// all end no later than it.
    wider: Vec<u32>,
}

impl NestedRanges {
    const NONE: u32 = u32::MAX;

    pub(crate) fn new(mut ranges: Vec<(u32, u32)>) -> Self {
        ranges.sort_by_key(|r| r.0);
        let mut wider = Vec::with_capacity(ranges.len());
        for (i, &(_, end)) in ranges.iter().enumerate() {
            let mut candidate = i.checked_sub(1).map_or(Self::NONE, |p| p as u32);
            while candidate != Self::NONE && ranges[candidate as usize].1 <= end {
                candidate = wider[candidate as usize];
            }
            wider.push(candidate);
        }
        Self { ranges, wider }
    }

    /// The start of the range with the greatest start that contains
    /// `offset`, or `0` when none does.
    pub(crate) fn innermost_start(&self, offset: u32) -> u32 {
        let mut candidate = match self.ranges.partition_point(|r| r.0 <= offset) {
            0 => return 0,
            n => (n - 1) as u32,
        };
        while candidate != Self::NONE {
            let (start, end) = self.ranges[candidate as usize];
            if offset <= end {
                return start;
            }
            candidate = self.wider[candidate as usize];
        }
        0
    }

    /// Heap bytes held, for the memory audit.
    #[cfg(feature = "mem-audit")]
    pub(crate) fn heap_bytes(&self) -> usize {
        self.ranges.capacity() * size_of::<(u32, u32)>() + self.wider.capacity() * size_of::<u32>()
    }
}

impl std::ops::Deref for NestedRanges {
    type Target = [(u32, u32)];

    fn deref(&self) -> &Self::Target {
        &self.ranges
    }
}

impl<'a> IntoIterator for &'a NestedRanges {
    type Item = &'a (u32, u32);
    type IntoIter = std::slice::Iter<'a, (u32, u32)>;

    fn into_iter(self) -> Self::IntoIter {
        self.ranges.iter()
    }
}

// ─── Variable definition site structures ────────────────────────────────────

/// A variable definition site discovered during the AST walk.
///
/// Stored in `SymbolMap::var_defs`, sorted by `(scope_start, offset)`,
/// so that go-to-definition for `$var` can be answered entirely from
/// the precomputed map without any scanning at request time.
#[derive(Debug, Clone)]
pub(crate) struct VarDefSite {
    /// Byte offset of the `$var` token at the definition site.
    pub offset: u32,
    /// Variable name *without* `$` prefix.
    pub name: String,
    /// What kind of definition this is.
    pub kind: VarDefKind,
    /// Byte offset of the enclosing scope's opening brace (method body,
    /// function body, closure body) or `0` for top-level code.  Used to
    /// scope the backward search to the correct function/method.
    pub scope_start: u32,
    /// Byte offset from which this definition becomes "visible".
    ///
    /// For **assignments** (`$x = expr;`), this is the end of the
    /// statement — the RHS of an assignment still sees the *previous*
    /// definition of the variable, not the one being written.
    ///
    /// For **parameters**, **foreach**, **catch**, **static**, **global**,
    /// and **destructuring** definitions this equals `offset` (the
    /// definition is immediately visible).
    pub effective_from: u32,
    /// How many conditional nesting levels deep this definition is
    /// (if/else, switch, while, etc.) relative to the enclosing scope.
    /// Top-level statements in the function body have depth 0.
    /// Used to prefer outer-scope definitions over conditional ones.
    pub nesting_depth: u16,
    /// End byte offset of the innermost conditional block containing
    /// this definition.  When the cursor is past this offset, this
    /// definition should not override a shallower one.  `u32::MAX`
    /// for top-level (depth 0) definitions.
    pub block_end: u32,
}

impl VarDefSite {
    /// `[start, end)` of the `$name` token this definition declares.
    pub(crate) fn token_range(&self) -> (u32, u32) {
        (self.offset, self.offset + 1 + self.name.len() as u32)
    }
}

/// A closure or arrow function passed as an argument to a callable-typed
/// parameter.  Used by inlay hints to show:
/// - **Parameter type hints** for untyped closure parameters when the type
///   can be inferred from the enclosing callable signature.
/// - **Return type hints** when the closure lacks an explicit return type
///   and the callable signature specifies one.
#[derive(Debug, Clone)]
pub(crate) struct UntypedClosureSite {
    /// The call expression string of the parent call (same format as
    /// `CallSite::call_expression`).
    pub parent_call_expression: String,
    /// 0-based index of the closure argument within the parent call's
    /// argument list.
    pub arg_index_in_parent: usize,
    /// Byte offset of the closing `)` of the closure's parameter list.
    /// Used to place the return type hint.  `None` when the closure
    /// already has an explicit return type declaration.
    pub close_paren_offset: Option<u32>,
    /// Untyped parameters: `(param_index, param_variable_offset)`.
    /// Only parameters that lack a native type hint are included.
    pub untyped_params: Vec<(usize, u32)>,
}

/// The kind of variable definition site.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum VarDefKind {
    Assignment,
    /// Compound assignment (`+=`, `-=`, `.=`, `??=`, etc.).  Semantically
    /// the variable is modified in place rather than rebound to a
    /// completely different value, so it does not start a new
    /// definition region.
    CompoundAssignment,
    Parameter,
    Property,
    Foreach,
    Catch,
    StaticDecl,
    GlobalDecl,
    ArrayDestructuring,
    ListDestructuring,
    ClosureCapture,
    /// A `@param $varName` mention in a docblock.  Not a real variable
    /// definition, but recorded so that `find_variable_scope` can map
    /// the pre-body offset to the correct function body scope for
    /// rename and find-references.
    DocblockParam,
    /// A `@var Type $varName` mention in an inline docblock.  Recorded
    /// so that the forward walker picks up the type annotation as a
    /// variable definition site.
    DocblockVar,
    /// An `unset($var)` call.  Recorded so that variable completion can
    /// suppress the variable after the unset point.
    Unset,
}

/// Per-file symbol location index.
///
/// The `spans` vec is sorted by `start` offset.  Gaps between spans
/// represent non-navigable regions (whitespace, operators, string
/// literal interiors, comment interiors, numeric literals, etc.).
/// When the cursor falls in a gap, the lookup returns `None`
/// immediately — no parsing, no text scanning.
#[derive(Debug, Clone, Default)]
pub(crate) struct SymbolMap {
    pub spans: Vec<SymbolSpan>,
    /// String-key spans gated by cross-file function/class membership.
    /// Empty for ordinary PHP files and never consulted by request handlers.
    #[cfg_attr(not(feature = "laravel"), expect(dead_code))]
    pub conditional_string_key_spans: Vec<ConditionalStringKeySpan>,
    /// Member-access span indices keyed by member name.
    ///
    /// This lets references/rename jump straight to relevant `->name` /
    /// `::name` spans without rescanning the full `spans` vec for each file.
    pub member_access_indices: crate::atom::AtomMap<Vec<usize>>,
    /// Named-argument label span indices keyed by label.
    ///
    /// The parallel of [`Self::member_access_indices`] for the labels a call
    /// writes (`name:` in `new Field(name: 1)`): a reference search for the
    /// parameter or promoted property a label names jumps to those spans
    /// instead of rescanning the file.
    pub named_argument_indices: crate::atom::AtomMap<Vec<usize>>,
    /// Variable definition sites, sorted by `(scope_start, offset)`.
    pub var_defs: Vec<VarDefSite>,
    /// Indices into [`Self::var_defs`] sorted by `(scope_start, name,
    /// offset)`, so the definitions of one variable in one scope are a
    /// contiguous run found by binary search.
    pub var_defs_by_name: Vec<u32>,
    /// Scope boundaries `(start_offset, end_offset)` for functions,
    /// methods, closures, and arrow functions.  Used by
    /// `find_enclosing_scope` to determine which scope the cursor is in.
    pub scopes: NestedRanges,
    /// Scope start offsets of arrow functions, sorted.  Arrow functions
    /// inherit the enclosing scope's variables (unlike closures which
    /// isolate their scope).  Used by variable name completion to walk up
    /// through arrow function boundaries while stopping at closure
    /// and function boundaries.
    pub arrow_fn_scopes: Vec<u32>,
    /// Body boundaries `(body_start_offset, body_end_offset)` for
    /// closures and arrow functions only.
    ///
    /// For closures, `body_start` is the opening `{` offset (same as
    /// the scope start).  For arrow functions, `body_start` is the
    /// `=>` token offset, which is later than the scope start (the
    /// `fn` keyword).
    ///
    /// Used by signature help to suppress the outer call's popup once
    /// the cursor has entered a closure or arrow function body that is
    /// itself an argument to the call.  Separate from `scopes` because
    /// variable resolution needs the full `fn`..`end` range for arrow
    /// function parameter lookups.
    pub body_scopes: Vec<(u32, u32)>,
    /// `(name token, body start)` of every named function-like in the file,
    /// sorted by name token.
    ///
    /// A parameter is written between its function's name and its body, and
    /// a closure in a parameter's default value declares parameters of its
    /// own in that same stretch, so the body's start offset is what binds a
    /// parameter to the function that declares it.  Closures and arrow
    /// functions, which have no name to be asked by, are left out.
    pub named_function_bodies: Vec<(u32, u32)>,
    /// Narrowing block boundaries `(start_offset, end_offset)` for
    /// if-body, elseif-body, else-body, match-arm, and switch-case
    /// blocks.  Sorted by start offset.
    ///
    /// Used by the diagnostic subject cache to determine whether two
    /// variable accesses are in the same narrowing context.  Accesses
    /// in the same block get the same instanceof narrowing applied and
    /// can share a cache entry, while accesses in different blocks
    /// (e.g. different if/else branches) may resolve to different types
    /// and need independent entries.
    pub narrowing_blocks: NestedRanges,
    /// Offsets of `assert($var instanceof ...)` statements, sorted.
    ///
    /// These act as sequential narrowing boundaries: accesses before and
    /// after an assert-instanceof in the same flat statement list should
    /// get different diagnostic cache entries because the assert changes
    /// the variable's resolved type.  Unlike `narrowing_blocks` (which
    /// model block-scoped if/else branches), these are point boundaries
    /// in a linear statement sequence.
    pub assert_narrowing_offsets: Vec<u32>,
    /// Template parameter definition sites from `@template` docblock tags,
    /// sorted by `name_offset`.  Used to resolve template parameter names
    /// (e.g. `TKey`, `TModel`) that appear in docblock types but are not
    /// actual class names.
    pub template_defs: Vec<TemplateParamDef>,
    /// Call expression sites, sorted by `args_start`.
    /// Used by signature help to find the innermost call containing the
    /// cursor and to compute the active parameter index from AST data.
    pub call_sites: CallSites,
    /// `(start, args_start)` of every call written as a statement of its
    /// own, whose result is therefore thrown away, sorted by `args_start`.
    /// A call cast to `(void)`, or used in any other way, is not one of
    /// these.
    pub discarded_calls: Vec<(u32, u32)>,
    /// `(start, args_start)` of every function, method, and static method
    /// call whose value something reads, sorted by `args_start`.  A call is left out when its
    /// value goes nowhere: a call statement, a call cast to `(void)`, the
    /// right-hand side of `&&`, `||`, `and`, `or` or `??` and a branch of
    /// a ternary or `match` whose own value goes nowhere, a `for` header
    /// expression whose value is dropped, and an arrow function's body.
    pub used_result_calls: Vec<(u32, u32)>,
    /// Breakable block boundaries `(start_offset, end_offset)` where
    /// `break` is valid (loops and `switch`).
    pub breakable_scopes: Vec<(u32, u32)>,
    /// Loop block boundaries `(start_offset, end_offset)` where
    /// `continue` is valid (`while`, `do/while`, `for`, `foreach`).
    pub loop_scopes: Vec<(u32, u32)>,
    /// Switch body boundaries `(start_offset, end_offset)` where
    /// `case` / `default` labels are valid.
    pub switch_scopes: Vec<(u32, u32)>,
    /// Ranges of static method bodies `(start_offset, end_offset)`.
    /// Sorted by start offset.  Used to determine whether `$this` is
    /// unavailable at a given cursor position without re-parsing the AST.
    #[cfg_attr(not(feature = "laravel"), expect(dead_code))]
    pub static_method_scopes: Vec<(u32, u32)>,
    /// Ranges of non-static (instance) method bodies `(start_offset,
    /// end_offset)`.  Used by variable name completion to determine
    /// whether `$this` is available at a given cursor position.
    pub instance_method_scopes: Vec<(u32, u32)>,
    /// Closures and arrow functions passed as arguments to callable-typed
    /// parameters.  Used by inlay hints to show inferred parameter types
    /// and return types from the enclosing callable signature.
    pub untyped_closure_sites: Vec<UntypedClosureSite>,
    /// String keys whose receiver only a type settles, sorted by `start`.
    ///
    /// Empty for all but the files that call a view factory, a mailable,
    /// or a Symfony container through something other than the spellings
    /// [`SymbolKind::StringKey`] is emitted for.
    pub typed_receiver_sites: Vec<TypedReceiverSite>,
    /// Literal comparisons whose receivers and columns must be confirmed
    /// as Eloquent morph type columns, sorted by `start`.
    pub morph_column_sites: Vec<MorphColumnSite>,
    /// The model argument of each gate check that named one, keyed back to
    /// its ability span by [`GateSubject::ability_start`].  Empty for every
    /// file that performs no authorization checks.
    #[cfg_attr(not(feature = "laravel"), expect(dead_code))]
    pub gate_subjects: Vec<GateSubject>,
    /// The Messenger handlers the file's `#[AsMessageHandler]` attributes
    /// register.  Empty for every file that declares none.
    pub messenger_handlers: Vec<MessengerHandlerSite>,
    /// The event subscriptions the file's subscribers key by a class
    /// constant, in the order each subscriber's map is read.  Empty for
    /// every file that has none.
    pub event_constant_keys: Vec<EventConstantKey>,
    /// The event subscriptions whose value lists other than one listener
    /// (`[['onEvent', 10], ['onOther']]`), by where their key starts, with
    /// how many it lists.  Every other subscription names one.
    pub event_listener_lists: Vec<(u32, u32)>,
    /// The Twig filters and functions the file declares, in source order.
    /// Empty for every file that declares none.
    pub twig_callables: Vec<TwigCallableSite>,
    /// The variables the file's renders hand the Twig templates they
    /// render, in source order.  Empty for every file that renders none.
    pub twig_contexts: Vec<TwigContextSite>,
    /// The classes, aliases, and values the file's service and container
    /// parameter declarations give, sorted by `start`.  Empty for every file
    /// that declares none.
    pub container_values: Vec<ContainerValueSite>,
    /// The services the file's declarations say decorate another, in
    /// source order.  Empty for every file that declares none.
    pub service_decorations: Vec<ServiceDecoration>,
    /// The entity types the file's entity classes declare, sorted by
    /// `start`.  Empty for every file that declares none.
    pub entity_types: Vec<EntityTypeSite>,
    /// What the file declares about Drupal entity fields.  Boxed, since
    /// nearly every file declares nothing.
    pub drupal_fields: Option<Box<DrupalFieldSites>>,
    /// The classes the file's Drupal plugin declarations are written on,
    /// sorted by `start`.  Empty for every file that declares none.
    pub drupal_plugin_classes: Vec<PluginClassSite>,
    /// The plugin types the file's plugin managers declare.  Empty for
    /// every file that declares none.
    pub drupal_plugin_managers: Vec<PluginManagerSite>,
    /// The IDs the attributes and annotations of the file's classes in a
    /// `Drupal\` namespace give them, sorted by `start`: the plugins among
    /// them are told apart by the plugin types (see `drupal::plugins`).
    pub drupal_plugins: Vec<PluginDeclarationSite>,
    /// The code the file runs only when a module is installed, by a
    /// `moduleExists('m')` check (see [`ModuleGuard`]).  Empty for every
    /// file that checks none.
    pub drupal_module_guards: Vec<ModuleGuard>,
    /// The shapes of the Drupal route names the file's route builders give
    /// routes they build from parts, `*` for each part that is not
    /// written out (`search.view_*`).  Empty for every file that builds
    /// none.
    pub drupal_route_patterns: Vec<String>,
    /// The `Class::method` and `Class` names Drupal's attribute route
    /// discovery gives the file's controller routes besides their own,
    /// which no text of the file spells out.  Empty for every file that
    /// declares none.
    pub drupal_route_aliases: Vec<String>,
    /// The Drupal routes the file declares, in source order.  Empty for
    /// every file that declares none.
    pub drupal_routes: Vec<DrupalRouteSite>,
    /// What each Drupal hook implementation and invocation of the file is,
    /// sorted by `start`.  Empty for every file that has none.
    pub drupal_hooks: Vec<HookSite>,
    /// The invoking calls of the core methods that fire hooks under
    /// computed names.  Empty for every other file.
    pub drupal_computed_hooks: Vec<ComputedHookSite>,
    /// The callbacks the file's form and render arrays name under their
    /// callback keys, sorted by `start`.  Empty for every file that names
    /// none.
    pub drupal_callbacks: Vec<DrupalCallbackSite>,
    /// The routes the file declares, in source order.  Empty for every file
    /// that declares none.
    pub routes: Vec<RouteSite>,
    /// Method attributes whose URI argument may declare a Tempest route.
    /// Their classes are confirmed through the `Route` interface on lookup.
    pub tempest_routes: Box<[crate::tempest::routes::RouteAttribute]>,
    /// Sorted argument-list starts of calls to the resolved Tempest `uri()` helper.
    pub tempest_uri_calls: Box<[u32]>,
    /// The classes the file's Yii DI definitions bind and build, in source
    /// order.  Empty for every file that writes none.
    pub yii_definitions: Vec<YiiDefinitionSite>,
    /// The file's Yii DI definition arrays that build a known class, in
    /// source order.  Empty for every file that writes none.
    pub yii_definition_bodies: Vec<YiiDefinitionBody>,
    /// The relations the file's Yii Active Record calls name, in source
    /// order.  Empty for every file that names none.
    pub yii_relations: Vec<YiiRelationSite>,
    /// The file's `yiisoft/db` query chains that name tables or columns,
    /// each outer chain before the chains its arguments hold.  Empty for
    /// every file that writes none.
    pub yii_queries: Vec<YiiQuerySite>,
    /// The table and column names those chains write, chain by chain in
    /// the same order.
    pub yii_query_names: Vec<YiiQueryName>,
    /// The DQL identification variables the file's queries and query
    /// builders declare, with what each stands for.  Empty for every file
    /// that declares none.
    pub dql_aliases: Vec<DqlAliasSite>,
    /// Where the DQL the file's queries and query builders hold stops
    /// following the grammar, in source order.  Empty for every file whose
    /// DQL parses.
    pub dql_syntax_errors: Vec<DqlSyntaxSite>,
    /// The class names and fields the file's DQL writes, with the calls
    /// their meaning depends on.  Empty for every file whose DQL writes
    /// none.
    pub dql_spans: Vec<DqlSpanSite>,
    /// The DQL variables each method declares on a query builder it
    /// returns or is passed, for the callers that build a query on it.
    /// Empty for every file whose methods hand no builder on.
    pub dql_builder_methods: Vec<DqlBuilderMethod>,
    /// The DQL variables declared in each function body whose undeclared
    /// variables wait on what other methods declare.  Empty for every file
    /// with no such body.
    pub dql_bodies: Vec<DqlBody>,
    /// Each `getQuery()` call made on a query builder that other methods
    /// hand to the function body it is in, which keeps it to itself, for
    /// the variables those methods use and leave undeclared.  Empty for
    /// every file with no such call.
    pub dql_runs: Vec<DqlRun>,
    /// Whether the file declares a Twig loader of the project's own: a
    /// class that is one, or a service tagged `twig.loader`.  Such a loader
    /// can serve any template name, so no name can be told missing.
    pub declares_twig_loader: bool,
    /// Whether the file sets parameters every Yii view shares in a way that
    /// cannot be read (`setParameters($parameters)`), so that any name could
    /// be one of them.
    pub sets_unread_yii_view_parameters: bool,
    /// The Symfony routes the file loads from elsewhere, and the ones it
    /// declares in a way that cannot be read, including every route of a
    /// kernel that loads them itself or a router configured to load them
    /// from elsewhere.  Empty for every file that does neither.
    pub route_imports: Vec<RouteImport>,
    /// Byte length of the source text this map was extracted from, or
    /// `u32::MAX` for a file larger than 4 GiB (whose offsets do not fit
    /// in the `u32` fields above anyway).
    ///
    /// Every offset in this map indexes the exact text it was built from.
    /// The map is refreshed on a background task after each keystroke and
    /// is left untouched when a parse panics, so a request that reads
    /// it may get a map built from *older* text than the buffer
    /// it was handed.  See [`Self::matches_source`].
    pub source_len: u32,
    /// A hash of the source text, recorded only for a file open in the
    /// editor when it was parsed.  See [`Self::built_from`].
    pub source_hash: Option<u64>,
}

/// What a file declares about Drupal entity fields (see
/// [`crate::drupal::base_fields`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct DrupalFieldSites {
    /// The methods of the file's classes and traits that declare base
    /// fields.
    pub base_field_methods: Vec<BaseFieldMethodSite>,
    /// What the file's field item classes declare about their items.
    pub field_items: Vec<FieldItemSite>,
    /// The configurable field the file declares, when it is a field storage
    /// file.
    pub storage: Option<FieldStorageSite>,
}

impl DrupalFieldSites {
    /// The sites, unless there are none.
    pub(crate) fn boxed(self) -> Option<Box<Self>> {
        (!self.base_field_methods.is_empty()
            || !self.field_items.is_empty()
            || self.storage.is_some())
        .then(|| Box::new(self))
    }
}

impl SymbolMap {
    /// How many listeners the event subscription whose key starts at
    /// `start` names.
    pub(crate) fn event_listeners_at(&self, start: u32) -> usize {
        self.event_listener_lists
            .iter()
            .find(|(key, _)| *key == start)
            .map_or(1, |(_, listeners)| *listeners as usize)
    }

    /// Whether this map's offsets are valid indices into `content`.
    ///
    /// A length match means no text was inserted or removed since the map
    /// was built, so every offset still points at the same token.  Callers
    /// that turn map offsets into edits the editor will apply (linked
    /// editing, rename) **must** check this: converting stale offsets
    /// against a newer buffer yields ranges over unrelated code, and the
    /// editor has no way to tell that they are nonsense.
    ///
    /// Length alone is the right signal because only insertion and removal
    /// shift offsets.  A same-length replacement leaves every offset
    /// outside the replaced span correct, and callers validate the token
    /// text at each offset they use.  Hashing the content instead would
    /// mean an extra full pass over every file at index time for a
    /// vanishingly small gain.
    pub fn matches_source(&self, content: &str) -> bool {
        u32::try_from(content.len()).is_ok_and(|len| len == self.source_len)
    }

    /// The texts the map's call expressions and synthesised member-access
    /// subjects are slices of.  The rest are slices of the source itself.
    pub(crate) fn text_arenas(&self) -> impl Iterator<Item = &str> {
        let subjects = self.spans.iter().find_map(|span| match &span.kind {
            SymbolKind::MemberAccess {
                subject_text: SubjectText::Owned { text, .. },
                ..
            } => Some(&***text),
            _ => None,
        });
        std::iter::once(self.call_sites.text()).chain(subjects)
    }

    /// Pair this map with the content its offsets index into, or `None`
    /// when `content` is a different revision (see [`MappedSource`]).
    ///
    /// A consumer that cannot produce the matching text has nothing
    /// trustworthy to say about the file and should skip it rather than
    /// slice a span against text it does not describe.
    pub(crate) fn source<'a>(&self, content: &'a str) -> Option<MappedSource<'a>> {
        self.matches_source(content)
            .then_some(MappedSource(content))
    }

    /// The hash [`Self::source_hash`] records for `content`.
    pub(crate) fn hash_source(content: &str) -> u64 {
        use std::hash::Hasher;
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        hasher.write(content.as_bytes());
        hasher.finish()
    }

    /// Whether this map was built from exactly `content`, as far as can be
    /// told: `false` whenever no hash was recorded.
    ///
    /// Stricter than [`Self::matches_source`], which a same-length edit
    /// passes.  A diagnostic pass that keeps its results to build the next
    /// one on needs every offset it reported to describe `content`, not
    /// just the ones it happened to re-validate.  Only open files pay for
    /// the hash.
    pub(crate) fn built_from(&self, content: &str) -> bool {
        self.matches_source(content) && self.source_hash == Some(Self::hash_source(content))
    }

    /// Rebuild [`Self::member_access_indices`] and
    /// [`Self::named_argument_indices`] from [`Self::spans`].
    ///
    /// Both the extractor, which builds a map from scratch, and the
    /// string-key pass, which rewrites spans in place, have to keep the two
    /// in step with the spans they hold.
    pub(crate) fn rebuild_span_indices(&mut self) {
        self.member_access_indices.clear();
        self.named_argument_indices.clear();
        for (index, span) in self.spans.iter().enumerate() {
            match &span.kind {
                SymbolKind::MemberAccess { member_name, .. } => {
                    self.member_access_indices
                        .entry(*member_name)
                        .or_default()
                        .push(index);
                }
                SymbolKind::NamedArgument { name, .. }
                | SymbolKind::ServiceArgument { name, .. } => {
                    self.named_argument_indices
                        .entry(*name)
                        .or_default()
                        .push(index);
                }
                _ => {}
            }
        }
    }

    /// Indices into [`Self::spans`] for member accesses named `name`.
    pub fn member_access_indices(&self, name: &str) -> &[usize] {
        self.member_access_indices
            .get(&crate::atom::atom(name))
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Indices into [`Self::spans`] for named-argument labels written `name`.
    pub fn named_argument_indices(&self, name: &str) -> &[usize] {
        self.named_argument_indices
            .get(&crate::atom::atom(name))
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// The body scope start of the named function-like whose name token is at
    /// `name_offset`, `None` when this file declares no such function-like.
    fn named_function_body_start(&self, name_offset: u32) -> Option<u32> {
        let index = self
            .named_function_bodies
            .binary_search_by_key(&name_offset, |(offset, _)| *offset)
            .ok()?;
        Some(self.named_function_bodies[index].1)
    }

    /// The indices into [`Self::var_defs`] of every definition of `name` in
    /// the scope that opens at `scope_start`, in source order.
    ///
    /// `var_defs_by_name` is sorted by `(scope_start, name, offset)`, so the
    /// definitions of one name in one scope are one contiguous run, already
    /// ordered by offset: the binary search finds where it starts, and the
    /// run itself is read forward from there.
    fn var_def_run(&self, scope_start: u32, name: &str) -> &[u32] {
        let key = |index: &u32| {
            let def = &self.var_defs[*index as usize];
            (def.scope_start, def.name.as_str())
        };
        let first = self
            .var_defs_by_name
            .partition_point(|index| key(index) < (scope_start, name));
        let rest = &self.var_defs_by_name[first..];
        let len = rest
            .iter()
            .take_while(|index| key(index) == (scope_start, name))
            .count();
        &rest[..len]
    }

    /// The parameter named `name` (without its `$`) of the function whose body
    /// starts at `body_start`.
    ///
    /// PHP allows one parameter of a name per function-like, so the run of
    /// definitions of that name in that scope holds at most one.
    pub(crate) fn parameter_in_scope(&self, body_start: u32, name: &str) -> Option<&VarDefSite> {
        self.var_def_run(body_start, name)
            .iter()
            .map(|&index| &self.var_defs[index as usize])
            .find(|def| def.kind == VarDefKind::Parameter)
    }

    /// The parameter `name` of the function-like whose name token sits at
    /// `name_offset`, `None` when this file declares no such function-like or
    /// that one has no parameter of the name.
    ///
    /// A parameter is written between its function's name and that function's
    /// body, so the body's opening brace is what separates one function's
    /// parameter list from a closure written in a default value, or from the
    /// next function declared.  A body-less declaration — an interface or
    /// abstract method — opens no scope, so its parameters are the definitions
    /// of the top-level scope that follow its own name, the first of which is
    /// the one it declares.
    pub(crate) fn function_parameter_definition(
        &self,
        name_offset: u32,
        name: &str,
    ) -> Option<&VarDefSite> {
        if name_offset == 0 {
            return None;
        }
        let body_start = self.named_function_body_start(name_offset)?;
        if body_start != 0 {
            return self.parameter_in_scope(body_start, name);
        }
        self.var_def_run(0, name)
            .iter()
            .map(|&index| &self.var_defs[index as usize])
            .filter(|def| def.kind == VarDefKind::Parameter)
            .find(|def| def.offset > name_offset)
    }

    /// Whether the label at `span_index` is written at a call that constructs
    /// an object — `new C(...)`, or the attribute `#[C(...)]`, whose arguments
    /// the engine records as the same `new` call.
    ///
    /// Only such a call can name a property, because only its labels bind a
    /// constructor parameter, which is what promotion turns into a property.
    /// A search for a member can therefore skip the labels that are not these
    /// without resolving what they bind.
    pub(crate) fn label_constructs(&self, span_index: usize) -> bool {
        let Some(SymbolKind::NamedArgument {
            call_args_start, ..
        }) = self.spans.get(span_index).map(|span| &span.kind)
        else {
            return false;
        };
        self.call_sites
            .site_at(*call_args_start)
            .is_some_and(|site| site.call_expression.starts_with("new "))
    }

    /// The model a gate check named, for the ability span starting at
    /// `ability_start`.
    #[cfg(feature = "laravel")]
    pub fn gate_subject(&self, ability_start: u32) -> Option<&GateSubject> {
        self.gate_subjects
            .iter()
            .find(|subject| subject.ability_start == ability_start)
    }

    /// Find the symbol span (if any) that contains `offset`.
    ///
    /// Uses binary search on the sorted `spans` vec.  Returns `None`
    /// when the offset falls in a gap between spans (whitespace,
    /// string interior, comment interior, etc.).
    pub fn lookup(&self, offset: u32) -> Option<&SymbolSpan> {
        let idx = self.spans.partition_point(|s| s.start <= offset);
        if idx == 0 {
            return None;
        }
        let candidate = &self.spans[idx - 1];
        if offset < candidate.end {
            Some(candidate)
        } else {
            None
        }
    }

    /// The span whose extent is exactly `[start, end)`, if the map holds
    /// one.
    ///
    /// Unlike [`lookup`](Self::lookup), which answers "what is at this
    /// offset", this answers "is this range a symbol of its own".  A
    /// caller that holds the range of a sub-expression — the subject of a
    /// member access, say — uses it to find the span that sub-expression
    /// emitted for itself, and so learns what it is without the file's
    /// text.  Several spans can start at the same offset (a chain and its
    /// base both start where the base does), so the whole equal-start run
    /// is checked.
    pub(crate) fn span_covering_exactly(&self, start: u32, end: u32) -> Option<&SymbolSpan> {
        let first = self.spans.partition_point(|span| span.start < start);
        self.spans[first..]
            .iter()
            .take_while(|span| span.start == start)
            .find(|span| span.end == end)
    }

    /// Find the innermost scope that contains `offset`.
    ///
    /// Returns the `scope_start` (opening brace offset) of the innermost
    /// function/method/closure body that contains the cursor, or `0` when
    /// the cursor is in top-level code.
    pub fn find_enclosing_scope(&self, offset: u32) -> u32 {
        self.scopes.innermost_start(offset)
    }

    /// Whether the scope starting at `scope_start` is an arrow function's.
    pub fn is_arrow_fn_scope(&self, scope_start: u32) -> bool {
        self.arrow_fn_scopes.binary_search(&scope_start).is_ok()
    }

    /// The scope that declares the variable `var_name` used at `offset`.
    ///
    /// Starts from [`Self::find_variable_scope`] and walks outward until a
    /// scope defines the name, skipping the records that do not bind a new
    /// variable (a closure's `use` capture, an `unset`, a compound
    /// assignment, an inline `@var`), so a use inside an arrow function or
    /// a capturing closure reaches the outer declaration.  A use no scope
    /// defines stays in the scope it was found in.
    pub(crate) fn declaring_variable_scope(&self, var_name: &str, offset: u32) -> u32 {
        let scope_start = self.find_variable_scope(var_name, offset);
        let mut cur = scope_start;
        while cur != 0 {
            let has_def = self.var_def_run(cur, var_name).iter().any(|&index| {
                !matches!(
                    self.var_defs[index as usize].kind,
                    VarDefKind::ClosureCapture
                        | VarDefKind::Unset
                        | VarDefKind::CompoundAssignment
                        | VarDefKind::DocblockVar
                        | VarDefKind::Property
                )
            });
            if has_def {
                return cur;
            }
            let parent = self.find_enclosing_scope(cur.saturating_sub(1));
            if parent == cur {
                break;
            }
            cur = parent;
        }
        scope_start
    }

    /// The name token offset of the named function-like that declares the
    /// parameter `def`, `None` when it is a closure's or an arrow function's.
    ///
    /// A parameter list holds no named declaration, so the function-like
    /// whose name most closely precedes the parameter is the only candidate,
    /// and it owns the parameter when its body is the parameter's scope.
    pub(crate) fn named_function_of_parameter(&self, def: &VarDefSite) -> Option<u32> {
        let index = self
            .named_function_bodies
            .partition_point(|(name_offset, _)| *name_offset < def.offset)
            .checked_sub(1)?;
        let (name_offset, body_start) = self.named_function_bodies[index];
        (body_start == def.scope_start).then_some(name_offset)
    }

    /// The parameter a variable use at `cursor_offset` reads, as the
    /// `VarDefSite` that declares it, `None` when the variable it reads is
    /// not a function-like's parameter.
    ///
    /// The variable is the one [`Self::declaring_variable_scope`] finds, so
    /// a closure that assigns a variable of the same name without capturing
    /// it holds a variable of its own.  A use in the top-level scope reads no
    /// parameter, even though a body-less declaration's parameters are
    /// recorded there; those are reached from their own token.
    pub(crate) fn enclosing_parameter_for_use(
        &self,
        var_name: &str,
        cursor_offset: u32,
    ) -> Option<&VarDefSite> {
        // The cursor on a parameter's own token, which is the only way to
        // reach the parameter of a body-less declaration.
        if let Some(def) = self.var_defs.iter().find(|def| {
            def.kind == VarDefKind::Parameter
                && def.name == var_name
                && (def.offset..def.token_range().1).contains(&cursor_offset)
        }) {
            return Some(def);
        }
        match self.declaring_variable_scope(var_name, cursor_offset) {
            0 => None,
            scope => self.parameter_in_scope(scope, var_name),
        }
    }

    /// Determine the effective scope for a variable reference at `offset`.
    ///
    /// For most variable spans this is the same as
    /// [`find_enclosing_scope`].  However, **parameters** and
    /// **docblock `@param $var` mentions** sit physically before the
    /// opening `{` of the function/method/closure body, so
    /// `find_enclosing_scope` returns the *parent* scope for them.
    ///
    /// This method detects those cases and returns the correct body
    /// scope instead:
    ///
    /// 1. If `offset` is on a `VarDefSite` with `VarDefKind::Parameter`,
    ///    return that definition's `scope_start`.
    /// 2. Otherwise, if `offset` is before a scope boundary and there is
    ///    a parameter `VarDefSite` for `var_name` whose `scope_start` is
    ///    the next scope after `offset`, return that scope.  This covers
    ///    docblock `@param` variable tokens that precede the parameter
    ///    list.
    /// 3. Otherwise, fall back to `find_enclosing_scope`.
    pub fn find_variable_scope(&self, var_name: &str, offset: u32) -> u32 {
        // Case 1: cursor is directly on a parameter or docblock @param
        // definition token.  Both sit physically before the body `{`,
        // but their `VarDefSite.scope_start` points to the correct
        // body scope.
        if let Some(def) = self.var_defs.iter().find(|d| {
            d.name == var_name
                && (d.kind == VarDefKind::Parameter || d.kind == VarDefKind::DocblockParam)
                && offset >= d.offset
                && offset < d.offset + 1 + d.name.len() as u32
        }) {
            return def.scope_start;
        }

        self.find_enclosing_scope(offset)
    }

    /// Find the innermost narrowing block (if/elseif/else body, match
    /// arm, switch case) that contains `offset`.
    ///
    /// Returns the block's start offset, or `0` when the offset is not
    /// inside any narrowing block.  Two variable accesses that return
    /// the same value from this method will have identical instanceof
    /// narrowing applied and can safely share a diagnostic cache entry.
    pub fn find_narrowing_block(&self, offset: u32) -> u32 {
        self.narrowing_blocks.innermost_start(offset)
    }

    /// Find the offset of the last `assert($var instanceof …)` statement
    /// that precedes `offset`, or `0` if there is none.
    ///
    /// This is used as a cache discriminator: accesses before and after
    /// an assert-instanceof in the same flat statement list must get
    /// separate cache entries because the assert changes the variable's
    /// resolved type.
    pub fn find_preceding_assert_offset(&self, offset: u32) -> u32 {
        // `assert_narrowing_offsets` is sorted, so binary search for
        // the last element that is strictly less than `offset`.
        match self
            .assert_narrowing_offsets
            .partition_point(|&o| o < offset)
        {
            0 => 0,
            i => self.assert_narrowing_offsets[i - 1],
        }
    }

    /// Find the `@template` definition for a template parameter name at
    /// the given cursor offset.
    ///
    /// Returns the closest (most specific) `TemplateParamDef` whose scope
    /// covers `cursor_offset` and whose name matches.  Method-level
    /// template params are preferred over class-level ones because their
    /// `scope_start` is larger (they are defined later in the file).
    pub fn find_template_def(&self, name: &str, cursor_offset: u32) -> Option<&TemplateParamDef> {
        // Iterate in reverse so that narrower / later-defined scopes
        // (method-level) are checked before broader ones (class-level).
        self.template_defs.iter().rev().find(|d| {
            d.name == name && cursor_offset >= d.scope_start && cursor_offset <= d.scope_end
        })
    }

    /// Find the most recent definition of `$var_name` before
    /// `cursor_offset` within the same scope.
    ///
    /// The caller should obtain `scope_start` via
    /// [`find_enclosing_scope`].
    pub fn find_var_definition(
        &self,
        var_name: &str,
        cursor_offset: u32,
        scope_start: u32,
    ) -> Option<&VarDefSite> {
        // Find all visible definitions for this variable in this scope.
        // Prefer the most recent one, but if a shallower (outer) definition
        // exists, prefer it over a deeper (conditional) one when the cursor
        // is outside the conditional block.
        let run = self
            .var_def_run(scope_start, var_name)
            .iter()
            .map(|&i| &self.var_defs[i as usize]);

        let mut best: Option<&VarDefSite> = None;
        for d in run {
            if d.effective_from > cursor_offset {
                continue;
            }
            match best {
                None => best = Some(d),
                Some(prev) => {
                    if d.nesting_depth <= prev.nesting_depth {
                        // Same or shallower depth: more recent wins.
                        best = Some(d);
                    } else if cursor_offset <= d.block_end {
                        // Deeper, but cursor is inside the block: use it.
                        best = Some(d);
                    }
                    // Deeper and cursor is past the block: keep prev.
                }
            }
        }
        best
    }

    /// Return the `effective_from` offset of the most recent definition
    /// of `$var_name` that is visible at `cursor_offset`, or `0` if no
    /// definition is found.
    ///
    /// This is used as a cache-key discriminator: two accesses to the
    /// same variable that fall under the same definition share a cache
    /// entry, but accesses before vs. after a reassignment get different
    /// entries.
    pub fn active_var_def_offset(&self, var_name: &str, cursor_offset: u32) -> u32 {
        let scope_start = self.find_enclosing_scope(cursor_offset);
        self.find_var_definition(var_name, cursor_offset, scope_start)
            .map(|d| d.effective_from)
            .unwrap_or(0)
    }

    /// Check whether `cursor_offset` is physically sitting on a variable
    /// definition token (the `$var` token of an assignment LHS, parameter,
    /// foreach binding, etc.).
    ///
    /// This is used to detect the "already at definition" case *before*
    /// the `effective_from`-based lookup, because the assignment LHS token
    /// exists at the definition site even though the definition hasn't
    /// "taken effect" yet (its `effective_from` is past the cursor).
    pub fn is_at_var_definition(&self, var_name: &str, cursor_offset: u32) -> bool {
        self.var_def_kind_at(var_name, cursor_offset).is_some()
    }

    /// If the cursor is physically on a variable definition token, return
    /// the [`VarDefKind`] of that definition.
    ///
    /// This is a more informative variant of [`is_at_var_definition`] that
    /// lets the caller decide how to handle different definition kinds
    /// (e.g. skip type-hint navigation for parameters and catch variables).
    pub fn var_def_kind_at(&self, var_name: &str, cursor_offset: u32) -> Option<&VarDefKind> {
        self.var_def_at(var_name, cursor_offset).map(|d| &d.kind)
    }

    /// If the cursor is physically on a variable definition token, return
    /// the full [`VarDefSite`].
    ///
    /// This is used by hover to retrieve the `effective_from` offset so
    /// that hovering on the `$` sign of `$x = new Foo()` uses a cursor
    /// offset that includes the assignment itself.
    pub fn var_def_at(&self, var_name: &str, cursor_offset: u32) -> Option<&VarDefSite> {
        // No scope check needed: if the cursor is physically within a
        // VarDefSite's `$var` token, it IS that definition — two different
        // definitions cannot occupy the same bytes.  This also correctly
        // handles parameters, which are physically before the opening
        // brace of the function body (outside `find_enclosing_scope`'s
        // range) but whose VarDefSite has scope_start set to that brace.
        self.var_defs.iter().find(|d| {
            d.name == var_name
                && cursor_offset >= d.offset
                && cursor_offset < d.offset + 1 + d.name.len() as u32
        })
    }

    /// Find the innermost call site whose argument list contains `offset`.
    ///
    /// `call_sites` is sorted by `args_start`.  We want the innermost
    /// (last) one whose range contains the cursor, so we iterate in
    /// reverse and return the first match.
    pub fn find_enclosing_call_site(&self, offset: u32) -> Option<CallSite<'_>> {
        self.call_sites
            .iter()
            .rev()
            .find(|cs| offset >= cs.args_start && offset <= cs.args_end)
    }

    /// Check whether `offset` is inside a closure or arrow-function body
    /// that is nested within a call's argument list.
    ///
    /// Returns `true` when there is a scope (closure/arrow-fn) whose
    /// opening boundary falls inside (`args_start`..`args_end`) and
    /// whose range contains `offset`.  In that case the cursor is
    /// writing code *inside* the closure body, not filling in arguments
    /// to the outer call.
    ///
    /// Used by signature help to suppress the outer call's popup once
    /// the user has entered a closure or arrow function body argument.
    pub fn is_inside_nested_scope_of_call(&self, offset: u32, call: CallSite<'_>) -> bool {
        self.body_scopes.iter().any(|&(body_start, body_end)| {
            body_start > call.args_start
                && body_start < call.args_end
                && offset >= body_start
                && offset <= body_end
        })
    }

    /// Whether `offset` is inside a function-like scope
    /// (function/method/closure/arrow function body).
    pub fn is_inside_function_like_scope(&self, offset: u32) -> bool {
        self.find_enclosing_scope(offset) != 0
    }

    /// Binary-search helper: check whether `offset` falls inside any
    /// `(start, end)` range in a vec sorted by start offset.
    fn offset_in_sorted_ranges(ranges: &[(u32, u32)], offset: u32) -> bool {
        // Find the first range whose start is past `offset`.
        let idx = ranges.partition_point(|&(start, _)| start <= offset);
        // Check all candidate ranges (those with start <= offset) from
        // the closest one backward.  Usually only one or two iterations
        // are needed since scopes are rarely deeply nested.
        ranges[..idx].iter().rev().any(|&(_, end)| offset <= end)
    }

    /// Whether `offset` is inside a breakable scope where `break` is valid.
    pub fn is_inside_breakable_scope(&self, offset: u32) -> bool {
        Self::offset_in_sorted_ranges(&self.breakable_scopes, offset)
    }

    /// Whether `offset` is inside a loop scope where `continue` is valid.
    pub fn is_inside_loop_scope(&self, offset: u32) -> bool {
        Self::offset_in_sorted_ranges(&self.loop_scopes, offset)
    }

    /// Whether `offset` is inside a switch scope where `case/default`
    /// labels are valid.
    pub fn is_inside_switch_scope(&self, offset: u32) -> bool {
        Self::offset_in_sorted_ranges(&self.switch_scopes, offset)
    }

    /// Returns `true` when `offset` falls inside a `static` method body.
    #[cfg(feature = "laravel")]
    pub fn is_in_static_method(&self, offset: u32) -> bool {
        Self::offset_in_sorted_ranges(&self.static_method_scopes, offset)
    }
}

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
    /// are known (see [`SymbolMap::dql_bodies`]).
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
    /// [`SymbolMap::dql_bodies`]).
    pub body: u32,
    /// The calls of other methods that create or are handed the builder.
    pub requires: Box<[DqlProvider]>,
}

impl SymbolMap {
    /// Whether the file's DQL names a class, a field or a variable, whose
    /// meaning depends on its calls being Doctrine ORM's.
    pub(crate) fn has_dql_names(&self) -> bool {
        !self.dql_spans.is_empty() || !self.dql_aliases.is_empty()
    }

    /// What the DQL variable `alias` stands for at `offset`, as a subject
    /// text.
    pub(crate) fn dql_alias_subject(&self, alias: &str, offset: u32) -> Option<&str> {
        self.dql_aliases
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
        self.dql_builder_methods
            .iter()
            .find(|method| method.name_offset == name_offset && method.slot == slot)
    }

    /// The DQL variables the function body starting at `start` declares.
    pub(crate) fn dql_body(&self, start: u32) -> Option<&DqlBody> {
        self.dql_bodies.iter().find(|body| body.start == start)
    }
}
