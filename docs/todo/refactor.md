# PHPantom — Refactoring

Technical debt and internal cleanup tasks. This document is the first
item in every sprint. The sprint cannot begin feature work until this
gate is clear.

The gate exists to pay down the debt that built up over the previous
release(s), wherever it landed. Its review covers the whole codebase,
not just the modules the upcoming sprint's tasks will touch. The
sprint's tasks only add one forward-looking check on top (section 6
of the checklist).

> **Housekeeping:** When a task is completed, remove it from this
> document entirely. Do not strike through or mark as done.

## Sprint-opening gate process

Every sprint lists "Clear refactoring gate" as its first item,
linking here. When an agent starts a sprint, follow these steps
**in order**. No step may be skipped.

### Step 1. Resolve outstanding items

Read this document top to bottom. If there are any tasks listed in the
"Outstanding items" section at the bottom, complete every one of them.
Remove each task from this document as it is completed. After all tasks
are resolved, go to step 2.

If the "Outstanding items" section says "No outstanding items", go
directly to step 3.

### Step 2. Request a fresh session

After completing refactoring work, **stop and ask the user to start a
new session**. The analysis in step 3 must happen in a session where
no refactoring edits have been made. This prevents the analyst from
rubber-stamping work it just performed. Do not proceed to step 3 in
the same session where you completed step 1.

### Step 3. Analyze the codebase

This step produces a written analysis report. The report must be shown
to the user before any decision is made about the gate.

**Prerequisite:** You must be in a session where no refactoring edits
have been made (either a fresh session, or one where step 1 had no
work to do).

Run through **every section** of the analysis checklist below. For
each section, **actually read the relevant source files** using tools.
Do not rely on memory, summaries, or prior context. Open the files,
look at the code, and report what you find.

**Required output format.** For each checklist section, write:

1. **Which files you read** (list them by path).
2. **What you found** (specific observations with line numbers).
3. **Verdict: PASS or FAIL** with justification.

A section FAILs if it identifies debt anywhere in the codebase that
should be paid down before feature work resumes. A section PASSes only if you can point
to specific evidence (file sizes, grep results, code you read) that
confirms there is no problem.

"I didn't find anything" is not a PASS. "I read X, Y, and Z, checked
for A and B, and found no instances because [concrete reason]" is a
PASS.

After completing the full checklist:

- If **any section FAILed**: add concrete, actionable tasks to the
  "Outstanding items" section of this document. Each task must name
  the file(s) to change and describe what to do. Then go to step 1.
- If **all sections PASSed**: go to step 4.

### Step 4. Declare the gate clear

Remove the "Clear refactoring gate" row from the current sprint's
table in `docs/todo.md`. The sprint is now open for feature work.

This step may only be reached after step 3 produces an all-PASS
report. There is no shortcut.

---

## Analysis checklist

The checklist is scoped to the **whole codebase**. Debt accumulates
in code that no upcoming task touches just as much as in code that
one does, and the gate is where it gets caught. Start with the files
changed since the last release tag (`git diff --name-only
<last-tag>..HEAD` plus the working tree), since that is where new debt
is most likely to have landed, but do not stop there: a problem in an
older file is still a problem. Sections 1 to 5 apply to every module.
Section 6 additionally reads the sprint table in `docs/todo.md` and
the linked domain documents to check that the sprint's tasks will not
make anything worse.

### 1. File size and module boundaries

- Measure the line count of every source file (e.g. `wc -l` over
  `src/`). Read the largest ones and report their line counts.
- Any file over ~600 lines is a candidate for splitting. Look for
  natural seams: logically distinct groups of functions, multiple
  unrelated `impl` blocks, or a section that is already commented
  as a separate concern.
- Check whether any module is doing two jobs (e.g. parsing _and_
  resolution, or building _and_ formatting).
- Look for `mod.rs` files that have grown beyond a thin re-export
  layer. Logic that lives in `mod.rs` is harder to find and test.

**FAIL criteria:** A file exceeds 600 lines and has a natural seam to
split along, or a module mixes unrelated concerns.

### 2. Test placement

- Check whether any `#[cfg(test)]` blocks exist inside `src/` files.
  Inline tests are fine for pure unit tests on private helpers, but
  integration tests and anything that touches the `Backend` or
  multi-file resolution should live in `tests/`.
- Check whether the existing `tests/` files cover each module. List
  modules that have no coverage at all.
- Look for test helper code duplicated across multiple test files.
  If the same fixture setup or assertion pattern appears more than
  twice, it belongs in `tests/common/mod.rs`.

