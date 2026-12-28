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

### B1230. A truthy value whose docblock allows only `null` or `false` is `never`

**Impact: Low · Complexity: Medium**

```php
/** @return null */
public function getChild() { /* … */ }

$child = $this->getChild();
if ($child) {
    $child->getItems(); // Cannot call method getItems() on never
}
```

PHP does not enforce the `@return`, so the check shows it is wrong, as an
`instanceof` or `is_*()` check that contradicts a docblock does. Three
reports in Magento core (`Tree/Dbp.php` 231 and 429, `AbstractSidebar.php`
156).

The scope's native bound cannot answer this yet: truthiness and `=== null`
checks do not narrow it, so it is still `mixed` after they ran, and asking
it here would bring back paths two such checks prove dead. Those checks
have to narrow the bound along with the type first.

### B1231. A variable set in a `foreach` with a `break` stays `null` after `!empty($t) && is_array($t)`

**Impact: Medium · Complexity: Medium**

```php
function f($t): void {
    if (!empty($t) && is_array($t)) {
        $d = null;
        foreach ($t as $i) {
            if ($i) { $d = new DateTime(); break; }
        }
        if ($d) { $d->getTimestamp(); } // Cannot call method getTimestamp() on never
    }
}
```

`$d` is `DateTime|null` after the loop. Writing the two checks the other
way round (`is_array($t) && !empty($t)`), or leaving out either the `if` in
the loop or `!empty($t)`, gives the right answer. Seen in Magento's
`Fedex/Model/Carrier.php` 1662.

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

### B1229. Each check on another key of an `object|array` doubles the work

**Impact: Medium · Complexity: Medium**

```php
/** @param stdClass|array<string, mixed> $p */
function insert($p): void {
    if (!empty($p['k0'])) { echo 1; }
    if (!empty($p['k1'])) { echo 1; }
    // … and so on
}
```

With 8, 10, and 12 of these checks, `analyze` on a debug build takes 0.7 s,
7 s, and more than 20 s of CPU. A plain `array<string, mixed>` stays at
0.1 s, so what grows is the union: the two sides of each `if` look to be
kept as separate alternatives instead of being joined, as they are for an
array on its own.

**Real code:** WordPress's `wp_insert_post()`, whose `$postarr` comes from
`sanitize_post()`. It is fast in a full WordPress checkout, but where
`WP_Post` cannot be loaded, `post.php` does not finish within six minutes.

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

### B1230. Property reads and reference lookups in a rebound closure use the class it is written in

**Impact: Low · Complexity: Medium**

```php
class Bound {
    private int $count = 1;
    public function __get(string $name): string { return ''; }
}

class Host {
    /** @param-closure-this Bound $callback */
    public static function bind(callable $callback): void {}
}

class Provider {
    public function boot(): void {
        Host::bind(function (Bound $other) {
            $other->count;   // string, should be int
        });
    }
}
```

The closure runs in the scope of `Bound`, so it reads the property itself
where code of `Provider` would go through `__get()`. Method calls,
visibility diagnostics, hover and go-to-definition already ask for the
bound class (`private_member_owner_at()`, `closure_scope_classes()`). These
still take the class around the closure:

- `resolve_property_read_type()` and `resolve_static_property_read_type()`,
  and the `__set()` test in `property_write_dispatches_to_magic_set()`;
- find references and semantic tokens, which call `private_member_scope()`
  directly;
- member completion's visibility filter, the uncaught-exception analysis,
  and a callable array's method (`with_callable_method()`).

### B1232. Analyzing part of a project reports a private member a closure elsewhere uses

**Impact: Low · Complexity: Medium**

```php
// src/Bound.php
class Bound {
    private function hidden(): void {}   // "Unused method Bound::hidden()"
}

// src/Provider.php
(function () { $this->hidden(); })->call(new Bound());
```

`phpantom_lsp analyze` counts the use, and so does the editor.
`phpantom_lsp analyze src/Bound.php` does not, unless the project is one
whose workspace index a run settles up front (Laravel, Symfony, Twig, Yii).
`user_files_accessing_members()` reads only the files a headless run has
parsed, and `src/Provider.php` is not one of them.

Building the workspace index there is not the fix. It parses files the
configuration excludes in the middle of the pass, and the classes in them
change what other files are judged by: a trait's `$this` takes the type of
every class that uses the trait, test fixtures included.
