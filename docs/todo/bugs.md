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

### B1240. A `match` or anonymous class in a receiver's ternary or `??` is left out

**Impact: Low · Complexity: Medium**

```php
function f(bool $c, ?A $a, B $b): void {
    ($c ? $b : match (true) { default => $a })->onA(); // Method B::onA() not found; should be A|B
    ($c ? $b : new class { public function anon(): void {} })->anon(); // the same
    $x = $c ? $b : match (true) { default => $a };
    $x->onA();                                         // checked against both
}
```

The subject text has no form for a `match` or an anonymous class, so
`lower_branches` (`src/symbol_map/extraction/subject_text.rs`) lets the other
operand stand for the whole expression. A `match` that is the receiver itself
(`(match (true) { … })->onA()`) has no subject at all, so its members are
neither checked nor completed.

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
