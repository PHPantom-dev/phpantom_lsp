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

## Laravel

No outstanding items.

## Blade

### B1009. A layout's own imports do not reach the types it hands its children

**Impact: Low-Medium · Complexity: Low-Medium**

```blade
{{-- resources/views/layouts/app.blade.php --}}
@use('App\Models\User')
@php
/**
 * @bladestan-signature
 * @var User $user
 */
@endphp

{{-- resources/views/profile.blade.php --}}
@extends('layouts.app')
@section('body')
{{ $user->email }}
@endsection
```

In the layout, `$user` is an `App\Models\User`. In the child it is a global
`User` instead. `blade_layout_vars` (`src/blade/layout.rs`) carries the
layout's `@var` types into the child as the layout wrote them, and
`docblock_type` (`src/blade/backing_class.rs`) looks each name up as though
it were already fully qualified, so the layout's `@use` imports never take
part. The names should be resolved against the layout's own imports
(`use_directives` in `src/blade/use_directive.rs` reads them) before they
are written into the child. A name the layout writes fully qualified
(`\App\Models\User`, as `tests/integration/blade_layout.rs` does) is
unaffected.

## Templates

No outstanding items.

## Framework names in strings

No outstanding items.

## Name resolution

No outstanding items.

## Code actions

No outstanding items.

## Miscellaneous

No outstanding items.
