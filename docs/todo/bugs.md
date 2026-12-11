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

### B971. mago-names recurses once per operator of a long operator chain

**Impact: Low-Medium · Complexity: Medium (upstream in mago)**

```php
<?php return 'a' . 'a' . 'a' /* … 75,000 operands … */;
```

mago's parser builds a left-associative chain in a loop, so nothing bounds
how deep its left spine nests, but mago-syntax's generated walker visits a
`Binary` by recursing into its `lhs`: one stack frame per operator, and the
same per link of a fluent chain through a `MethodCall`'s `object`.
`NameResolver::resolve` uses that walker on every file. `ast_index_update_from`
(`src/parser/index_update.rs`) runs it on each parse, and about 35 other
modules, mostly framework scanners, run it again on the files they read
(`with_parsed` in `src/virtual_members/laravel/aliases.rs` is where a Laravel
project's `config/app.php` overflows first). PHPantom's own `Walker` impls
already loop over an operator chain's left spine (`src/ast_walk.rs`), so for
operator chains this is the only recursion that is left.

A release build spends 144 bytes per operator on x86_64 Linux, so `analyze`
aborts with a stack overflow between 50,000 and 75,000 operands, in a plain
project and a Laravel one alike. A debug build spends 384 bytes, so the
20,000-operand chains in `tests/integration/crash_sandbox.rs` take about
7.3 MiB of the 8 MiB stack: on x86_64 Linux the two
`generated_length_operator_chains_do_not_overflow*` tests pass on 7.5 MiB and
overflow on 7 MiB. Larger frames on Apple Silicon push them over, and the
`_framework_scanners` variant overflows in a debug run on macOS (reported on
#610, where the release suite passes).

**Fix:** walk a `Binary`'s left spine, and a member chain's receivers, in a
loop in mago-syntax's walker, keeping the order the recursive walk calls its
hooks in. Merged upstream in
[carthage-software/mago#3089](https://github.com/carthage-software/mago/pull/3089),
after 1.65.1, so it waits on the next release; bump once a release with it
is pinned. Lowering `OPERANDS` in the tests or raising
`PARSE_WORKER_STACK_SIZE` would only hide the crash.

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

No outstanding items.

### B1080. `with()` on the variable holding a view is not read as its data

**Impact: Medium · Complexity: Medium**

```php
$view = view('profile');
$view->with('title', 'Hello')->with('user', $user);
```

Every variable `profile` declares is reported missing on the `view()`
line (`missing_blade_variable`). The call site's data is read off the
call and a `->with()` chained straight onto it
(`extract_call_site_vars`, behind `src/diagnostics/blade_call_site.rs`),
so data added through the variable in a later statement is never seen.
Either follow the variable to its `with()` calls or treat a view that
escapes into a variable as unreadable data. Ported from Bladestan as
`tests/fixtures/bladestan/call_site_with_variable_chain.fixture`.

### B1081. `get_defined_vars()` passed to `view()` does not forward the scope

**Impact: Low-Medium · Complexity: Low-Medium**

```php
$title = 'Hello';
$user = new User();
return view('profile', [], get_defined_vars());
```

`view()`'s third argument is merged into the view's data, so the
variables in scope reach the template the way an `@include` hands its
own scope on. `src/diagnostics/blade_call_site.rs` treats a call site
in a plain PHP file as passing exactly what it lists, so both variables
are reported missing, and a variable in scope with the wrong type is
reported missing rather than as a type mismatch. Ported from Bladestan
as `tests/fixtures/bladestan/call_site_scope_forwarding.fixture`.

### B1082. A child that widens its layout's type is reported twice

**Impact: Low · Complexity: Low**

A child declaring `string|int $title` under a layout declaring
`string $title` is reported on its declaration
(`incompatible_blade_signature`), and again on its `@extends`
(`type_mismatch_blade_variable`, "got string|int from the surrounding
scope"), since the layout is checked as an include the child renders
from its own scope. The second report is the first one again; Bladestan
reports it once per template. Ported as
`tests/fixtures/bladestan/merge_widening.fixture` and `merger_*.fixture`.

### B1083. A prop is typed as its default's literal value

**Impact: Low-Medium · Complexity: Low-Medium**

```blade
@props(['type' => 'info', 'count' => 0, 'items' => [], 'open' => false])
```

`$type` hovers as `'info'`, `$count` as `0`, `$items` as `array{}` and
`$open` as `false`, when a caller may pass any other value for each:
`<x-alert type="danger">` is ordinary use. The prologue emits the default
expression verbatim as the prop's assignment
(`src/blade/preprocessor/prologue.rs`), so its literal type is the
prop's type. A default should give the general type (`string`, `int`,
`array`, `bool`), and a default whose type is unknown (`foo(1)`) should
leave the prop `mixed`. Ported from Bladestan as
`tests/fixtures/bladestan/scope_props_*.fixture`.

### B1084. A one-line `@php // comment @endphp` swallows the rest of the template

**Impact: Low · Complexity: Low**

```blade
@php // @phpstan-ignore-next-line @endphp
{{ $title->alsoNope() }}
```

Blade compiles this to `<?php // … ?>`, and a `//` comment ends at `?>`,
so the line is valid. PHPantom reports syntax errors on the lines after
it, down to the end of the file, as if the comment ran past the
`@endphp`. Seen in Bladestan's `inline-ignore-comments.blade.php`
(`tests/bladestan/resources/views/`).

### B1085. The variable `@error` binds is reported unused

**Impact: Low · Complexity: Low-Medium**

```blade
@error('email')
    <span class="invalid"></span>
@enderror
```

`@error` binds `$message` (and `@session`/`@context` bind `$value`) the
same way, in `src/blade/preprocessor/directive.rs`, and a block that
does not read it gets "Unused variable $message". The exemption in
`src/diagnostics/unused_variables.rs` is a list of names (`$loop`,
`$component`, the component argument variables); adding `$message` to
it would also hide a `$message` the author assigned and never read, so
the synthesized write has to be recognised as Blade's, not the name.
Seen in Bladestan's `view-render/render_form.blade.php`.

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
