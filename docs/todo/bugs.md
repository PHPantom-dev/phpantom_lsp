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

### B1209. `int` is rejected where a docblock says `int<min, max>`

**Impact: Low · Complexity: Low**

```php
/** @return int<min, max> */
function f(int $v): int { return $v; } // Return expects int<min, max>, got int
```

A range open at both ends is every `int`, so the comparison should treat
the two as the same type. PHPStan reads the range as plain `int`.

### B1211. `class-string<BackedEnum>` is rejected where `enum-string<BackedEnum>` is expected

**Impact: Low · Complexity: Low**

```php
/** @param enum-string<BackedEnum> $e */
function takes(string $e): void {}
/** @param class-string<BackedEnum> $e */
function f(string $e): void { takes($e); } // expects enum-string<BackedEnum>, got class-string<BackedEnum>
```

Only an enum can implement `BackedEnum`, so the two name the same strings.
`class-string<UnitEnum>` given to a bare `enum-string` is accepted already.

## Conditional return types

### B1218. A spread literal array does not reach a conditional return type

**Impact: Low-Medium · Complexity: Low-Medium**

```php
/** @return ($b is null ? null : string) */
function second(?string $a = null, ?string $b = null, ?string $key = null): ?string { return $b; }

second(...['x', 'y']);             // null, should be string
second(...['x', 'y'], key: 'w');   // null, should be string
```

`$b` is taken as omitted, so the condition tests its default. The entries
of a spread array whose shape is known should be matched to the parameters
in order, string keys by name, and a spread of unknown length should leave
the condition undecided. Marked in `tests/phpstan_nsrt/bug-15778.php`.

## Standard-library return types

### B1207. A built-in's output parameter is checked against the value it is about to overwrite

**Impact: Medium · Complexity: Medium**

```php
$signature = null;
openssl_sign($data, $signature, $key); // Argument 2 ($signature) expects string, got null
```

`socket_recv($socket, $data, …)` with `$data = null` does the same. These
built-ins only write the argument, and starting it at `null` is the usual
way to write the call. The stubs document the written type (`@param string
&$signature`) and the argument check reads it as the accepted type.
`preg_match()` and `exec()` are fine. A by-reference parameter of a user
function with a plain `@param string` is rightly checked, as PHPStan does.

### B1210. `new IntlGregorianCalendar($timezone, $locale)` is reported

**Impact: Low · Complexity: Low**

```php
new IntlGregorianCalendar(IntlTimeZone::createDefault(), 'en');
// Expected 6 arguments, got 2
// Argument 1 ($timezoneOrYear) expects int, got IntlTimeZone
// Argument 2 ($localeOrMonth) expects int, got 'en'
```

All six parameters are optional, the first also takes a timezone and the
second a locale. phpstorm-stubs declares them required and `int`. Correct
it in `src/stub_patches/classes.rs`.

## Narrowing

### B1204. A project's subclass of `SimpleXMLElement` counts as always truthy

**Impact: Low · Complexity: Medium**

```php
class Feed extends SimpleXMLElement {}

function f(Feed $feed): void {
    $empty = (bool) $feed; // typed `true`, but an empty element is `false`
    if (!$feed) {
        $feed;             // the class drops out, though it can get here
    }
}
```

`PhpType::truthiness()` decides from the class name alone, so it knows
the built-in classes that convert to `false` (`GMP`, `BcMath\Number`,
`SimpleXMLElement`, `SimpleXMLIterator`) but not a class extending one.
The two numeric classes are final, so only the XML ones are affected. The
callers that narrow or cast need the hierarchy to answer this.

### B1219. A falsy check on an array entry turns the whole array into `never`

**Impact: High · Complexity: Medium**

```php
/** @param array<string, User> $users */
function f(array $users, string $k): void {
    if (empty($users[$k])) {
        $users; // never, should be array<string, User>
        $y = 1;
    } else {
        $y = 'hit';
    }
    $y;         // 'hit', should be 1|'hit'
}
```

