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

### B1252. Large functions analyse many times slower than in 1.1.0

**Impact: High · Complexity: High**

Release builds, one file at a time, 1.1.0 against `e376015f8`:

| File (WordPress core) | 1.1.0 | Now |
| --- | ---: | ---: |
| `wp-includes/ID3/module.audio-video.matroska.php` | 0.25 s | 8.7 s |
| `wp-includes/ID3/module.audio-video.riff.php` | 0.35 s | 1.9 s |
| `wp-admin/includes/class-pclzip.php` | 0.8 s | 1.6 s |

The time is all in the scope walk (`analyze -v` reports `scope=`). Whole
projects show it too: PHPStan's `src/` takes 0.94 s instead of 0.72 s, on
55% more CPU. For the matroska file, CPU on a debug build went up at:

- `585747376` to `bd6aa7c92`: 2.7 s to 6.9 s (not narrowed further).
- `a8821bd7c` to `2975fafb3`: 7.8 s to 16.5 s, in steps (not narrowed).
- `16061e294` to `79bce0e03`: 14 s to 43 s. The two commits before
  `79bce0e03` do not compile, so which of the three it is is not known.
  PHPStan's `src/` takes about 6% more CPU from the same change.
- `a7bbe2497` (improve performance on large files): 46 s to 66 s.
- `e158c1614` (an untyped property accepts any value): 70 s to over 90 s.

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

No outstanding items.