**FAIL criteria:** Integration-level tests live in `src/`, a module
has no test coverage at all, or the same test helper is copy-pasted
in three or more files.

### 3. Code duplication

- Grep for structurally similar functions across the codebase,
  especially between sibling modules (framework integrations,
  diagnostics collectors, code actions, LSP feature handlers). Report
  what you searched for and what you found.
- Pay particular attention to: type string manipulation, AST node
  offset extraction, docblock text extraction, and `WorkspaceEdit`
  construction. These patterns tend to proliferate.
- If two code action handlers share a non-trivial pattern (e.g. "find
  the token at the cursor, determine its span, build an edit"), check
  whether a shared helper already exists or should be created.

**FAIL criteria:** Two or more places implement the same non-trivial
logic (>10 lines of structurally similar code).

### 4. Performance and memory

- Look for any place where the full file AST is re-parsed inside a
  hot path (completion, hover, diagnostics). Re-parsing should happen
  at most once per request.
- Look for unbounded clones of `ClassInfo`, `MethodInfo`, or other
  large structs inside loops. These should be references or
  `Arc`-wrapped.
- Check whether any data structures are stored per-file but never
  evicted. Unbounded growth in
  `DashMap` entries is a memory leak.
- Look for `Vec::contains` or `Vec::iter().find()` used as a set
  membership check on collections that could grow with the number of
  files. These should be `HashSet` or `DashSet`.

**FAIL criteria:** A hot path re-parses when it does not need to,
large structs are cloned in a loop, or a per-file data structure has
no eviction path.

### 5. Fragility and error handling

- Look for `unwrap()` and `expect()` calls in request-handling code
  paths (anything reachable from `server.rs`). A panic in a request
  handler crashes the language server. These should be `?` or
  explicit early returns.
- Check whether modules propagate errors up or silently swallow them
  with `let _ = ...` or empty `Err(_) => {}` arms. Silent failures
  produce confusing user-visible behaviour.
- Look for code that assumes a particular UTF-8 byte offset is a
  valid char boundary without checking. This is a common source of
  panics when files contain multibyte characters.
- Check whether any `Arc<RwLock<...>>` or `Arc<Mutex<...>>` is held
  across an `await` point or across a call that re-acquires the same
  lock. These cause deadlocks or unnecessary blocking.

**FAIL criteria:** `unwrap()`/`expect()` in a request handler, errors
silently swallowed where the failure matters to the user, or a lock
held across an await point.

### 6. Sprint-specific concerns

This is the one section scoped to the upcoming sprint. Sections 1 to 5
clear the debt already in the codebase; this one checks that the
sprint's tasks will not add new debt on top. Read the sprint table in
`docs/todo.md` and each feature task's linked domain document, and ask
these questions. Answer each one explicitly in the report:

- Will any task require touching a module that is already large or
  doing too many things? If so, it must be split now.
- Will any task duplicate logic that already exists elsewhere? If so,
  the shared helper must be extracted first.
- Will any task add a new data structure that needs an eviction path?
  The eviction must be planned before writing the feature.
- Will any task generate `WorkspaceEdit` responses? Check that the
  existing edit-building helpers (if any) are adequate, or that a new
  shared helper should be written before the first action is
  implemented.

**FAIL criteria:** Any "yes" answer to the above questions where the
prerequisite work has not already been done.

---

## What belongs here

Add debt from anywhere in the codebase that has accumulated enough
friction to justify a focused cleanup pass, plus anything that would
actively hinder the upcoming sprint's work. Items do not need to be
related to the sprint's feature area. Small fixes that can be done
inline during feature work should just be done inline.

Each item must include:

- **What to do** (concrete action, not "consider refactoring X").
- **Which files to change** (list specific paths).

---

# Outstanding items

## Delete the stray `loops.rs.orig`

`src/type_engine/variable/forward_walk/loops.rs.orig` is a patch leftover
committed with 47f7b1d3d. It is not compiled, its doc comments have
already drifted from `loops.rs`, and anyone grepping the forward walker
reads it as live code.

**What to do:** delete `src/type_engine/variable/forward_walk/loops.rs.orig`.

## Split the JSON and `filter_var` returns out of `call_site_returns.rs`

`src/type_engine/type_ops/call_site_returns.rs` (1,610 lines) already
keeps most function families in submodules (`array_search`, `date_create`,
`parse_url`, `preg_split`, `scanf`, ...), but two large families still sit
inline: the JSON returns (`json_encode_return`, `json_decode_return`,
`JsonValue` and its `Deserialize` impl, `json_value_type`, lines 518 to
731) and the `filter_var` family (`filter_flags` through
`filter_failure`, plus `mask_value` and `term_value`, lines 1246 to 1516).

**What to do:** move the JSON items into
`src/type_engine/type_ops/call_site_returns/json.rs` and the filter items
into `src/type_engine/type_ops/call_site_returns/filter.rs`, the way the
existing submodules are laid out. The helpers other families share
(`literal_int`, `bitmask_sets_flag`, `split_bitwise_or`, `without_false`,
`flatten_union`) stay in the parent and become `pub(super)`.

## Move property writes out of `forward_walk/assignment.rs`

`src/type_engine/variable/forward_walk/assignment.rs` (2,270 lines, +1,043
since 1.1.0) handles plain, compound, reference and property
assignments. The property-write code is a self-contained concern:
`process_property_assignment`, `record_property_write`,
`propagate_property_write`, `record_property_write_at`,
`written_property_declaration`, `stored_property_types`,
`stored_values`, `holds_value`, `is_property_target` (lines 562 to 972),
and `writes_hidden_property_through_set` and
`property_write_dispatches_to_magic_set` (lines 1587 to 1678).

**What to do:** move those functions into a new
`src/type_engine/variable/forward_walk/property_writes.rs`, declared in
`forward_walk/mod.rs`, keeping their current visibility. Update the
callers in `assignment.rs`, `foreach.rs`, `array_assignment.rs` and
wherever else `record_property_write` and `is_property_target` are
imported.

## Split `inline_method/plan.rs` along its section markers

`src/code_actions/inline_method/plan.rs` (1,680 lines, new since 1.1.0)
is already divided by `// ───` headings into expression facts, tree
helpers, the callee (lines 459 to 954), the call (955 to 1172) and the
plan (1173 onwards).

**What to do:** move the callee section (`Nesting`, `impl Callee`,
`this_member`, `is_this`, `recursive_member`, `walk_body`,
`binding_group`) into `src/code_actions/inline_method/callee.rs` and the
call section (`call_name_at`, `call_name`, `impl CallSite`) into
`src/code_actions/inline_method/call_site.rs`. The type definitions and
the expression and tree helpers stay in `plan.rs`, made `pub(super)` where
the new files need them.

## Separate parsing, diagnostics and completion in `magento/xml_names.rs`

`src/magento/xml_names.rs` (1,427 lines) reads the class and method names
Magento XML files write (lines 52 to 557), then holds a Backend impl that
reports diagnostics on them (`collect_magento_xml_name_diagnostics`,
`collect_magento_xml_method_diagnostics`, `magento_xml_method_problem`,
`collect_magento_webapi_route_diagnostics`) and offers completion on them
(`magento_xml_class_completion`, `magento_class_name_completion`,
`magento_xml_method_completion`). Three jobs in one file.

**What to do:** move the diagnostic methods into
`src/magento/xml_name_diagnostics.rs` and the completion methods into
`src/magento/xml_name_completion.rs`, each with its own `impl Backend`.
`xml_names.rs` keeps the reading (`read_xml_names`, `xml_name_spans`,
`class_typing_start`, `tag_attribute` and their helpers) and the small
lookups (`reads_magento_xml_names`, `magento_named_class`,
`magento_subject_classes`).

## Move the `diagnostics/mod.rs` tests into their own file

`src/diagnostics/mod.rs` is 1,430 lines, of which lines 416 to 1430 are
its `tests` module. The rest is the module declarations and two range
helpers, so the file is a thin layer apart from the tests.

**What to do:** move the `pub(crate) mod tests` body into
`src/diagnostics/tests.rs` and leave `#[cfg(test)] pub(crate) mod tests;`
in `mod.rs`.

## Share the test helpers copied across the framework test files

These helpers are byte-identical in three or more files under
`tests/integration/`:

- `relative(dir, uri)` in 14 `magento_*.rs` files (`magento_acl_resources`,
  `magento_view_files`, `magento_extension_attributes`,
  `magento_menu_items`, `magento_db_tables`, `magento_layout_methods`,
  `magento_xml_names`, `magento_layout_names`, `magento_routes`,
  `magento_template_names`, `magento_module_names`,
  `magento_data_fixtures`, `magento_config_paths`, `magento_ui_components`).
- `references(backend, uri, position) -> Vec<(Uri, u32)>` in 7 files
  (`yii_routes`, `symfony_routes`, `symfony_serializer_groups`,
  `symfony_forms`, `drupal_mixed_workspace`, `symfony_templates`,
  `symfony_container`). It re-implements `common::find_references`.
- `definitions(backend, uri, position) -> Vec<(Uri, u32)>` in 5 files
  (`symfony_routes`, `symfony_service_calls`, `symfony_forms`,
  `symfony_templates`, `drupal_mixed_workspace`). It re-implements
  `common::goto_definition_at` plus `common::definition_locations`, and
  panics on location links where the shared one converts them.
- `store(open)` in 8 `magento_*.rs` files (`magento_acl_resources`,
  `magento_extension_attributes`, `magento_layout_names`,
  `magento_db_tables`, `magento_events`, `magento_declaration_names`,
  `magento_module_names`, `magento_config_paths`), identical apart from
  the file-local `COMPOSER` and `FILES` it reads.
- `hover(backend, uri, position) -> String` in `twig_callables`,
  `twig_variables` and `twig_variable_types`.

**What to do:** in `tests/integration/common/mod.rs`, add
`relative_path(dir, uri)`, `reference_lines(backend, uri, position)` (on
top of `find_references`, sorted), `definition_lines(backend, uri,
position)` (on top of `goto_definition_at` and `definition_locations`),
`magento_store(composer, files, open)` and `hover_string(backend, uri,
position)`, then delete the copies and call the shared ones from each
file listed above.

## Share the lazily built index and the string-key references lookup

Eleven Magento indexes repeat the same double-checked build of an
`RwLock<Option<Arc<T>>>` guarded by a `building: Mutex<()>` (about 15
lines each): `magento_acl_resources` in `src/magento/acl.rs`, and the
matching getters in `config_paths.rs`, `db_schema.rs`, `di.rs`,
`events.rs`, `extension_attributes.rs`, `layout.rs`, `menu.rs`,
`routes.rs`, `webapi.rs` and `webapi_docblocks.rs`, plus
`header_subtypes` in `src/subtype_index.rs`. Each state struct also
repeats the same `clear()`.

Seven of them then repeat the same 20-line "references to a string key,
plus its declarations when asked" method: build the reference key,
snapshot the symbol maps, call `find_string_key_usages`, and append each
declaration location not already found (`magento_acl_resource_references`
in `acl.rs`, and the same in `db_schema.rs`, `layout_names.rs`,
`menu.rs`, `module_names.rs`, `routes.rs`, `ui_components.rs`).

**What to do:** add a `LazyIndex<T>` type (in a new `src/lazy_index.rs`)
holding the lock pair, with `get_or_build(&self, build: impl FnOnce() ->
T) -> Arc<T>` and `clear(&self)`, and replace the hand-written pairs in
the files above with it (`layout.rs` keeps its components check in front
of the call). Add a `Backend::string_key_references_with(kind, key,
include_declaration, declarations: impl FnOnce() -> Vec<Location>)`
helper beside `find_string_key_usages` in `src/references/`, and make the
seven Magento methods call it.

## Evict the Symfony routing-file and Blade multi-file caches, and set the Magento block names

Two per-file caches have no eviction path:

- `ForeignRoutingFiles::files` in `src/symfony/route_world.rs` keys each
  routing file read from disk by path and is never cleared, not on a
  workspace reload and not when the file is gone (a deleted file returns
  early from `foreign_routing_file` and its entry stays).
- `BladeState::multi_file_classes` in `src/blade/state.rs` keeps a copied
  `ClassInfo` for each multi-file Livewire component ever named, and
  `forget_blade_uri` does not drop the entries of a deleted component's
  PHP file.

Separately, `rendering` in `src/magento/layout.rs` (line 446) dedups the
block names of every applicable layout through a `Vec<&str>` and
`contains`, which is quadratic in the number of named blocks a template's
layouts declare (thousands in Magento core).

**What to do:** in `route_world.rs`, remove the entry when
`std::fs::metadata` fails, and clear the cache in
`refresh_symfony_kernel_config` (`src/symfony/kernel.rs`), beside the
other state it forgets when the kernel's configuration moves. In
`src/blade/state.rs`, make `forget_blade_uri` drop the
`multi_file_classes` entries whose `uri` is the forgotten one. In
`layout.rs`, make `seen` a `HashSet<&str>`.

## Log a rejected capability registration

`src/backend/startup.rs` (line 520) and `src/indexing/watch.rs` (lines
771 to 777) discard the result of `register_capability` and
`unregister_capability`. When a client refuses the watched-files
registration, PHPantom never hears about changes on disk and nothing in
the log says why.

**What to do:** in both places, report the error at `MessageType::WARNING`
the way `Backend::log` (`src/progress.rs`) sends a message, instead of
`let _ =`.
