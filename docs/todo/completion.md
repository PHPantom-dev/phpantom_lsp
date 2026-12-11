# PHPantom — Completion

Dynamic return type handling for built-in functions, stub attribute
extraction, and argument-level intelligence. Items that are about
_type resolution infrastructure_ (generics, narrowing, conditional
types) live in [type-inference.md](type-inference.md).

Items are ordered by **impact** (descending), then **complexity** (ascending)
within the same impact tier.

| Label      | Scale                                                                                                                  |
| ---------- | ---------------------------------------------------------------------------------------------------------------------- |
| **Impact** | **Critical**, **High**, **Medium-High**, **Medium**, **Low-Medium**, **Low**                                           |
| **Complexity** | **Low** (mechanical/boilerplate, no design decisions), **Medium** (self-contained, follows an existing pattern), **Medium-High** (spans modules, some new design), **High** (shared/core subsystem, correctness or performance tradeoffs), **Very High** (cross-cutting architecture, wide blast radius) |

---

## C1. Array functions needing new code paths

**Impact: Medium · Complexity: High**

These functions have return type semantics that don't fit into either
`ARRAY_PRESERVING_FUNCS` (same array type out) or `ARRAY_ELEMENT_FUNCS`
(single element out). Each needs its own mini-resolver (in
`array_func_rules`) or a stub patch. The key-extracting functions
(`array_keys`, `array_search`, `array_key_first`/`_last`, `key`,
`array_find_key`), `array_fill_keys`, and `min`/`max` are already
handled; the table lists what still resolves to a bare `array` or a
loose type.

| Function                             | Return type logic                                              | PHPStan extension                               |
| ------------------------------------ | -------------------------------------------------------------- | ----------------------------------------------- |
| `array_column`                       | Extracts a column from a 2D array, preserving types            | `ArrayColumnFunctionReturnTypeExtension`        |
| `array_combine`                      | Keys from first array arg, values from second                  | `ArrayCombineFunctionReturnTypeExtension`       |
| `array_fill`                         | `array<int, TValue>` preserving the fill value type            | `ArrayFillFunctionReturnTypeExtension`          |
| `array_flip`                         | Swaps key↔value types (today: `array<int\|string, array-key>`) | `ArrayFlipFunctionReturnTypeExtension`          |
| `array_pad`                          | Union of existing value type + pad value type                  | `ArrayPadDynamicReturnTypeExtension`            |
| `array_replace`                      | Merge-like, preserving types from all args                     | `ArrayReplaceFunctionReturnTypeExtension`       |
| `array_change_key_case`              | Preserves value type, transforms key type                      | `ArrayChangeKeyCaseFunctionReturnTypeExtension` |
| `array_intersect_key`                | Preserves first array's types (missing from `ARRAY_PRESERVING_FUNCS`, unlike `array_diff_key`) | `ArrayIntersectKeyFunctionReturnTypeExtension`  |
| `array_rand`                         | Returns key type of the input array (today: `array\|string\|int`) | `ArrayRandFunctionReturnTypeExtension`          |
| `array_count_values`                 | Returns `array<TValue, int>`                                   | `ArrayCountValuesDynamicReturnTypeExtension`    |
| `compact`                            | Builds typed array from variable names                         | `CompactFunctionReturnTypeExtension`            |
| `count` / `sizeof`                   | Returns precise int range based on array size (today: always `int<0, max>`) | `CountFunctionReturnTypeExtension`              |

---

## C3. Go-to-definition for array shape keys via bracket access

**Impact: Low-Medium · Complexity: Medium**

Array shape keys accessed via bracket notation (`$status['code']`)
have no go-to-definition support. The type comes from a
`@phpstan-type` / `@phpstan-import-type` alias or a direct
`@var` / `@return` annotation resolved to
`array{code: int, label: string}`, but Ctrl+Click on the string
key inside `['code']` does nothing.

Object shape properties (`$profile->name` from
`@return object{name: string}`) already jump to the property key
in the docblock. Extending the same approach to bracket-access
array shapes would require detecting the array key context in the
GTD path (similar to array shape completion) and searching for the
key inside the matching `array{…}` annotation.

