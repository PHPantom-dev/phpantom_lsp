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

### B967. A join of shapes stops at the shapes their entries hold

**Impact: Medium · Complexity: Medium**

```php
/** @param array{a: int, b: array{x: 1, y: 2}}|array{a: int, b: array{x: 1, y: 3}} $p */
$p;      // array{a: int, b: array{x: 1, y: 2}|array{x: 1, y: 3}}, should be array{a: int, b: array{x: 1, y: 2|3}}

/** @param array{b: array{x: 1}}|array{b: array{x: 1, y: 3}} $q */
$q;      // stays two shapes, should be array{b: array{x: 1, y?: 3}}

$form = ['x' => ['k' => 0], 'y' => ['k' => 0]];
if ($c) { $form['x']['a'] = 1; $form['y']['b'] = 's'; }
$form;   // array{x: array{k: 0}, y: array{k: 0}}|array{x: array{k: 0, a: 1}, y: array{k: 0, b: 's'}}
         // should be array{x: array{k: 0, a?: 1}, y: array{k: 0, b?: 's'}}
```

Two shapes fold when the entries they share do not rule each other out,
and where they fold, each shared entry holds what both held. PHPStan
(2.1.33 gives the types above) reads both one level down as well. A nested
shape holding more keys than the one it is compared with is still a value
that one takes in, so the two do not rule each other out, and the values of
a shared entry are joined as a union of their own, which folds the shapes
among them in turn. We compare two nested shapes as sealed, so a key only
one of them holds keeps the shapes around them apart, and we set the values
of a shared entry side by side without folding them.

The third case is the one that costs: every `if` on a condition of its own
that writes below two keys of an array doubles its alternatives, where
PHPStan keeps one shape. The eighth reaches the join limit, and the array
becomes a `non-empty-array<string, …>` that has forgotten its keys.

**Fix:** in `absorb_shape` (`src/php_type/shapes.rs`), call two nested
shapes apart the way `ConstantArrayType::isSuperTypeOf()` answers `no`
(the shape folded in requires a key the other cannot hold, or an entry both
hold is apart), and join the two values of a shared entry with the shapes
of one reduced against the shapes of the other (`reduce_shape_union_in_groups`,
one group per side), as `ConstantArrayType::mergeWith()` does through
`TypeCombinator::union()`. Reducing the values alone was tried: every test
still passed, and no diagnostic on the sample projects changed beyond how
two types on Drupal are spelled.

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

### B970. Hover on a member of a rebound subclass shows the types its own binding gives

**Impact: Low · Complexity: Low**

```php
/**
 * @template TKey
 * @template TValue
 */
class Coll {
    /** @return static<int, TKey> */
    public function keys() {}

    /** @return TValue */
    public function first() {}
}

/** @extends Coll<string, Apple> */
class Apples extends Coll {}

function f(Apples $apples): void {
    $key = $apples->keys()->first();   // string, correct
    $apples->keys()->first();          // hover on `first`: returns Apple, should be string
}
```

A subclass with no templates of its own takes the arguments a `static<…>`
return writes, so `$apples->keys()` is an `Apples` merged under
`Coll<int, string>` and the expression is typed from its members. Hover on
the member name looks the member up on the class its name resolves to
(`hover_member_access` in `src/hover/member.rs`) and only swaps in the
receiver's own copy when the class declares templates and the member's type
names one. A rebound class declares none, so the hover shows the member as
the class's own `@extends` binds it. The same goes for a rebind a method's
own template makes (`keyBy()` on a `Collection` subclass).

**Fix:** take the member from the receiver's class when it was merged under
another binding than the class declares, which its `extends_generics` say.

## Framework names in strings

No outstanding items.

## Name resolution

No outstanding items.

## Code actions

No outstanding items.

## Miscellaneous

No outstanding items.
