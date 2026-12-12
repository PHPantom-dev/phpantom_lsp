# PHPantom — Performance

Internal performance improvements that reduce latency, memory usage,
and lock contention on the hot paths. These items are sequenced so
that structural fixes land before features that would amplify the
underlying costs (parallel file processing, full background indexing).

Items are ordered by **impact** (descending), then **complexity** (ascending)
within the same impact tier.

An item belongs here only when it saves at least 7% memory or 4% time
on a realistic use case, or 8% for a High or Very High complexity
change. Trivial fixes are batched and made without being weighed
against that bar.

| Label      | Scale                                                                                                                  |
| ---------- | ---------------------------------------------------------------------------------------------------------------------- |
| **Impact** | **Critical**, **High**, **Medium-High**, **Medium**, **Low-Medium**, **Low**                                           |
| **Complexity** | **Low** (mechanical/boilerplate, no design decisions), **Medium** (self-contained, follows an existing pattern), **Medium-High** (spans modules, some new design), **High** (shared/core subsystem, correctness or performance tradeoffs), **Very High** (cross-cutting architecture, wide blast radius) |

---

## P102. Put framework support behind Cargo features

**Impact: Medium-High · Complexity: High**

The wasm module (`docs/wasm.md`) is 4.22 MiB with Brotli, against 1.92 MiB
for the first wasm build in May 2026. The embedded stubs barely changed
in between; the code section grew from 3.56 MiB to 14.3 MiB. At least
4.95 MiB of that code belongs to framework support a plain-PHP host such
as the PHPStan playground never uses: Laravel (with Blade, Livewire and
Inertia), Symfony (with Twig and Doctrine), Drupal, Magento, Tempest, Yii
and WordPress, plus the dependencies only they need (`oxc_*` for Inertia
pages, `sqlparser` for schema dumps). Leaving them out should
take roughly 1 MiB off the Brotli size.

Give each framework a Cargo feature, all of them on by default so native
builds do not change, and build the wasm module without them. Framework
code is called from the core (the parser, the type engine, virtual
members, completion, hover), so a feature should switch off a module
behind one seam, not a `#[cfg]` at every call site: the core asks a
framework hook and gets nothing back when the framework is compiled out.
That is also a clearer layout for the code than today's, where framework
knowledge is reached into from everywhere.

The figure above comes from an unstripped `wasm-release` build
(`CARGO_PROFILE_WASM_RELEASE_STRIP=false`), summing the code-section bodies
of functions whose demangled names (from the `name` section) mention a
framework module or one of those dependencies. It is a lower bound:
framework logic inside shared `Backend` methods is not counted. Measure
the module raw, gzipped and with Brotli before and after, and run
`scripts/wasm-smoke-test.mjs`.

---

## P101. Build the wasm module for size

**Impact: Medium · Complexity: Low**

`[profile.wasm-release]` uses `opt-level = "s"` and thin LTO. With
`opt-level = "z"`, `lto = "fat"` and `codegen-units = 1` the module goes
from 24.65 MiB raw, 6.11 MiB gzipped and 4.22 MiB with Brotli to
20.21 MiB, 5.03 MiB and 3.65 MiB (13.5% off the Brotli size), and still
passes `scripts/wasm-smoke-test.mjs`. `opt-level = "s"` with fat LTO
alone saves almost nothing, and `wasm-opt -Oz` on today's module saves
2 MiB raw but grows the gzipped size, so neither is worth adding.

Two things to check before switching: request latency in the browser
(the smoke test only shows the module still works, and `"z"` trades
speed for size), and the release workflow's wasm build time, which went
from about 2 to 7 or 8 minutes on a loaded machine.

---

## P103. Read the stubs' version tags and class headers at build time

**Impact: Medium · Complexity: Low-Medium**

An idle server on an empty project has 43.0 MB RSS, against 30.2 MB for a
build without stubs. 8.8 MB of the difference is the embedded stub
source, all of it paged in at startup by two text scans:
`set_php_version` (`src/backend/settings.rs`) runs `removed_stub_names`
and `newer_stub_names` over every stub file for the
`@removed`/`@since` name sets, and `scan_header_subtypes`
(`src/subtype_index.rs`) reads the class headers of every stub file.
Each alone touches more than 90% of the source. On a 200-file Symfony
application the stubs are about 10% of RSS, most of it this source.
Those pages are file-backed and clean, so the kernel can drop them under
pressure, but they count in RSS.