The keys of a path `ArrayHelper` reads in a Yii project
(`getValueByPath($data, 'user.settings')`) complete from the same shapes
and jump to the properties they read, but a key that reads an array's
element jumps nowhere for the same reason. Once a shape key has a
declaration to land on, `Backend::yii_array_path_definition` should land
there too, from the type the keys before it reach.

---

## C7. `class_alias()` support

**Impact: High · Complexity: Medium-High**

Resolve `class_alias('OriginalClass', 'AliasName')` so that the alias
name works for completion, go-to-definition, hover, and diagnostics.
PHP's `class_alias()` creates a runtime alias for a class, and many
codebases rely on this for backwards compatibility layers. (Laravel's
facade aliases from `config/app.php` are already resolved separately,
in `virtual_members/laravel/aliases.rs`.)

Today, if a file calls `class_alias('\App\Services\UserService',
'UserService')`, using `UserService` elsewhere produces no completions
and no go-to-definition because PHPantom has no record of the alias.

Legacy code is where this hurts most. Moodle moved its classes into
namespaces and keeps the old names alive with aliases, so the names its
code uses most are aliases:

```php
namespace core;
class url { /* ... */ }
class_alias(url::class, \moodle_url::class);
// lib/accesslib.php, in the global namespace:
class_alias(core\context\course::class, 'context_course', true);
```

On Moodle (56,352 files) 65,308 of `analyze`'s 96,251 diagnostics are
`unknown_class` on these names (`moodle_url`, `html_writer`,
`coding_exception`, `context_course`, `core_component`, ...), and every
member access on them adds a "could not be resolved" diagnostic and gets
no completion. Its bundled Google API client declares 36,582 more
aliases the same way, one per file, so finding them has to stay cheap
on the indexing hot path.

**Implementation:**

1. **Detect `class_alias()` calls** — during AST extraction (in
   `parser/functions.rs` or a new pass), scan for top-level
   `class_alias()` calls whose first two arguments are string literals
   or `Name::class` expressions. The `::class` form is the common one in
   modern code and resolves through the file's namespace and imports
   like any other name written in code, while a string literal is
   already fully qualified.

2. **Store aliases in the use map** — treat each alias as an implicit
   `use OriginalClass as AliasName` entry. This slots into the existing
   class resolution pipeline: when resolving `AliasName`, the use map
   lookup finds `OriginalClass`, and all existing resolution, completion,
   and definition logic works without changes.

3. **Cross-file aliases** — for aliases defined in autoloaded files
   (e.g. a library's bootstrap or compatibility file), the alias
   mapping needs to be stored in `fqn_uri_index` or a parallel index so
   that it's available project-wide. This is the main effort: deciding
   where to persist the alias data and when to scan for it.

4. **Edge cases** — `class_alias` with a variable or concatenated
   string as an argument is not statically resolvable. Only handle
   literal strings, `::class`, and the constant forms Mago's cases
   below list. Conditional `class_alias` calls (inside
   `if (!class_exists(...))` guards) are common and should still be
   processed since the alias is expected to be available at analysis
   time.

Mago's cases (`tests/mago/class_alias.php`, all skipped) are the spec:
aliases of aliases, a string or `__NAMESPACE__ . '\Name'` argument, named
arguments, an aliased trait, enum, parent class and generic class, and
`instanceof` narrowing through an alias.

---

## C8. Filesystem proximity as an affinity tiebreaker

**Impact: Low-Medium · Complexity: Medium**

The affinity table is built from the file's `use` imports and namespace
declaration, which works well when the file already has imports. In
cold-start scenarios (new file, few imports), the affinity table is
sparse and many candidates share the same zero score. Adding a
secondary proximity signal based on the candidate's source file path
would improve ranking in these cases.

The classmap already stores file paths for every autoloaded class.
When two candidates share the same affinity score, prefer the one
whose source file is closer in the directory tree to the file being
edited. This mirrors Phpactor's `SimilarityResultPrioritizer`, which
computes path-segment overlap between the source file and the
candidate file.

**Implementation:**

1. **Compute a proximity score** — given the current file's path and a
   candidate's classmap path, count shared path segments (or use the
   inverse of the differing-segment count). Normalize to a small
   integer range (e.g. 0-99).

2. **Integrate into `class_sort_text`** — add a new dimension after
   `affinity` (the key is currently affinity, demote, gap). This keeps
   it as a tiebreaker within the same affinity bracket rather than
   overriding the namespace-usage signal. Only apply when the affinity
   score is zero or tied.