An object is never falsy, so the entry is exhausted, and `mark_exhausted`
(`cond_narrowing/scope_edits.rs`) then sets every container the offset was
read from to `never` and marks the branch unreachable. Both are only right
when the offset must exist (a required shape key, the case the container
loop was added for in `a7db6e29f`). Any other key can be missing, and
reading it gives `null`.

`!$a[$k]`, `$a[$k] == null`, `is_null($a[$k])`, `$a[$k] === false`, the
`else` of `if ($a[$k])`, nested offsets, lists, and `ArrayAccess` objects
all do it: `ArrayObject`, `ArrayIterator`, `SplObjectStorage`,
`SplFixedArray`, and a generic collection that is bare or holds objects.
On an object it reports "Cannot call method … on never"; on an array it is
silent, so hover, completion and later types are wrong with no diagnostic.
`isset()`, `=== null` and `?? null` are right. 1.1.0 kept the container's
type in all of these, but already lost the branch's `$y`.

### B1205. A check that contradicts a docblock type still gives `never` for calls, properties, and array entries

**Impact: High · Complexity: Medium**

```php
/** @return string */
function load() { /* … */ }

$r = load();
if ($r instanceof WP_Error) {
    $r->get_error_message(); // Cannot call method get_error_message() on never
}
```

PHP does not enforce a docblock, so the check should win, as it does for a
`@param` variable and a `foreach` value since `79de0c8b0`. The scope only
records a native bound (`set_native_bound`) for those. Still `never`:

- a variable assigned from a function or method with only a `@return`
- a property with only a `@var` (`$this->d instanceof X`)
- an entry of a docblock-typed array (`$c['a'] instanceof X`)
- `is_object($s)` on a `@param string $s`
- a by-reference parameter passed on to another call before the check
- `$s instanceof X || $s instanceof Y`, which keeps the docblock type
  instead (1.1.0 did that too)

The rest are regressions since 1.1.0, and there are about 50 "on never"
reports across Drupal, WordPress, and Magento core. Not all are this bug:
a conditional `@return` that rules the branch out is right.

### B1208. `is_countable()` does not narrow

**Impact: Medium · Complexity: Low**

```php
function size(iterable $it): int {
    return is_countable($it) ? count($it) : 0; // expects Countable|array, got iterable
}
```

The true branch should be `array|(Traversable&Countable)`. The same goes
for a `Traversable` subject. Nothing in `src/` handles the function.

### B1215. The false branch of a `static` assertion rules out the receiver's class

**Impact: Low-Medium · Complexity: Low**

```php
class User {
    /** @phpstan-assert-if-true static $x */
    public function same(object $x): bool { return $x instanceof static; }
}

function f(User $u, User|Other $o): void {
    if ($u->same($o)) { return; }
    $o;   // Other, should be User|Other
}
```

`$u` may be an object of a subclass, so a plain `User` fails the check.
`static` may only be ruled out when the receiver's class is final. Marked
in `tests/psalm_assertions/assert_annotation.php`.

## Array types

No outstanding items.

## Enums

No outstanding items.

## Laravel

No outstanding items.

## Blade

No outstanding items.

## Templates

### B1206. A template bound to a literal rejects an argument read through two properties

**Impact: Medium · Complexity: Medium**

```php
/**
 * @template T of int|float
 * @param T $a
 * @param T $b
 * @return T
 */
function larger(int|float $a, int|float $b): int|float { return $a > $b ? $a : $b; }

larger(0, $state->view->selected - 1); // Argument 2 ($b) expects 0, got int
```

`T` is bound to `0` from the first argument alone. With `$n`, `$n - 1` or
`$view->selected - 1` as the second argument it is `int`, so the type of
the longer property chain is probably not available when the template is
bound, though the argument check has it.

## Framework names in strings

No outstanding items.

## Name resolution

No outstanding items.

## Code actions

No outstanding items.

## Workspace indexing

No outstanding items.

