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

### B971. mago-names recurses once per operator of a long operator chain

**Impact: Low-Medium · Complexity: Medium (upstream in mago)**

```php
<?php return 'a' . 'a' . 'a' /* … 75,000 operands … */;
```

mago's parser builds a left-associative chain in a loop, so nothing bounds
how deep its left spine nests, but mago-syntax's generated walker visits a
`Binary` by recursing into its `lhs`: one stack frame per operator, and the
same per link of a fluent chain through a `MethodCall`'s `object`.
`NameResolver::resolve` uses that walker on every file. `ast_index_update_from`
(`src/parser/index_update.rs`) runs it on each parse, and about 35 other
modules, mostly framework scanners, run it again on the files they read
(`with_parsed` in `src/virtual_members/laravel/aliases.rs` is where a Laravel
project's `config/app.php` overflows first). PHPantom's own `Walker` impls
already loop over an operator chain's left spine (`src/ast_walk.rs`), so for
operator chains this is the only recursion that is left.

A release build spends 144 bytes per operator on x86_64 Linux, so `analyze`
aborts with a stack overflow between 50,000 and 75,000 operands, in a plain
project and a Laravel one alike. A debug build spends 384 bytes, so the
20,000-operand chains in `tests/integration/crash_sandbox.rs` take about
7.3 MiB of the 8 MiB stack: on x86_64 Linux the two
`generated_length_operator_chains_do_not_overflow*` tests pass on 7.5 MiB and
overflow on 7 MiB. Larger frames on Apple Silicon push them over, and the
`_framework_scanners` variant overflows in a debug run on macOS (reported on
#610, where the release suite passes).

**Fix:** walk a `Binary`'s left spine, and a member chain's receivers, in a
loop in mago-syntax's walker, keeping the order the recursive walk calls its
hooks in. Neither mago 1.65.1 nor its main branch does yet. Fixed on
https://github.com/AJenbo/mago/tree/syntax-overflow, not yet sent upstream;
bump once a release with it is pinned. Lowering `OPERANDS` in the tests or raising
`PARSE_WORKER_STACK_SIZE` would only hide the crash.

### B1017. A long fluent chain overflows computing the chain's span

**Impact: Low · Complexity: Medium (upstream in mago)**

```php
<?php function f($a) { return $a->b()->b() /* … 75,000 links … */; }
```

mago-syntax's `HasSpan` for a `MethodCall` (and the other member links) joins
`object.span()` with its own end, so a span costs a stack frame per link
below it. `SpineTexts::prime` (`src/symbol_map/extraction/subject_text.rs`)
asks for the outermost link's span while extracting the symbol map, and a
debug `analyze` aborts with a stack overflow on the chain above. This is the
member-chain counterpart of the `Binary::span` cost (#575).

**Fix:** find the chain's start by looping down its receivers instead of
calling `span()` on the outermost link, the way #575 passes an operator
chain's start down, and propose an iterative `span()` upstream.

## Type comparison

No outstanding items.

## Conditional return types

No outstanding items.

## Standard-library return types

No outstanding items.

## Narrowing

### B1006. A check that contradicts a docblock-only type narrows to `never`

**Impact: Medium · Complexity: Medium**

```php
/** @param string $identifier */
function quote($identifier): string {
    if ($identifier instanceof \Zend_Db_Expr) {
        return $identifier->__toString(); // "Cannot call method __toString() on never"
    }
    return $identifier;
}

/** @param HeaderParameterInterface[] $parameters */
function check(array $parameters): void {
    foreach ($parameters as $parameter) {
        if (!$parameter instanceof HeaderParameterInterface) {
            throw new \InvalidArgumentException($parameter->getName()); // on never
        }
    }
}
```

A type only a docblock declares is not enforced: the value can be
anything, and the check is how the code guards against that. Narrowing it
as if PHP had checked it turns the guarded branch into `never`, and every
member access there is reported. A native type is certain, so the same
check against `string $identifier` is dead code and `never` is right
there. Narrow a docblock-only type that the check contradicts to the
checked class (positive `instanceof`) or leave it unnarrowed (negative),
as PhpStorm does, rather than to `never`. 48 reports in Magento core's
baseline, most of them this shape.

## Array types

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

### B1018. Every call of a long fluent chain resolves the whole chain before it again

**Impact: Low · Complexity: Medium-High**

```php
$out = $start->self()->self()->self() /* … 4,000 links … */;
```

A call site is resolved from its text, and the text of a call in a fluent
chain spells every link before it. The argument-count, argument-type and
void-result checks each pass that text to `resolve_callable_target_inner`
(`src/type_engine/call_resolution/callable_target.rs`), and the
unknown-member check passes each access's subject to
`resolve_subject_outcome`. Each of them parses the text into a
`SubjectExpr`, builds `SpineKeys` (`src/type_engine/resolver/chain_keys.rs`)
over every link of the receiver, and only then finds the receiver's answer
in the chain cache. That is linear per call and quadratic per chain. Release
`analyze` of a single file takes 0.7 s at 1,000 links, 2.7 s at 2,000,
11.6 s at 4,000 and 75 s (905 MB peak) at 10,000. Stack samples at 4,000
links fall almost evenly on parsing, freeing the parsed expression, and
`SpineKeys::new`.

**Fix:** resolve a call without re-deriving its receiver link by link.
One way is to look the receiver up by its span, where the call inside it
recorded its result, rather than by its text. Sharing one resolution
between the three callable-target checks would cut the cost by about half,
but it would stay quadratic.
