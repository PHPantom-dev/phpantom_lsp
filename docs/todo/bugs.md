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

### B1242. Completing a method name after `abstract function` inserts a body

**Impact: Low · Complexity: Low**

```php
abstract class Child extends Base {
    abstract public function han|   // inserts handle() { }; should be handle();
    abstract public function __to|  // inserts __toString(): string { }; should end in ;
}
```

An abstract method with a body is a fatal error. Both
`build_override_completions` and `build_magic_method_completions`
(`src/completion/context/override_completion/mod.rs`) always append the
`{ $0 }` block. `declared_modifiers` (`position.rs`, next to it) already reads
the modifiers in front of `function` but discards `abstract`, and only the
magic method builder receives its result.

### B1243. A function declared inside a method body completes as a class member

**Impact: Low · Complexity: Low**

```php
class Child extends Base {
    public function run(): void {
        function han|   // offers Base::handle(); should offer nothing
        function __|    // offers __construct() and the other magic methods; the same
    }
}
```

`try_method_override_completion` (`src/completion/handler/member_access.rs`)
only checks that the cursor is somewhere inside a class and follows the
`function` keyword. `try_class_root_member_completion`, in the same file,
already requires the class body's own brace depth, through
`is_class_body_member_start`. That check rejects a position where modifiers or
`function` are already typed, so its brace scan has to be shared rather than
called as is. The `const` and property branches go through the same entry
point and need the same check. An anonymous class inside a method must keep
its completions.

### B1244. A chained call binds its template from a branching argument without the condition's narrowing

**Impact: Low · Complexity: Low**

```php
/**
 * @template T
 * @param T $value
 * @return T
 */
function same(mixed $value): mixed { return $value; }

function f(A|B $either): void {
    same($either instanceof A ? $either : new A())->onA(); // onA() exists on A but not on B; should be A
    $x = same($either instanceof A ? $either : new A());
    $x->onA();                                             // A
}
```

A `match` argument does the same. `text_or_walker`
(`src/type_engine/call_resolution/template_binding.rs`) asks the walker first
for an argument whose condition narrows its branches, but a call that is
itself a receiver has no walker, and `resolve_arg_text_to_type` reads each
branch without the condition. `resolve_operator_receiver`
(`closure_returns.rs`, next to it) already narrows from the text alone. It
answers `mixed` beside the known branches where `resolve_arg_text_to_type`
answers nothing, which a template must not bind.
