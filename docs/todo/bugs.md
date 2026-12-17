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

### B1112. A conditional type as a callable's parameter type does not parse

**Impact: Low · Complexity: Low (upstream in mago)**

```php
/** @return \Closure($value is null ? int : string): void */
function makeConditional(?string $value): \Closure {}

$conditional = makeConditional(null);   // `Closure`, should be `Closure(int): void`
```

`mago-phpdoc-syntax` 1.66 reads a callable parameter that starts
with a variable as an untyped named parameter (`callable($x)`), so the
conditional's `is` comes where it expects `,` or `)` and the whole type
fails to parse. 1.64 parsed it as a conditional type.

**Fix:** submitted upstream as
[carthage-software/mago#3112](https://github.com/carthage-software/mago/pull/3112).
Once a release includes it, bump the mago pins and drop the SKIP on the
ported Psalm fixture `tests/psalm_assertions/callable.php`, which marks it
with this entry's title and passes against the patched parser.

## Standard-library return types

No outstanding items.

## Narrowing

### B1145. A check on a key of a nested array does not reach the outer shape

**Impact: Low-Medium · Complexity: Low-Medium**

```php
/** @param array{a: array{b?: string}} $data */
function f(array $data): void {
    if (isset($data['a']['b'])) {
        $data;   // `array{a: array{b?: string}}`, should be `array{a: array{b: string}}`
    }
}
```

`$data['a']['b']` itself is narrowed, but the array it is read from is not.
The same goes for `!empty()`, a failed `empty()`, a plain truthy test and
`is_string()`. `write_offset_into_enclosing_shapes` in
`forward_walk/cond_narrowing/assertions.rs` carries such a proof outward
and serves assertions and `array_key_exists()` already.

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

## Miscellaneous

### B1147. A call through a property or an array element does not check its arguments

**Impact: Medium · Complexity: Low-Medium**

```php
/** @var \Closure(string): string */
private \Closure $format;

/** @param list<\Closure(string): string> $all */
public function run(array $all): void
{
    ($this->format)(1);              // nothing, should expect string
    $all[0](1);                      // nothing, should expect string
    $all[0]();                       // nothing, should expect 1 argument
    $format = $this->format;
    $format(1);                      // reported
}
```

The same closure called through a variable is checked, for both argument
types and argument count. The return type of the direct call is already
known, so only the callee lookup behind the argument checks is missing
these two shapes. See `src/type_engine/call_resolution/callable_target.rs`
and `src/symbol_map/extraction/subject_text.rs`.

The php-typing-conformance test `callables_array_element_signature` is
partly enforced because of this.