Have `build.rs` run both scans and write what they find into `OUT_DIR`:
for each stub file, the names it declares with their `@since` and
`@removed` versions and the newer member names, and its class headers.
Both are version-independent; `set_php_version` then filters the
generated tables for the target version, and the header scan reads the
generated headers. `build.rs` cannot call into the crate, so keep the
scanning functions in a dependency-free source file that both include
(`#[path = …] mod …;` in `build.rs`) rather than writing a second copy
that drifts. Stub paths and Composer stub packages keep their runtime
scans.

Measure the idle RSS before and after, and which stub pages are resident
(the present bit in `/proc/<pid>/pagemap`, readable without privileges,
over the file ranges of the embedded stubs): afterwards only the stub
files something parsed should be.

---

## P94. mago's PHPDoc lexer searches the rest of a docblock for every `//` comment

**Impact: Low · Complexity: Low (upstream mago)**

`DocblockLexer::read_line_comment` in `mago-phpdoc-syntax` ends a `//`
comment at the next newline or `*/`, whichever comes first, but finds the
`*/` with `memmem::find` over everything left in the docblock. A docblock
with many comments is quadratic in its length. `read_string` does the same
for a string that never closes.

Symfony's generated `config/reference.php` is the case in practice: one
100 KB class docblock whose array shapes carry 800 `// Default: …`
comments. A release build lexes it in about 1.3 ms (0.5 ms with the
comments removed), so the cost is small there, but a build with an
unoptimised `memchr` took 130 ms per parse. The dev profile now builds
`memchr` optimised, which hides it.

