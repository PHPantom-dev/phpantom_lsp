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

### B957. A return type in a trait reads `self`, `static` and `$this` as the trait

**Impact: Low · Complexity: Low**

```php
trait KeepsCollection {
    public function same(): self { return $this; }   // Return expects KeepsCollection, got $this(TypedCollection)
}
class TypedCollection { use KeepsCollection; }
```

Inside a trait with a single user, `$this` is that user, but the return check
resolves the declared `self`, `static` or `$this` against the trait itself, so
returning `$this` is reported as a mismatch. Two of these are reported in
`examples/php/scaffolding/scaffolding.php` (`WidgetSlug::slug()`,
`KeepsCollection::same()`).

**Fix:** resolve the declared return type's relative class keywords against
the class the trait's `$this` is settled on, as the body does.

## Conditional return types

No outstanding items.

## Standard-library return types

### B955. `DateTime::modify()` on a subclass gives the parent class

**Impact: Low · Complexity: Low-Medium**

```php
class MyDate extends DateTime {}

/** @template T of DateTime|DateTimeImmutable @param T $d */
function f(MyDate $date, $d) {
    $date->modify('+1 day');   // DateTime, should be MyDate
    $d->modify('+1 day');      // DateTime|DateTimeImmutable, should be T
}
```

The stub documents `@return static|false` over a native `DateTime` (or
`DateTimeImmutable`) return, and the call reads as the native class. A user
method declared the same way returns the subclass, so the difference lies
in how the stub's `modify()` is loaded; it is one of the methods tagged with
a benevolent return type.

**Fix:** read the stub's `modify()` the way a user method declared like it
is read, so the docblock's `static` survives. PHPStan `nsrt/bug-6609-83.php`
(2 assertions).

## Narrowing

### B940. A failed check on `mixed` does not record what it ruled out

**Impact: Low · Complexity: Medium**

```php
function f($foo) {
    if (array_is_list($foo)) { … } else {
        $foo;   // mixed, should be mixed~list
    }
}
```

PHPStan carries a subtracted type (`mixed~list`, `mixed~null`) so a later
check knows which values are already gone. PHPantom has no subtraction, so
the branch where a check on an untyped value failed keeps plain `mixed`.

**Fix:** add a subtracted form of `mixed` and let the inverse of a type check
on `mixed` produce it. The joins and unions that let `mixed` absorb a sibling
must not let `mixed~null` absorb `null`: past `if ($x !== null) { … }` the
two paths join to `mixed` again. `// SKIP` lines in
`tests/phpstan_nsrt/array-is-list-type-specifying.php`,
`assert-docblock.php`, `equal-narrow.php`, `count-type.php`, `bug-3993.php`,
and the `mixed~null` lines of `bug-12393.php` and `bug-12393b.php`, where a
`mixed` checked against `null` and written to a `?array` property keeps the
`null`.

## Array types

### B952. A side effect in an array write's key is lost

**Impact: Low · Complexity: Medium**

```php
$i = 0;
$arr[$i++] = 'a';
$i; // 0, should be 1
```

The keys of an array write are resolved for the key they name but never
walked, so an increment, an assignment or a by-reference call inside one
does not happen. In a loop every pass then writes the same key:
`foreach ($ints as $x) { $arr[$i++] = 'baz'; }` on `['foo', 'bar']` leaves
`array{'foo'|'baz', 'bar'}`, although any number of keys may have been
written.

**Fix:** walk each key expression of an array write for its side effects,
once the key it names has been read. Cases: PHPStan
`nsrt/array-keys-branches.php` (`$anotherArrayAppendedInForeach`).

## Laravel

No outstanding items.

## Blade

### B958. Parameter-name hints in Blade name the parameters of the lowering's own calls

**Impact: Medium · Complexity: Medium**

```blade
<p>{{ $user->name }}</p>   {{-- shows as {{ value: $user->name }} --}}
```

An echo lowers to `echo e( … );`, and in a Laravel project `e()` resolves to
the framework helper, so its argument gets a `value:` hint. The hint is
anchored at the argument, which is the template's own text, so it survives
the translation back to the template even though the template never wrote
the call. The integration test for Blade hints does not catch it because its
backend has no Laravel, so `e()` does not resolve there.

**Fix:** hint only calls the template wrote. A call whose callee is
boilerplate from the lowering gets no hints, however the arguments map.

### B959. Code lenses in a Blade template land on unrelated template lines

**Impact: Medium · Complexity: Low-Medium**

