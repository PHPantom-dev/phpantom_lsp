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

### B1006. A check that contradicts a docblock-only type narrows to `never`

**Impact: Medium · Complexity: Medium**

```php
/** @param string $identifier */
function quote($identifier): string {
    if ($identifier instanceof \Zend_Db_Expr) {
        return $identifier->__toString(); // "Cannot call method __toString() on never"
    }
    return $identifier;
}

/** @param HeaderParameterInterface[] $parameters */
function check(array $parameters): void {
    foreach ($parameters as $parameter) {
        if (!$parameter instanceof HeaderParameterInterface) {
            throw new \InvalidArgumentException($parameter->getName()); // on never
        }
    }
}
```

A type only a docblock declares is not enforced: the value can be
anything, and the check is how the code guards against that. Narrowing it
as if PHP had checked it turns the guarded branch into `never`, and every
member access there is reported. A native type is certain, so the same
check against `string $identifier` is dead code and `never` is right
there. Narrow a docblock-only type that the check contradicts to the
checked class (positive `instanceof`) or leave it unnarrowed (negative),
as PhpStorm does, rather than to `never`. 48 reports in Magento core's
baseline, most of them this shape.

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

### B1007. A by-reference argument of a method on a variable is reported as undefined

**Impact: Medium · Complexity: Medium**

```php
$loader = new Loader();                     // load(string $t, ?int &$signature)
$loader->load($token, $signature);          // "Undefined variable $signature"
$this->loader->load($token, $signature);    // same
```

The undefined-variable check knows a method's by-reference parameters
only when the call is on `$this` or on `new Foo()`: the scope collector
(`src/scope_collector/collector.rs`) reads the receiver's class from the
syntax, and any other receiver's arguments are walked as reads. Resolve
the receiver through the forward walker, as every other consumer does,
so a by-reference parameter of the resolved method is a write.


## Code actions

No outstanding items.

## Miscellaneous

### B1008. A variable assigned in a `for` body and read in its step is undefined

**Impact: Low · Complexity: Low-Medium**

```php
for ($result = 0; $result < $len; $result += $written) { // "Undefined variable $written"
    $written = fwrite($fh, substr($data, $result));
}
```

A `for` loop's step runs after the body, so the body's writes are in scope
there. The undefined-variable check compares source offsets, and the step
sits before the body in the source. Treat a write in the body as visible
to the step expressions.
