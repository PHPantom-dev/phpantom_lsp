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

No outstanding items.

## Templates

### B994. A Magento template reached by another spelling of its path is not a template

**Impact: Medium · Complexity: Low**

The component scan in `src/magento/mod.rs` stores each module's and
theme's folder canonicalized. `is_magento_template` turns the document
URI into a path and compares it as written, through `module_at`,
`theme_at` and `strip_prefix`. When the editor spells the path
differently from the canonical form (an 8.3 short name, a symlink or
junction, a different letter case on Windows), the `.phtml` matches no
module or theme, so `$block`, `$this`, `$escaper` and the other engine
variables lose their types. On Windows CI,
`magento_templates::a_template_is_handed_the_engines_variables` fails this
way: the test builds its URI from the raw `tempdir()` path
(`C:\Users\RUNNER~1\...`), and the template reports no diagnostics at all
where it expects the `getCheckoutUrl` one. The other path lookups on these
components (`area_of`, the generated-code check) compare the same way.
Bring the incoming path to the stored spelling (canonicalize it once,
falling back to the raw path for an unsaved file) before matching, so
every lookup on `MagentoComponents` agrees. Then cover it with a test
whose URI is spelled through a symlink.

## Framework names in strings

No outstanding items.

## Name resolution

No outstanding items.

## Code actions

### B980. Inline variable rewrites reads that have to stay a variable

**Impact: Medium · Complexity: Medium**

```php
function f(int $a) {
    $x = 1;
    return isset($x) ? 1 : 0;   // becomes isset(1): a parse error
}
function g() {
    $x = 1;
    $f = function () use ($x) { return $x; };   // use (1): a parse error
}
function h() {
    $x = [1];
    sort($x);                   // sort([1]): by-reference argument
}
function i(int $a) {
    $b = $a;
    $a = 2;
    return $b;                  // return $a: now 2
}
function j(array $items) {
    $x = 1;
    extract($items);            // may overwrite $x
    return $x;                  // return 1
}
```

The action checks that the variable is assigned once and its value is
pure, but not where each read sits or what happens between the
assignment and the read. It should refuse (not offer the action) when a
read is the operand of `isset()`, `unset()` or `empty()`, a closure's
`use`, a by-reference argument or `&` target, or an array write
(`$x[] = …`); when a variable the value reads is written between the
assignment and a read; and when `extract()`, `compact()`, `$$name` or
`get_defined_vars()` can see the variable. Phoxite's
`inline_variable_is_refused_where_the_value_would_change` lists these
(ported in `tests/phoxite/refactor_refusals.rs`, skipped until fixed).

### B981. Extract function accepts selections whose behaviour it changes

**Impact: Medium · Complexity: Medium**

```php
function f($x) {
    if ($x) {          // select the if
        return 1;
    }
    return 2;
}
```

The early return becomes `if (!fGuard($x)) return 1;` with the guard
declared `fGuard(int|float|string|array|false|null $x)` and
`@param 0|0.0|''|'0'|array{}|false|null $x`: the parameter is typed with
what `$x` is *after* the selection (narrowed by the `if`), not what it
is on entry, so `f(true)` or `f(new Foo)` now throws a `TypeError`.

The action is also offered where extracting changes what runs:

- `yield $a;` moves into a function that is now a generator nobody
  iterates.
- `echo $$n;` reads a variable of the caller's scope by name, which the
  new function does not have.
- `$r = &$a;` and `global $g;` are offered but resolve to no edit at all.

Parameters of an extracted function must take the type at the start of
the selection, and selections holding `yield`, variable variables,
reference assignments, or `global`/`static` declarations should not
offer the action. Phoxite's
`extract_method_is_refused_where_control_or_variables_would_change`
lists these (ported in `tests/phoxite/refactor_refusals.rs`, skipped
until fixed).

### B990. Rename does not check whether the new name is taken

**Impact: Medium · Complexity: Medium**

```php
class Repo {
    public function find() {}
    public function load() {}   // rename find() to load: two load()s
}
function slugify() {}
function money() {}             // rename slugify to money: redeclared
function f(string $text) {
    $slug = trim($text);        // rename $slug to $text: merged with
    return $slug;               // the parameter
}
```

A rename applies even when the new name collides with a member of the
same class, one it inherits or uses from a trait, one a subclass
declares, a function or constant of the same namespace, or a variable in
scope. The result is broken or silently different PHP. Refuse such a
rename with a message naming the conflict.

### B991. Renaming an Eloquent column attribute edits one use

**Impact: Low · Complexity: Low**

`$post->published`, a property only the migration (and `$casts`)
declares, passes `prepareRename`, and `rename` changes that one use but
not the `$casts` key, the migration or the other reads. Refuse the
rename for a member that exists only through the model's magic, as for a
Drupal field.

## Miscellaneous

### B992. A lone `\r` is not counted as a line break

**Impact: Low · Complexity: Medium**

The LSP specification ends a line at `\n`, `\r\n` or a bare `\r`, but
`offset_to_position` in `src/text_position.rs` and the line-start tables
beside it break lines only at `\n`. In a file saved with old Mac line
endings, every position after the first `\r` lands on the wrong line, so
diagnostics, edits, highlights and semantic tokens all point at the wrong
place, and an incoming position is read at the wrong offset. Count a bare
`\r` as a terminator in both directions and in every line table, and test
the conversions with LF, CRLF and CR content side by side.