A Blade template gets lenses such as `0 references` over lines near its top,
which are usually HTML. The lowering wraps the template's body in a
synthesized `__blade_template()` function or, in a Livewire component's view
(which renders with the component bound to `$this`), in a method of that name
on a synthesized abstract `__blade_scope_*` class. `handle_code_lens` lenses
these like declarations the template wrote, and places every lens by its line
in the virtual PHP. Inlay hints translate their positions back to the
template; lenses do not.

**Fix:** skip declarations the lowering synthesized, and translate the
remaining lenses back to the template the way inlay hints do, dropping any
with no template text to attach to.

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

**Impact: Low · Complexity: Medium**

```php
/** @param Closure<TRet of mixed>(TRet $val): TRet $c */
function f(Closure $c, int $i) {
    $c;       // Closure, should be Closure<TRet>(TRet): TRet
    $c($i);   // mixed, should be int
}
```

Callable/Closure types with their own template list are not parsed, so the signature is lost and calls cannot bind the per-call template (also when returned from a generic function or nested).

**Cases** (PHPStan `nsrt/`, 12 assertions): `generic-callables.php` (12).

### B954. A `static<…>` return called on `$this` is shown as the plain class

**Impact: Low · Complexity: Medium**

```php
/**
 * @template T
 * @template U
 */
class FooImpl {
    /** @return static<U, T> */
    public function flip() {}

    function f(): void {
        $this->flip();   // FooImpl<U, T>, should be static(FooImpl<U, T>)
    }
}
```

A bare `@return static` called on `$this` stays late bound (`static(Foo)`),
but one with type arguments resolves to the plain generic class, because the
late-bound form carries a class name and no arguments.

**Fix:** let the late-bound type carry the class's type arguments. `// SKIP`
lines in `tests/phpstan_nsrt/generic-static.php`.

## Framework names in strings

No outstanding items.

## Name resolution

### B888. A class-level `@method` or `@property` tag does not override a real member

**Impact: Low · Complexity: Low (needs a decision first)**

```php
/** @method string sayHi() */
class HelloWorld extends ParentClass {} // ParentClass::sayHi(): int
(new HelloWorld())->sayHi(); // got int, PHPStan says string
```

PHPStan lets a class's `@method` tag win over a method from the class itself,
its parent or a used trait, and lets a `@property` tag narrow an inherited
public property when the native type accepts the tag's type (`?int`
re-declared `@property int` reads as `int`).

This deliberately conflicts with an earlier decision: PHP only reaches
`__call()` / `__get()` when no accessible member exists, so PHPantom lets the
real member win. Laravel test bases that carry an imprecise
`@method MockInterface mock(...)` next to the framework's real `mock()` are the
motivating case. `mock_helpers_survive_an_imprecise_method_tag_on_the_test_base`
and `test_property_tag_overrides_inherited_non_public_property` encode it.
Either keep the current rule and drop these cases, or follow PHPStan and
rewrite those tests.

**Cases** (PHPStan `nsrt/`, 5 assertions): `bug-3142.php` (3), `bug-6001.php`, `override-property-union-type-with-tag-subtype.php`.

## Code actions

No outstanding items.

## Miscellaneous

### B960. Project tools never run on a file opened during startup

**Impact: Medium · Complexity: Low-Medium**

A file opened before the startup index finishes gets no PHPStan,
PHP_CodeSniffer, PHPMD or Mago results until it is saved or opened again.
`did_open` schedules them through `schedule_external_diagnostics`, which does
nothing until `init_complete` is set, and the catch-up that runs once it is
set (in `backend/startup.rs`) queues only the native diagnostics of the files
already open. The orca-phpantom plugin lists it among its known gaps: a first
open got no tool results in 90 seconds, and opening the file again later
showed them within 5.

**Fix:** schedule the external tools in the catch-up too. Each tool keeps a
single pending file, so scheduling every open file in turn, as
`run_project_tools_after_trust` does after a trust grant, runs only whichever
came last: queue every open file, or at least run the most recently opened
one.

### B956. A docblock generated on `/**` cannot read the class around the method

**Impact: Low · Complexity: Low**

```php
class Foo {
    /**
    public function total() { return $this->count(); }   // @return mixed, should be @return int
    public function count(): int { return 1; }
}
```

The `/**` being typed is not closed yet, so the file parses to no classes at
all. The return type is inferred from the body with that docblock blanked out,
but against the class list of the text that still has it, so the method has no
enclosing class: anything read through `$this`, `self` or `static` resolves to
nothing, and the `@return` tag falls back to the `mixed` placeholder.

**Fix:** infer the return type against the classes of the blanked text.

### B958. A callback that may never run replaces what its by-reference captures held

**Impact: Low · Complexity: Low**

```php
$last = null;
array_walk($items, function (Item $item) use (&$last): void {
    $last = $item;
});
$last; // Item, should be Item|null ($items may be empty)
```

