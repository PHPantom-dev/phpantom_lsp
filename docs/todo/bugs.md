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

### B1193. A route or view passed by name gives no keys for its parameters

**Impact: Low · Complexity: Low**

```php
route(name: 'users.show', parameters: ['|' => 1]);
Url::fromRoute(route_name: 'acme.greeting', route_parameters: ['|']);
$renderer->render(view: 'post', parameters: ['|']);
```

The keys of such an array complete from the route or view the call names,
which is read from the text of its first argument only when that is a bare
literal: `first_string_argument()` (`src/completion/source/helpers.rs`),
`string_argument()` (`src/drupal/completion/route_params.rs`) and
`try_yii_view_parameter_completion()` (`src/yii/completion/views.rs`) all
stop at the `name:` in front of it. They should find the argument by the
name of the parameter as well as by its position.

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