## Miscellaneous

### B1212. Untyped properties computed from each other make a file take minutes (`analyze` on Moodle does not finish)

**Impact: High · Complexity: High**

```php
class T {
    public $a; public $b; public $c;
    public function m(array $rows): void {
        foreach ($rows as $v) {
            if ($v['k0']) { $this->a = $this->b + $v['w0']; if ($this->a > 0) { $this->b = $this->a; } }
            if ($v['k1']) { $this->b = $this->c + $v['w1']; if ($this->b > 1) { $this->c = $this->b; } }
            // … and so on
        }
    }
}
```

With five such properties, 10, 20, and 40 of these lines take 1.4 s, 6.2 s,
and 29 s of CPU on a debug build. Before `5abd49ba7` ("Loosely declared
properties typed from what their class assigns") the same files took under
0.3 s. The loop is not needed. Typed properties and local variables are not
affected.

A read of a property with no declared class walks every method that assigns
it, up to each assignment (`property_assignments.rs`). Each assigned value
that reads another such property starts the same walks again, and
`MAX_PROPERTY_ASSIGNMENT_DEPTH` bounds that nesting without bounding the
work. The result only ever adds classes, so an assignment whose value cannot
be an object (arithmetic, concatenation, a comparison, a literal) needs no
walk, and the assignments of one method could be read in one walk.

**Real code:** TCPDF's `tcpdf.php`, which Moodle bundles. `analyze` on
Moodle finishes every other file and then sits on this one for more than
ten minutes. Its `closeHTMLTagHandler()` alone went from 1.4 s to 23 s with
that commit. 1.1.0 (release build) does not finish the whole file within 85 s
either, so check the whole file after the fix, not only the method.

### B1213. A nested property written by a called method keeps its old value

**Impact: Medium · Complexity: Medium**

```php
final class Persister {
    public function __construct(public Ctx $ctx) {}
    private function alias(): string { $this->ctx->leaf->n = 1; return 'x'; }

    public function build(): void {
        $this->ctx->leaf->n = 2;
        $this->alias();
        $this->ctx->leaf->n;   // 2, should be int
    }
}
```

It happens only when the called method returns a value: with `: void` the
write is seen, and so is a write to a property of `$this` itself. It is the
same for a call on another object (`$r->a2()`), and in the branch of an
`if` whose condition is the call. The stale literal then makes a correct
comparison or argument look wrong. Marked in
`tests/psalm_assertions/method_call.php`.

### B1214. A `?->` call on a property of a nullable object loses the `null`

**Impact: Medium · Complexity: Low**

```php
final class Holder { public function __construct(public Item $item) {} }

function f(?Holder $h): void {
    $h->item?->get();   // bool, should be bool|null
}
```

Reading `item` from `null` gives `null` (with a warning), and `?->` then
gives `null`. A property read the same way (`$h->item?->flag`) and
`$h?->item->get()` are right. Marked in
`tests/psalm_assertions/property_type.php`.

### B1216. A private method called from outside is used where `__call()` answers

**Impact: Low-Medium · Complexity: Low**

```php
class Dynamic {
    public function __call(string $name, array $args): int { return 1; }
    private function hidden(): string { return ''; }
}

(new Dynamic())->hidden();        // string, should be int
(new Dynamic())->hidden(...)();   // string, should be int
```

PHP calls `__call()` for a method the calling scope cannot reach, and
`__callStatic()` for a static call. Marked in
`tests/psalm_assertions/closure.php`.

### B1217. `$i++` inside a dynamic member name is not applied

**Impact: Low · Complexity: Low**

```php
$i = 0;
echo $counter->{$names[$i++]};
$i;   // 0, should be 1

$k = 0;
$classes[$k++]::$total++;
$k;   // 0, should be 1
```

The expression that names the member, and the one that gives the class of a
static access, are not walked for what they assign. `$counters[$i++]->count`
is right. Marked in `tests/psalm_assertions/property_type.php`.