3. **Pass the current file path** through `ClassCompletionParams` and
   into `ClassItemCtx` so it's available during sort-text construction.

---

## C11. Smarter member ordering after `->` / `::`

**Impact: Medium · Complexity: High**

Members after `->` and `::` are now sorted by kind (constants and
`::class` first, then properties, then methods, with implemented magic
methods pushed below regular methods so `__invoke`/`__toString`/etc.
don't sit at the top of the method list from their leading
underscores), and alphabetically within each group
(`src/completion/builder.rs`, `kind_sort_tier` / `magic_sort_tier`).
That's still not always helpful: large classes (Laravel Eloquent
models, Symfony form builders, PHPUnit test cases) can have hundreds of
members, and the method the user most likely wants is buried
alphabetically among inherited helpers.

This is a longer-term goal that needs design work before implementation.
Possible ranking signals still to explore, on top of the kind/magic
tiering already in place:

- **Visibility**: public members above protected when accessed from
  outside the class hierarchy
- **Declaration origin**: own members above inherited, inherited above
  trait-mixed, trait-mixed above mixin-provided
- **Usage frequency**: members used elsewhere in the current file or
  project rank higher (requires some form of usage tracking)
- **Deprecation**: deprecated members demoted to the bottom
- **Name prefix match**: when the user has typed a partial member name,
  apply match-quality tiering (exact > prefix > substring) similar to
  class-name completion

The right combination of these signals (and their relative weights)
needs experimentation. A next step could be adding declaration origin
on top of the existing kind tiering, which requires no new data and is
straightforward to implement.

---

## C10. Deprecation markers on class-name completions from all sources

**Impact: Low · Complexity: Medium**

Both class-name completion passes (`fqn_uri_index` and stubs) mark a
candidate deprecated when its `ClassInfo` is already loaded
(`find_class_in_uri_classes_index` in `class_completion/mod.rs`),
whatever its source. Classes that have not been loaded yet show no
strikethrough even when they carry `@deprecated`.

For classmap entries, a lightweight byte-level scan of the first
docblock in the file (similar to `detect_stub_class_kind`) could detect
`@deprecated` without a full parse. For stubs, the source is already
in memory and could be scanned cheaply. For fqn_uri_index entries, the
deprecation flag could be stored alongside the file path when the class
is first indexed.

---

## C12. The implicit `$value` of a `set` hook is not offered by variable completion

**Impact: Low · Complexity: Medium**

A `set` hook that declares no parameter list still receives the assigned
value as `$value`:

```php
class Item {
    public Price $label {
        set {
            $this->stored = $value->format();  // `$value` resolves
        }
    }
}
```

The type engine seeds `$value` from the property's declared type, so
hover, go-to-definition, and diagnostics all read it correctly. Typing
`$va` inside the hook body does not offer it, though, because variable
completion is driven by `SymbolMap::var_defs` and there is no `$value`
token in the source to anchor a `VarDefSite` to. A hook that spells the
parameter out (`set(Price $value)`) is offered as usual.

Anchoring a synthetic def site on the `set` keyword is not enough on its
own: `var_defs` offsets are also read as real source ranges by find
references, rename, document highlight, and semantic tokens, so a def
site pointing at a keyword would produce a bogus highlight and a rename
edit that corrupts the hook. The fix needs a def kind those consumers
skip (say `VarDefKind::ImplicitHookValue`) while variable completion
includes it.

---

## C13. `filter_var_array()` and `filter_input_array()` are untyped, `filter_var()` only partly

**Impact: Medium · Complexity: Medium**

```php
$input = ['id' => '7', 'email' => 'x@example.com'];
$data = filter_var_array($input, [
    'id' => FILTER_VALIDATE_INT,
    'email' => FILTER_VALIDATE_EMAIL,
]);
$data['id'];   // nothing: $data is array|false|null; should be array{id: int|false, email: string|false}

filter_var('17', FILTER_VALIDATE_INT);                                  // int|false; should be 17
filter_var(17, FILTER_VALIDATE_INT, ['flags' => FILTER_REQUIRE_ARRAY]); // array<int|false>|false; should be false
filter_var($map, FILTER_VALIDATE_INT, ['flags' => FILTER_FORCE_ARRAY]); // array<int|false>; keeps none of $map's keys
```

