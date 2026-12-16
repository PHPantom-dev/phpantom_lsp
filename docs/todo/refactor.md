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

## Architecture review notes

These are directions for focused cleanup as the code changes. The sprint
gate tracks concrete prerequisites separately under “Outstanding items”.

### Publish results for the same document revision

`src/file_state.rs` already identifies the buffer a PHP parse read by a
weak reference to it. Reuse that identity in `src/backend/documents.rs`
and `src/resource_index.rs`. A resource scan checks the buffer before
starting, which leaves a window for a later edit or close to overtake it.
Order publication per URI so an old scan cannot put back any of its
framework entries, symbol map or references. Test with two scans forced
to finish out of order and with a close followed by a reopen.

### Give document state one owner

The open buffers, per-file parse locks and published file states are
separate fields of `BackendState` in `src/lib.rs`. Group them behind
document operations in `src/file_state.rs`, following the example of
`SymbolIndex`. Start with the buffer checks in `src/backend/requests.rs`
and `src/backend/documents.rs`. Callers should be able to ask for a
current parse without each having to know which locks to take and when
to read the buffer again.

### Make cache invalidation survive an in-flight build

For each shared cache, identify its inputs, what invalidates it and when
its memory is released. `src/lazy_index.rs` counts its clears, so a clear
during a build prevents the old result from being stored even when the
cache was empty. Do the same for the resolved class cache, where a class
resolved from what was just forgotten can still be stored. Test that
ordering and check for builds that invalidate their own inputs. Keep the finer dependency tracking in `src/resolution_deps.rs`
for expensive member lookups, including lookups that found nothing.

### Compare the fast scanner with the parser

In `tests/integration/classmap_scanner.rs`, run the same PHP through
`src/classmap_scanner/lexer.rs` and `src/parser/mod.rs` and compare the
declarations each scan promises to discover. Vary keyword case, comments
between tokens, multibyte names and declaration syntax. Check for extra
names as well as missing ones. Keep this comparison in tests so a cold
workspace scan still needs no AST.

### Share line offsets for repeated position conversions

Make the `LineIndex` in `src/text_position.rs` easy to reuse for the
lifetime of one source text. Start with the three link producers in
`src/document_links.rs`. Build the table on the first link and share it
for the rest of the request. In `src/backend/documents.rs`, each edit
can change the offsets the next one needs. Test multiline edits, CRLF
and UTF-16 columns before reusing offsets across edits. Measure memory
and single-keystroke latency before retaining tables between requests.

### Refine the framework facades

Build on the [framework facades](../ARCHITECTURE.md#framework-features)
and their disabled implementations. Start with `resource_symbol_map`
in `src/resource_index.rs`, where the shared scan decides how to read
Symfony catalogues and which template extractor applies. Move format
rules behind the corresponding facades in `src/symfony/mod.rs`,
`src/twig/mod.rs` and `src/drupal/mod.rs` as those rules grow. Keep
cross-framework precedence explicit in one place. Check a Drupal site
with Symfony dependencies and run the build with frameworks disabled.

---

# Outstanding items

No outstanding items.
