# PHPantom — CLI Fix Command

The `fix` subcommand applies automated code fixes across a PHP project,
modeled after php-cs-fixer. Each "rule" corresponds to a diagnostic code
and its associated code action.

## Implemented Rules

### `unused_import` — Remove unused imports

Detects unused `use` statements and removes them. Handles simple imports,
group imports (removing individual members), and blank-line collapsing to
keep formatting clean.

### `deprecated` — Replace deprecated symbol usage

Rewrites calls to functions and methods whose
`#[Deprecated(replacement: "...")]` attribute names a replacement, using
the same expansion as the "Replace with" quickfix
(`src/code_actions/replace_deprecated.rs`). Runs before `unused_import`
so an import a rewritten call leaves unused goes in the same run.

### `phpstan.return.unusedType` — Remove unused type from return union

Removes a type PHPStan reports a function never returns from its native
return type and its `@return` tag, through the same edit the "Remove
unused return type" quickfix makes.

### `phpstan.property.unused`, `phpstan.method.unused`, `phpstan.classConstant.unused` — Remove unused members

Removes a private member PHPStan reports unused, docblock and attributes
included, through the same edit the "Remove unused member" quickfix
makes. A property a constructor promotes is left alone. These run after
the other PHPStan rules, since removing a member moves the lines below it.

---

## Planned Native Rules

These rules use PHPantom's own diagnostics and do not require external
tools.

### FX2. `unused_variable` — Remove unused variables

The unused-variable diagnostic already ships
(`src/diagnostics/unused_variables.rs`), so this rule's diagnostic
prerequisite is satisfied. There is no code action yet to remove the
assignment, so this rule needs both a code action and CLI wiring:
remove assignments to variables that are never read, skipping
variables with side effects in the RHS (method calls, function calls).
When the RHS is pure (literal, property access, simple expression),
remove the entire statement. The diagnostic also reports a single value
that is replaced before anything reads it (`Value assigned to $x is never
used`), where only that assignment goes.

### FX7. `add_return_type` — Generate `@return` docblocks from function bodies

The return-type inference this needs already exists and is shared by
two other consumers: the docblock-generation completion item (typing
`/**` above a function) and the "Update docblock to match signature"
quickfix's enrichment of an existing `@return` tag
(`enrichment_return_type` in
`src/code_actions/phpstan/fix_return_type/inference.rs`). Neither of
those triggers fires for a function that has no docblock at all, so
this rule still needs a new trigger path (a code action, or a
dedicated fix-CLI pass) that adds a fresh `@return` tag when a
function or method has a native `array` return type (or no return
type at all) and the body contains enough information to infer a
specific element type, e.g. `@return list<Butterfly>`.

This also covers PHPStan's `missingType.iterableValue` on return types
without running PHPStan: a native `array` return with no element type
is exactly the case above. The "Add `@return` type" quickfix for that
identifier (`src/code_actions/phpstan/add_iterable_type.rs`) carries its
own element-type inference from `return` statements; fold it into
`enrichment_return_type` rather than keeping two inference paths, and
let the quickfix and this rule share the result.

This lets teams that want to reach PHPStan level 6 (require return
type declarations) run a single command and get specific, useful
return types across the entire codebase for free, instead of adding
them by hand file by file.

---

## Planned PHPStan Rules

These rules require running PHPStan first to collect diagnostics.
They are gated behind `--with-phpstan`.

No outstanding items.

---

## Infrastructure

### Rule selection

Rules are identified by their diagnostic code string:
- Native rules: bare identifiers (e.g. `unused_import`)
- PHPStan rules: prefixed with `phpstan.` (e.g. `phpstan.return.unusedType`)

When no `--rule` flags are provided, every native rule in
`NATIVE_RULES` (`src/fix.rs`) runs.

PHPStan rules only run when `--with-phpstan` is passed. This is an
explicit opt-in because PHPStan adds significant runtime (it must
analyze the entire project first).

### PHPStan integration

With `--with-phpstan`, `fix.rs` runs PHPStan once before fixing, through
`run_phpstan_workspace` in `src/phpstan.rs` (on the path filter when one
is given, else on the paths the project's PHPStan config sets), and hands
each file's diagnostics to the PHPStan rules in `PHPSTAN_RULES`. A rule
is the headless counterpart of a quickfix in `src/code_actions/phpstan/`
and shares its edit-building code. PHPStan rules run before the native
ones, because the lines PHPStan reports are lines of the text it read.

### Dry-run mode

`--dry-run` reports what would change without writing files. Exit code
`2` indicates fixable issues were found. This is useful for CI
pipelines that want to enforce code style without modifying files.

### Idempotency

Running `fix` twice should produce the same result as running it once.
Each rule must be idempotent: if the fix has already been applied, the
rule should detect no issues and make no changes.

### Exit codes

| Code | Meaning |
|------|---------|
| 0    | Success (fixes applied, or nothing to fix) |
| 1    | Error (bad arguments, write failure, etc.) |
| 2    | Dry-run found fixable issues |
