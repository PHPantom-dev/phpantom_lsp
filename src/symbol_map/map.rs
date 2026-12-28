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
    /// The accesses that text recorded as something else in [`Self::spans`]
    /// makes when it resolves to a class with the member:
    ///
    /// - each call of a value (`$action(1)`, `($this->action)(1)`), as the
    ///   access to `__invoke` it is when the value is an object.  The span
    ///   covers the value.
    /// - each unqualified `@see name()`, as the access to the documented
    ///   class's own member it is when the class has one
    ///   ([`DocblockMemberRef::SeeOwnMember`](super::DocblockMemberRef::SeeOwnMember)).
    ///
    /// Kept apart so that no lookup by position answers with one.
    pub implicit_accesses: Vec<SymbolSpan>,
    /// References gated by cross-file function/class membership.
    /// Empty for ordinary PHP files and never consulted by request handlers.
    #[cfg_attr(not(feature = "laravel"), expect(dead_code))]
    pub conditional_string_key_spans: Vec<ConditionalSpan>,
    /// The indices [`Self::access`] takes, keyed by member name.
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
    /// What the file records for Symfony.
    pub symfony: crate::symfony::FileFacts,
    /// What the file records for Twig.
    #[cfg_attr(not(feature = "twig"), allow(dead_code))]
    pub twig: crate::twig::FileFacts,
    /// What the file records for Drupal.
    pub drupal: crate::drupal::FileFacts,
    /// The routes the file declares, in source order.  Empty for every file
    /// that declares none.
    pub routes: Vec<RouteSite>,
    /// What the file records for Yii.
    pub yii: crate::yii::FileFacts,
    /// The Tempest route attributes and `uri()` calls the file holds.
    pub tempest_routes: crate::tempest::FileRoutes,
    /// What the file records for Doctrine.
    pub doctrine: crate::doctrine::FileFacts,
    /// Whether the file declares a Twig loader of the project's own: a
    /// class that is one, or a service tagged `twig.loader`.  Such a loader
    /// can serve any template name, so no name can be told missing.
    pub declares_twig_loader: bool,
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

impl SymbolMap {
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
        for (index, span) in self.spans.iter().chain(&self.implicit_accesses).enumerate() {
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

    /// The member access at `index`: one of [`Self::spans`], or past their
    /// end one of [`Self::implicit_accesses`].
    pub fn access(&self, index: usize) -> &SymbolSpan {
        match index.checked_sub(self.spans.len()) {
            Some(implicit) => &self.implicit_accesses[implicit],
            None => &self.spans[index],
        }
    }

    /// Whether `offset` is written in a closure or arrow function, the only
    /// code a call can bind to another class.
    pub(crate) fn is_in_closure(&self, offset: u32) -> bool {
        self.body_scopes
            .iter()
            .any(|&(start, end)| (start..=end).contains(&offset))
    }

    /// Whether a closure or arrow function accesses the member spelled
    /// `name`.
    pub(crate) fn accesses_in_closure(&self, name: &str) -> bool {
        self.member_access_indices(name)
            .iter()
            .any(|&index| self.is_in_closure(self.access(index).start))
    }

    /// Whether a closure or arrow function accesses any member.
    pub(crate) fn accesses_any_in_closure(&self) -> bool {
        !self.body_scopes.is_empty()
            && self
                .member_access_indices
                .values()
                .flatten()
                .any(|&index| self.is_in_closure(self.access(index).start))
    }

    /// Whether [`Self::access`] answers `index` with one of
    /// [`Self::implicit_accesses`], which only the class it resolves to
    /// makes a use of the member.
    pub fn is_implicit_access(&self, index: usize) -> bool {
        index >= self.spans.len()
    }

    /// Where the receiver of the access at `index` is resolved: after the
    /// receiver, as it can be what assigns the variable it is read from
    /// (`($action = new Action())(1)`).
    pub fn receiver_offset(&self, index: usize) -> u32 {
        let span = self.access(index);
        if self.is_implicit_access(index) {
            span.end
        } else {
            span.start
        }
    }

    /// Indices for [`Self::access`] of the member accesses named `name`.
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