A callback handed to a call that invokes it before returning (`array_walk`,
`usort`, `array_map`) leaves its captures holding what one run of its body
gives, as a closure literal called where it is written does. The call runs
it once per element, which may be none, so what a capture held before the
call is still one of its values. PHPStan keeps it: what such a call leaves is
the entry its passes over the body settle on, which joins the value from
before the call.

**Fix:** join what the captures held before the call into what the callback
leaves, as for a closure that is only defined, and replace them only for a
closure literal called where it is written.

### B961. Open files keep their diagnostics after a change on disk

**Impact: Medium · Complexity: Low-Medium**

A file created, deleted or changed outside the editor (a generator such as
`artisan make:model`, a branch switch, an edit to `.phpantom.toml`) is
indexed at once, so a class it declares resolves for hover and
go-to-definition. An open file that uses the class keeps reporting
`Class … not found` until it is edited, saved or reopened, though. The
watched-file handler (`on_did_change_watched_files`) only sends
`workspace/diagnostic/refresh`. It neither drops the open files' cached sets
nor queues a pass for them, so the client's re-pull is answered `Unchanged`,
and a push client is sent nothing. The workspace-folder handler follows the
same pattern.

**Fix:** when a batch changed the index, re-diagnose the open files it can
affect through `rediagnose_open_files`, as a save does, before asking the
client to re-pull.

### B962. Another workspace folder shadows the project's own installed packages

**Impact: Low-Medium · Complexity: Low**

```php
// Project B requires acme/lib 1.0; a newer checkout of acme/lib is open beside it.
(new \Acme\Lib\Thing())->oldMethod(); // Method Acme\Lib\Thing::oldMethod() not found
```

Under the `full` and `self` strategies, the other folders an editor lists
join the walk of the project's root, and the project's `vendor/` packages are
merged after that walk, only filling gaps (`index_composer_project`). So a
class a sibling folder declares wins over the version the project installed
and runs, and go-to-definition opens the checkout instead of `vendor/`. The
documentation says such a folder is indexed like an `include` path outside
the project, which only fills gaps after the project and its dependencies.
Only a client that hands one server several folders reaches this. The VS Code
extension gives each folder's server only its own folder.

**Fix:** merge what the walk finds under the other folders after the vendor
packages, filling gaps only, the way `include` paths are merged.

### B963. A file created after startup ranks as project code wherever it lives

**Impact: Low · Complexity: Low-Medium**

A class, function or constant in a file created on disk after startup, in
another folder of a multi-root workspace or added to `vendor/` without a
Composer run, ranks with the project's own code in completion, ahead of PHP's
built-ins and the dependencies, until the server restarts. The watched-file
rescan (`reindex_files_batch`) records no origin for what it indexes, and a
name with no recorded origin counts as project code. A name it indexes again
keeps whatever origin it had, even when the file now declaring it lies
elsewhere.

**Fix:** record the origin of each rescanned file's location
(`package_info_for_path`) beside the names the file wins, as the discovery
walk does, so a symbol ranks the same whether it was found at startup or
later.

### B949. Dividing an integer range by a literal gives `int|float`

**Impact: Low · Complexity: Low**

```php
/** @param int<min, 30> $n */
function f(int $n): void {
    $n / 5;   // int|float, should be float|int<min, 6>
}
```

Division of two literals folds, but a range divided by a literal keeps
neither bound, though the integer results lie in the range divided.

**Fix:** divide the range's bounds by the literal for the integer half of
the result. `// SKIP` lines in `tests/phpstan_nsrt/math.php`.

### B950. The string form of an integer or a float is a bare `numeric-string`

**Impact: Low · Complexity: Low-Medium**

```php
/** @param int<5, 10> $range */
function f(int $i, int $range, float $f, \BcMath\Number $n): void {
    (string) $i;       // numeric-string, should be lowercase-string&numeric-string&uppercase-string
    (string) $range;   // numeric-string, should be '10'|'5'|'6'|'7'|'8'|'9'
    (string) $f;       // numeric-string, should be numeric-string&uppercase-string
    (string) $n;       // string, should be non-empty-string&numeric-string
}
```

Digits have no case, so PHPStan marks an integer's string both lowercase and
uppercase, spells out the strings of a small range, and knows what a
`BcMath\Number` converts to. PHPantom's conversions stop at
`numeric-string`, which also reaches the decimal strings that find an `int`
array key and the scalars a weakly typed property converts.

**Fix:** carry the case accessories on the string forms of numbers, spell
out a small range, and type `BcMath\Number`'s string. `// SKIP` lines in
`tests/phpstan_nsrt/bug-12393b.php`, `bug-12393b-php84.php`,
`array-key-exists.php` and `key-exists.php`.