**Fix:** search for `*/` only up to the newline, in mago. Merged upstream
in [carthage-software/mago#2974](https://github.com/carthage-software/mago/pull/2974)
and released in mago 1.65.1, so it lands with the bump from 1.64.0. Then drop the
`[profile.dev.package.memchr]` override from `Cargo.toml` if the dev
build no longer needs it for speed.

---

## P93. A `foreach` over a short list of literals walks its body once more per entry

**Impact: Medium · Complexity: Medium**

```php
foreach ([0, 1] as $minor_version) {
    foreach ([0, 1] as $patch_version) {
        foreach (['-alpha1', '-beta1', ''] as $extra_version) {
            $this->setProjectInstalledVersion("8.$minor_version.$patch_version" . $extra_version);
            $this->standardTests();
            $this->assertUpdateTableTextContains('Up to date');
            // … five more assertions
        }
    }
}
```

A `foreach` over a list of up to eight literals is walked to its fixed point
and then once per entry (`unrolled_literal_foreach`), and two such loops
unroll inside one another. A body under two of them is walked at least
(1 + n) × (1 + m) times, 81 with eight entries each, and every walk
resolves each call in the body again.

On `projects/drupal` (debug `analyze`, 2026-12-02) the per-entry walks are
5.4% of the time spent in files (992 s to 1,045 s summed over them), nearly
all of it in a handful. `UpdateSemverTestBaselineTrait.php`, whose test
methods are loops like the one above, goes from 0.5 s to 16 s,
`ViewsDataHelper.php` from 0.2 s to 10 s and `FileManagedFileElementTest.php`
from 0.3 s to 3.3 s. An editor opening one of them waits that long for its
diagnostics.

The per-entry walks only change what the loop leaves behind when something
the body writes depends on which entry is bound. The body above writes
nothing at all, and its eight calls are resolved dozens of times over for
the same answer.

Walk per entry only when it can matter: when the body assigns something
that reads the loop's variables, which `loop_assignments` already works out
for the fixed-point walk without resolving a type. If bodies that do
qualify are still slow, the calls in them resolve the same way on every
walk unless an argument's type changed, which a walk could remember.

**Where to look:** `unrolled_literal_foreach` in
`src/type_engine/variable/forward_walk/foreach.rs`, `loop_assignments` in
`src/type_engine/variable/forward_walk/assignment_deps.rs`.

---

## P87. A run of conditional appends to one array is polynomial in its length

**Impact: Medium · Complexity: High**

```php
$catalog = [];
if ($user->hasPermission('access', 'catalog/category')) {
    $catalog[] = ['name' => …, 'href' => …, 'children' => []];
}
if ($user->hasPermission('access', 'catalog/product')) {
    $catalog[] = ['name' => …, 'href' => …, 'children' => []];
}
// … ninety of these in OpenCart's admin/controller/common/column_left.php
```

A synthetic file with N such blocks takes 0.01 s at N = 20, 0.57 s at
80 and 9.4 s at 160 (release `analyze`). OpenCart's `column_left.php`
alone takes 2.2 to 3.3 s, the whole tail of that project's analysis; the
rest of its 1,872 files finish in under 0.6 s. An editor opening the
file waits as long for its diagnostics.

Nearly all of it is in `ScopeState::merge_branch`. Each condition that
narrows something (a call key, `$s === 'x'`; a bare `bool` does not)
records an implied narrowing whose trigger is the holder's whole shape
at that point. Every later join re-asks each accumulated proof whether
it survives (`join_implied_narrowings` → `disjoint` → `shape_is_subshape`),
and those proofs never lapse, so a join costs O(N) proofs times an O(N)
shape comparison. `ResolvedType::drop_subsumed_entries` in `merge_local`
spends the rest comparing the same shapes. The shape comparison itself
allocates: `runtime_shape_keys` formats every positional key with
`to_string` and `KeyPositions::find` builds a `HashMap` per call.

Writes below two keys of one array grow the same way, since each `if`
leaves one shape whose nested entries gain an optional key:

```php
$form = ['x' => ['k' => 0], 'y' => ['k' => 0]];
if ($on['c0']) { $form['x']['a0'] = 1; $form['y']['b0'] = 's'; }
if ($on['c1']) { $form['x']['a1'] = 1; $form['y']['b1'] = 's'; }
// … N of these
```

Debug `analyze` (2026-12-02) takes 1.8 s at N = 100, 5.5 s at 200, 14 s
at 400 and 40 s at 800. Under one shared `bool $flag` instead of a
condition per `if`, 400 of them take 37 s, where the build before nested
shapes joined took 236 s for the same file.

Fix the growth, not the constant. Each old proof stays live because
the fall-through path still holds the shape its trigger names, so
lapsing them on reassignment alone is not enough; the join needs a way
to settle a proof once instead of re-proving it at every later join
(remember which proofs were already shown to survive against a holder
value that has not changed since). Making the shape comparison
allocation-free is worth doing on its own, but leaves the curve where
it is.

**Where to look:** `join_implied_narrowings` in
`src/type_engine/variable/forward_walk/scope_state/proofs.rs`,
`shape_is_subshape` in `src/php_type/subtype.rs`, `runtime_shape_keys`
in `src/php_type/shape_keys.rs`.

---

## P90. A long `if`/`elseif` chain grows slightly faster than its length

**Impact: Low-Medium · Complexity: Medium**

The `elseif_literals` shape in `benches/scaling.py` (one function, an
`if`/`elseif` chain of N arms each assigning a different string literal
to the same variable) doubles its time by 2.15 to 2.4 when N doubles
(release build, 2026-11-07), and the ratio rises with N: 2.15 to 2.39 at
N = 4,000, 2.27 to 2.41 at N = 8,000. The same lookup written as a
`switch` (`switch_literals`) stays near 2.1 at every size, as do the
other enforced shapes. A debug build shows a flat 2.1 for both, so the
extra cost is small next to the linear work and only shows once release
optimisation shrinks that.

It matters mostly because it sits close to the check's 2.5 limit: a
slower CI runner pushes it to 2.42 to 2.52, which fails the scaling job
on unrelated pull requests. Raising N or retrying does not help, since
the ratio grows with N.

Not profiled yet. The likely suspect is the join after each arm: the
variable's type is a union that gains one literal per arm, so a join
whose cost is linear in the union's size makes the chain quadratic,
where the `switch` path may merge its arms once. Profile a single-file
`analyze` of the shape at N = 8,000 to confirm before changing anything.

**Where to look:** the `if`/`elseif` handling and `ScopeState::merge_branch`
in `src/type_engine/variable/forward_walk/`, against how `switch` arms
are merged.

---

## P95. Checking the members of a long fluent chain is quadratic in its length

**Impact: Low-Medium · Complexity: Medium-High**

```php
<?php function f($a) { return $a->b()->c->b()->c /* … 10,000 links … */; }
```

A debug `analyze` of that file takes 137 s at 10,000 links and 315 s at
15,000 (2026-12-10). Generated code writes chains this long (database
dumps as one `insert()` chain with a `values([...])` link per row), and
the `method_chain` shape in `benches/scaling.py` is marked `known_slow`
for this.

Nearly all of it is in the unknown-member diagnostic. Each link's
`MemberAccess` span carries its subject as text, which is the whole chain
before it, and `UnknownMemberPass::resolve_subject` resolves each one on
its own: `resolve_subject_outcome` parses the text back into a
`SubjectExpr` (`SubjectExpr::parse`) and `SpineKeys::new` builds a cache
key for every link of that spine. The chain cache then answers each
prefix cheaply, but parsing and keying an O(N) text for every one of N
links is O(N²).

**Fix:** resolve a chain once, from its outermost link, and hand every
link the type of the link before it, or let a link's subject refer to the
link before it instead of spelling the whole prefix, so a link costs the
same however long the chain in front of it is. Then drop `known_slow`
from the `method_chain` shape.

**Where to look:** `resolve_subject` in
`src/diagnostics/unknown_members/mod.rs`, `resolve_subject_outcome` in
`src/type_engine/resolver/subject_outcome.rs`, `SpineKeys` in
`src/type_engine/resolver/chain_keys.rs`.

---

## Appendix: Profiling

### Commands

```sh
# Flat profile of a whole-project run. The release build has symbols but
# no debug info or frame pointers, so for call graphs build with
# RUSTFLAGS="-C force-frame-pointers=yes" and record with `-g`.
perf record -F 999 -- ./target/release/phpantom_lsp analyze \
  --project-root <dir> --no-colour

# Text report (top functions):
perf report --stdio --no-children --sort symbol | head -80

# Flamegraph (requires the `flamegraph` crate or perf-tools):
perf script | flamegraph > /tmp/phpantom.svg

# Instantaneous CPU utilisation over a run (% of one core, sampled
# every 0.5 s), for machines where perf is unavailable
# (kernel.perf_event_paranoid > 2):
./target/release/phpantom_lsp analyze --project-root <dir> --no-colour \
  >/dev/null 2>&1 & PID=$!; prev=0
while kill -0 $PID 2>/dev/null; do
  cur=$(awk '{print $14+$15}' /proc/$PID/stat 2>/dev/null) || break
  [ -n "$cur" ] && echo $(( (cur - prev) * 2 )); prev=$cur; sleep 0.5
done
```

### Memory

```sh
# Per-store deep-size audit printed at the end of `analyze`. The feature
# installs a counting allocator, so build it into its own target dir to
# keep the normal binary untouched.
cargo build --features mem-audit --target-dir target/memaudit
PHPANTOM_MEM_AUDIT=1 target/memaudit/debug/phpantom_lsp analyze \
  --project-root <dir> --no-colour
```

The audit walks every long-lived store with shared `Arc`s counted once,
then drops each store in turn and reports the exact bytes released. For
an editor session, `LspClient` in `benches/memory_usage.py` can drive the
server (initialize, wait for indexing, open, hover) while you sample
`VmRSS`. The two differ: a large Laravel app settled at 842 MB in the LSP
against a 1,016 MB peak for `analyze`.

Use heaptrack only on small projects (around 100 MB peak), and run it
inside `systemd-run --user --scope -p MemoryMax=8G`. Its bookkeeping
scales with the allocation count, and on a large Laravel app it exhausted
a 64 GB machine.

### Growth checks

A whole-project profile hides a cost that only grows on one unusual
input. Generate the input at N and 2N (a long top-level script, a
`switch` over N distinct literals, N conditional writes to one array)
and compare the two times: doubling N should roughly double the time.