`filter_var()` and `filter_input()` have a call-site provider
(`classify` in `src/type_engine/type_ops/call_site_returns.rs`) that reads
the filter and its flags, but it does not evaluate a literal input, does not
know that `FILTER_REQUIRE_ARRAY` on a scalar (or `FILTER_REQUIRE_SCALAR` on an
array) fails, and builds a fresh `array<…>` instead of keeping an array
input's keys. `filter_var_array()` and `filter_input_array()` have no
provider at all, so the shape a definition array describes (per-key filters,
`'options'`, `'flags'`, `$add_empty` adding `null` for missing keys) is lost,
and with it completion and diagnostics on the validated data. PHPStan's
`FilterFunctionReturnTypeHelper` and `FilterVarArrayDynamicReturnTypeExtension`
are the model. PHP 8.5's `FILTER_THROW_ON_FAILURE` flag is not read either, so
the failure value stays in the result although the call throws instead. The
ported cases are skipped in `tests/phpstan_nsrt/filter-var.php`,
`filter-var-array.php`, `filter-input-array.php`,
`filter-var-returns-non-empty-string.php` and `filter-var-php85.php`.

---

## C14. Built-in return types decided by an argument

**Impact: Low-Medium · Complexity: Low**

Each of these resolves to its declared return type where the arguments
decide something narrower (or wider):

| Call | Today | Should be |
| ---- | ----- | --------- |
| `explode($delim, $s, 2)` | `non-empty-list<string>` | `list{0: string, 1?: string}` |
| `count_chars($s, $mode)` | `array<int>\|string` | `array<int, int>` for modes 0-2, `string` for 3-4 |
| `get_headers($url, true)` | `array\|false` | `array<string, list<string>\|string>\|false` |
| `sscanf($s, '%d', $n)` | `$n` untyped | `int\|null`, from the format, as the two-argument form already is |
| `idate('Y')` | `int\|false` | `int` for a valid literal format, `false` for an invalid one |
| `openssl_cipher_iv_length('aes-256-cbc')`, `openssl_cipher_key_length(…)` | `int\|false` | `int` for a known cipher, `false` for an unknown one |
| `class_implements('NotAClass')` | `array<string, interface-string>\|false` | `false` when the string names no class |
| `explode(',', 'a,b,c')`, `explode(',', 'a,b,c', 2)` | `non-empty-list<string>` | `array{'a', 'b', 'c'}`, `array{'a', 'b,c'}`: literal arguments are evaluated |
| `round(123)`, `ceil(123.456)`, `floor(…)` | `float` | `123.0`, `124.0`: a literal is folded |
| `base64_decode('UEhQU3Rhbg==', true)`, `base64_decode($s, 1)` | `string\|false`, `string` | `string` for valid literal input, `false` for invalid; any truthy `$strict` can fail |
| `date('D')`, `$dt->format('D')` | `non-falsy-string` | `'Mon'\|'Tue'\|…`: a format of day names only |
| `pg_result_status($r, PGSQL_STATUS_STRING)` | `string\|int` | `int` by default, `string` for `PGSQL_STATUS_STRING` |
| `intdiv(7, 2)` | `int` | `3`: literals are folded |
| `reset(['a' => 1, 'b' => 'x'])`, `end()`, `array_first()`, `array_last()` | `1\|'x'` | `1`, `'x'`: the first or last entry of a literal array |
| `array_search('1', ['a' => 2, 'b' => 1])` | `'a'\|'b'` | `'b'`: a loose search of a literal array is evaluated |
| `rand($i, 0)` | `0` | `int`: the bounds may come in either order |

A stub patch or a few lines in the call-site provider each. The ported
cases are skipped in `tests/psalm_assertions/function_call.php`,
`tests/phpstan_nsrt/idate.php`, `openssl-cipher-iv-length-php8.php`,
`openssl-cipher-key-length.php`, `class-implements.php`, `explode.php`,
`round.php` (and its two PHP 8 variants), `base64_decode.php`,
`date-format.php`, `pg-result-status.php`, `bug-15347.php`,
`array-shape-key-order.php` and `rand-swapped-arguments.php`, and in Pun's `coverage/date-format-array-fill/types.php`.
