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

No outstanding items.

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

### B1181. Strings given to a named argument complete nothing

**Impact: Low-Medium · Complexity: Low-Medium**

```php
usort($rows, callback: 'by_|');
```

Completion inside a string that is a call's argument offers the functions
a callable parameter takes, a model's columns, view names and so on, but
only when the argument is positional. `detect_string_call_context()`
(`src/completion/source/string_call.rs`) requires the byte of code before
the literal to be `(`, `,` or `[`, so the `:` after an argument's name
makes it return `None`, and `StringCallContext` holds only the position
(`arg_index`) of the argument. It should record the argument's name too,
and `typed_string_argument()` should find the parameter by that name.
The strategies that read `arg_index` themselves need the name mapped to
a position as well, or a named argument would be read as the parameter
at the position it is written in.

### B1182. A name that does not say its kind counts for every member of that name

**Impact: Low · Complexity: Medium**

Where a class has a property, a method or a constant of the same name, a
bare `@see Order::total`, `@covers Order::total` or
`#[CoversMethod(Order::class, 'total')]` is a reference to all of them
(`MemberRefKind::Either`), though go-to-definition and hover pick one.
Renaming the property `$total` therefore rewrites the attribute, which can
only mean the method (a hook is spelled `$total::get`), and a rename
started on the bare name renames every member of that name at once.

Settle an `Either` access to the one member go-to-definition picks before
the search compares kinds, and take a coverage attribute's name without a
`$` as a method.

### B1183. Renaming a method misses an unqualified `{@see total()}`

**Impact: Low-Medium · Complexity: Medium**

A bare `name()` in a `@see` tag goes to the method of the documented class
in go-to-definition and hover, but it is recorded as a `FunctionCall`, so
Find References on the method does not list it and renaming the method
leaves the comment naming a method that is gone. A rename started on the
comment changes only the comment.

### B1184. A `@see` target followed by punctuation names nothing

**Impact: Low · Complexity: Low**

`@see Order::total().` in a docblock keeps the full stop as part of the
name (`emit_see_tag_symbol` in `src/symbol_map/docblock.rs`), so nothing
resolves on it and a rename misses it. The same tag in a `//` comment
works, because `extract_comment_see_symbols` drops trailing `.`, `,`, `;`
and `:` first.
