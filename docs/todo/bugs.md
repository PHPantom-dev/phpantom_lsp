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

### B1220. Destructuring into an array element does not update the array

**Impact: Low · Complexity: Low**

```php
$a = ['k' => 1];
[$a['k']] = ['s'];
$a;   // array{k: 1}, should be array{k: 's'}
```

`bind_destructured_pattern` writes variables, properties, and nested
patterns, and ignores an `ArrayAccess` or `ArrayAppend` target. The keys of
such a target are already evaluated there, so the write only has to go
through the path `$a['k'] = …` uses.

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

### B1221. `__call()`'s conditional return type is decided by the wrong argument

**Impact: Low · Complexity: Medium**

```php
class Dynamic {
    /** @return ($name is 'a' ? int : string) */
    public function __call(string $name, array $args): mixed { return 1; }
}

(new Dynamic())->a('b');   // string, should be int
(new Dynamic())->b('a');   // int, should be string
```

A call answered by `__call()` or `__callStatic()` has its own arguments
bound to the handler's parameters. PHP passes the method name as `$name`
and the arguments as one array.

### B1222. A `@method` tag beside a private method of the same name is dropped

**Impact: Low · Complexity: Medium**

```php
/** @method float total() */
class Order {
    public function __call(string $name, array $args): mixed { return 1.5; }
    private function total(): string { return ''; }
}

(new Order())->total();   // string, should be float
```

The tag describes what `__call()` returns for code outside the class.
Merging virtual members keeps only the real method, where a `@property` tag
beside a non-public property is kept as an entry of its own.

### B1225. Visibility checks in a rebound closure use the class it is written in

**Impact: Low · Complexity: Medium**

```php
class Bound {
    private int $count = 1;
    private function hidden(): void {}
}

class Host {
    /** @param-closure-this Bound $callback */
    public static function bind(callable $callback): void {}
}

class Provider {
    private int $own = 1;

    public function boot(Provider $provider): void {
        Host::bind(function (Bound $other) use ($provider) {
            $other->hidden();      // reported, but PHP allows it
            echo $other->count;    // reported, but PHP allows it
            echo $provider->own;   // not reported, but PHP rejects it
        });
    }
}
```

The closure runs in the scope of `Bound`. `inaccessible_member_message()`
and `private_member_owner()` take the class around the closure instead,
and only a receiver written `$this`, `self` or `static` is let through.
What a call returns already uses the bound class
(`find_closure_scope_types()`).

### B1226. `array_map()` in a rebound closure reads `$this` as the class around it

**Impact: Low · Complexity: Medium**

```php
class Item {}

class Bound {
    public function item(int $i): Item { return new Item(); }
}

class Host {
    /** @param-closure-this Bound $callback */
    public static function bind(callable $callback): void {}
}

class Other {}

class Provider {
    public function __call(string $name, array $args): Other { return new Other(); }

    public function boot(): void {
        Host::bind(function () {
            $a = array_map([$this, 'item'], [1]);           // Other, should be Item
            $b = array_map(fn ($i) => $this->item($i), [1]); // Other, should be Item
        });
    }
}
```

The callback's `$this` is looked up on `Provider`, not on what the closure
is bound to, when the elements `$a` and `$b` hold are read.

### B1228. `array_map()` gives no element type for a callable array in a variable or on a `new` expression

**Impact: Low · Complexity: Low**

```php
class Item {}

class Maker {
    public function item(int $i): Item { return new Item(); }
}

function f(Maker $maker): void {
    $callback = [$maker, 'item'];
    $items = array_map($callback, [1]);
    $items[0]->missing();   // not reported: the element has no type

    $others = array_map([new Maker(), 'item'], [1]);
    $others[0]->missing();  // not reported: the element has no type
}
```

`array_map([$maker, 'item'], [1])` gives `Item`. Only a callable written
with a variable or a class name as its receiver is read as the call it
stands for (`named_callable_callee`). `array_callable_return_type` already
answers for the callable's type.