### B942. Concatenating or interpolating a float zero assumes positive zero

**Impact: Low · Complexity: Low-Medium**

```php
function f(float $n): void {
    if ($n === 0.0) {
        (string) $n;   // '-0'|'0'
        'x' . $n;      // 'x0', should be 'x-0'|'x0'
        "$n";          // '0', should be '-0'|'0'
    }
}
```

`0.0 === -0.0`, so a float zero a comparison narrowed to may have either
sign, and the two print differently. The `(string)` cast reads it that way,
but concatenation and interpolation fold each operand to a single string,
which for a float zero is `'0'`.

**Fix:** let the scalar folds behind concatenation and interpolation take
both spellings of a float zero, the way the cast does.

### B939. `self` in a docblock an override inherits means the called class

**Impact: Medium · Complexity: Low-Medium**

```php
interface Record {
    /** @return array|array[]|self|self[]|null */
    public function relation(string $name): self|array|null;
}
abstract class Base implements Record {
    public function relation(string $name): Record|array|null { return null; }
}
final class Book extends Base {}

$book->relation('author');
// array|array<array>|Book|array<Book>|null, should be array|array<array>|Record|array<Record>|null
```

When an override with no docblock of its own takes a richer `@return` from
an ancestor, the `self` in it is bound to the class the method is called on
instead of the class that wrote the docblock. With a final receiver,
`$r instanceof Author` then narrows to `never` and the member access after it
is reported. This is Yii's `ActiveRecordInterface::relation()`, and it makes
`phpantom_lsp analyze --project-root examples/yii` report `Cannot access
property $name on never` at `src/Catalog/BookCatalog.php:50` instead of
`[OK] No errors`. With `@return array|self|null` the same call gives
`Record|array|null`.

**Fix:** bind a bare `self` in an inherited docblock type to the ancestor
that declared it before the override takes it, leaving `static` and `$this`
to the call site. Check that a fluent interface documented with
`@return self` still chains the way users expect.

### B962. Variable completion offers `$this` by the method around the cursor

**Impact: Low · Complexity: Low**

```php
class Foo {
    public function run(): void {
        $f = static function () { $th| };   // offers $this, which has none here
    }
}
test('it works', function () { $th| });     // Pest: $this is bound, not offered
```

The variable list adds `$this` wherever the cursor sits inside an instance
method's body, and nowhere else. A static closure in such a method has no
`$this`, and a closure a `@param-closure-this` call binds outside one (a Pest
test, a macro registered in a static method) does.

**Fix:** offer `$this` where the type engine finds one: inside an instance
method unless a static closure intervenes, and wherever
`find_closure_this_types` reports a binding.

### B963. Hover finds no variables in an anonymous class written in a method

**Impact: Low-Medium · Complexity: Low**

```php
class Factory {
    public function build(): void {
        $made = new class {
            public function read(): void {
                $plain = new Widget();
                $plain;            // hover: no type, should be Widget
            }
        };
    }
}
```

Inside a method of an anonymous class that is itself written in a named
class's method, hovering a variable shows no type, even one assigned a `new`
expression. `resolve_variable_in_statements` takes the named class's body, and
`resolve_variable_in_members` walks the method around the anonymous class,
which never enters the anonymous class's own method. The same lookup serves
completion and go-to-definition. Diagnostics see the variables, since the
diagnostic walk walks the anonymous class's methods on their own.

**Fix:** in `resolve_variable_in_members`, resolve from the members of an
anonymous class that holds the cursor inside the method body, as
`anonymous_class_body_at` already does for one in top-level code.

### B964. Diagnostics skip `$this` wherever a static method holds a `$this` of its own

**Impact: Low · Complexity: Low**

```php
class Factory {
    public static function build(): void {
        $made = new class {
            public function read(): void {
                $this->missing();                        // not reported
            }
        };
        Binder::bind(function () { $this->missing(); });  // not reported
    }
}
```

The unknown-member check, like the other diagnostic passes that build their
`ResolutionCtx` with `without_this: symbol_map.is_in_static_method(..)`,
takes "there is no `$this`" to hold anywhere inside a static method's body. A
class declared there has a `$this` in its own methods, and so does a closure
a `@param-closure-this` call binds, but nothing read through either is
checked. Written in an instance method, both are reported.

**Fix:** stop setting `without_this` from `is_in_static_method` and let
`resolve_this_subject` ask `find_closure_this_types`, which knows a static
method's body from the classes and bound closures nested in it. Diff the
corpus for the diagnostics that then appear.
