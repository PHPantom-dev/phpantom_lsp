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

### B968. Signature help and named-argument completion in Blade describe the lowering's own calls

**Impact: Medium · Complexity: Medium**

```blade
<p>{{ $user->name }}</p>                 {{-- signature help: ($value, $doubleEncode = true) --}}
@include('partials.row', ['row' => 1])   {{-- signature help: (...$args) --}}
```

Both features look outward from the cursor for the call whose argument list
holds it. Inside an echo that is the `e( … )` the echo lowers to, and inside
a directive's parentheses the marker function or the helper the directive
lowers to. So the popup shows a signature the template never wrote, and
completion offers its parameters as named arguments: `value:` and
`doubleEncode:` in an echo, `args:` in `@include(`, `replace:` and `locale:`
in `@lang(`.

**Fix:** a call whose callee the lowering generated is no call to describe,
which is how inlay hints already tell the two apart (`is_lowering_call` in
`src/inlay_hints.rs`, over `TemplateSourceMap::is_generated`). Signature
help's text fallback finds the same calls and needs the same answer.

### B969. A template edited since it was lowered is answered from the old lowering

**Impact: Low-Medium · Complexity: Medium**

```blade
<p>{{ makeThing('aa', 1) }}</p>   {{-- type inside 'aa': `count:` lands in the string --}}
```

Inlay hints, code lenses, semantic tokens and document highlights decline
with `ContentModified` while the symbol map is older than the buffer, so
the editor keeps what it shows until the reparse lands
(`with_current_symbol_map`). The check compares the map with the text the
request analyses, and for a Blade template or a Tempest view that is the
virtual PHP the map was built from, so it always passes. A request arriving
between a keystroke and the background lowering is answered from the old
lowering, in positions the buffer has since moved.

**Fix:** have `with_current_symbol_map` also require a template's lowering
to describe the buffer (`TemplateSourceMap::lowered_from`), as the code
actions' `template_text` does.

## Templates

### B771. `@phpstan-self-out` is not applied to `$this`

**Impact: Low · Complexity: Medium**

```php
/** @template T of object */
class Foo {
    /**
     * @template U of object
     * @param class-string<U> $class
     * @return $this
     * @phpstan-self-out static<T&U>
     */
    public function add(string $class) { return $this; }
}

/** @template T of object @extends Foo<T> */
class Bar extends Foo {
    function f(): void {
        $this->add(A::class);
        $this;   // $this(Bar), should be $this(Bar<T>)&static(Bar<A&T>)
    }
}
```

A call on a variable re-types it with the self-out type, but a call on
`$this` inside the class leaves `$this` as it was. PHPStan keeps the
late-bound `$this` beside the new type, which is why `$this->getT()` still
gives `T` after the call; replacing `$this` with the self-out type outright
would lose that.

**Fix:** intersect the late-bound `$this` with the self-out type. `// SKIP`
lines in `tests/phpstan_nsrt/bug-12575.php`.

### B872. Generic callable types (`Closure<T>(T): T`) are not supported

**Impact: Low · Complexity: Medium (blocked on mago)**

```php
/** @param Closure<TRet of mixed>(TRet $val): TRet $c */
function f(Closure $c, int $i) {
    $c;       // Closure, should be Closure<TRet>(TRet): TRet
    $c($i);   // mixed, should be int
}
```

Callable/Closure types with their own template list are not parsed, so the signature is lost and calls cannot bind the per-call template (also when returned from a generic function or nested).

**Blocked on:** `mago-phpdoc-syntax` has nowhere to put a callable's template
list (its `CallableType` holds only the keyword, parameters and return type),
so the type cannot be read at all. Add the template list to mago's callable
type upstream and bump the dependency first.

**Fix:** once mago parses it, give `CallableType` in `src/php_type/` a
template list, carry it through `parse.rs`, and bind those templates
per call when the callable is invoked.

**Cases** (PHPStan `nsrt/`, 12 assertions): `generic-callables.php` (12).

## Framework names in strings

No outstanding items.

## Name resolution

No outstanding items.

## Code actions

No outstanding items.

## Miscellaneous

No outstanding items.
