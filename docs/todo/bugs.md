# PHPantom — Bug Fixes

Every bug below must be fixed at its root cause. "Detect the
symptom and suppress the diagnostic" is not an acceptable fix.
If the type resolution pipeline produces wrong data, fix the
pipeline so it produces correct data. Downstream consumers
(diagnostics, hover, completion, definition) should never need
to second-guess upstream output.

Each entry below carries an **Impact · Complexity** rating using the same
scale defined in [`docs/todo.md`](../todo.md), but a bug's row lives
**here only** — do not add or link a bug entry to `docs/todo.md`'s sprint
or backlog tables. This file is its own list, not a domain document
sprint items draw from: whenever it holds anything, that is actively
addressed, independently of sprint planning.

Bugs land here from wherever they surface: found while working on another
task, or sweeps of the sample projects under `projects/`. Entries are
grouped by the mechanism that has to change, not by the symptom that
surfaced: one entry is one root cause, however many shapes it shows up in.

## Crashes

### B1252. Large functions analyse slower than in 1.1.0

**Impact: High · Complexity: High**

Release builds, CPU time, one file at a time and PHPStan's `src/` as a whole:

| Analysed | 1.1.0 | Now |
| --- | ---: | ---: |
| `wp-includes/ID3/module.audio-video.matroska.php` (WordPress) | 0.27 s | 2.4 s |
| `wp-admin/includes/class-pclzip.php` (WordPress) | 0.9 s | 1.35 s |
| PHPStan's `src/` | 9.1 s (0.75 s elapsed) | 13.8 s (0.99 s elapsed) |

The time is all in the scope walk (`analyze -v` reports `scope=`).

- **Matroska** nests `while` and `switch` six deep. A nested loop is settled
  from scratch each time the loop around it is walked in full, so the walks
  multiply with the depth: about 3,600 loop visits, where 1.1.0 made 351. A
  loop entered in the exact state it was last entered in already reuses what
  it settled on. Most of the remaining visits enter with a type that grew a
  little, such as an array that gained an alternative. Starting those from
  the last settled entry too would make the cost linear in the depth, but
  must not leave a wider type than settling from scratch does.
- **Pclzip** spends its time inferring return types and by-reference
  parameters of methods that declare none, once per set of argument types.
- **PHPStan** has not been profiled on its own. About 6% came with
  `79bce0e03` or one of the two commits before it.

## Type comparison

No outstanding items.

## Conditional return types

No outstanding items.

## Standard-library return types

No outstanding items.

## Narrowing

No outstanding items.

## Array types

No outstanding items.

## Enums

No outstanding items.

## Laravel

No outstanding items.

## Blade

No outstanding items.

## Templates

No outstanding items.

## Framework names in strings

No outstanding items.

## Name resolution

No outstanding items.

## Code actions

No outstanding items.

## Workspace indexing

No outstanding items.

## Miscellaneous

### B1253. A Mago config spread over several files is only read in part

**Impact: Low · Complexity: Medium**

Mago merges the files a `mago.toml` names in `extends` into it, parents
first, and also accepts the config as YAML or JSON (`mago.yaml`,
`mago.yml`, `mago.json`) and as a `mago.dist.*` file. PHPantom reads the
one `mago.toml` at the workspace root:

```toml
# mago.toml
extends = "vendor/acme/standards/mago.toml"
```

A `[formatter]` table, `excludes`, or `[linter]` table in the extended
file is not seen, so the built-in formatter falls back to PER-CS,
excluded files are formatted, and Mago's diagnostics stay off.

Relative `extends` entries resolve against the file that has them, a
directory means the config file in it, and lists such as `excludes` are
concatenated. `probe_mago_toml` (`src/mago.rs`),
`load_mago_format_settings` and `MagoExcludes::load`
(`src/formatting/mago.rs`), and `mago_twig_formatter_table`
(`src/twig/formatting/mod.rs`) each parse the file on their own and should
share one merged reading of it.
