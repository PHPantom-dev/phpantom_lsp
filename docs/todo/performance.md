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

## Framework support behind Cargo features

The wasm module (`docs/wasm.md`) is 4.22 MiB with Brotli, against 1.92 MiB
for the first wasm build in May 2026. The embedded stubs barely changed
in between; the code section grew from 3.56 MiB to 14.3 MiB. At least
4.95 MiB of that code belongs to framework support a plain-PHP host such
as the PHPStan playground never uses: Laravel (with Blade, Livewire and
Inertia), Symfony (with Twig and Doctrine), Drupal, Magento, Tempest, Yii
and WordPress, plus the dependencies only they need (`oxc_*` for Inertia
pages, `sqlparser` for schema dumps). Leaving them out should
take roughly 1 MiB off the Brotli size.

The goal is a Cargo feature per framework, all of them on by default so
native builds do not change, and a wasm module built without them.
Framework code is called from the core (the parser, the type engine,
virtual members, completion, hover), so a feature should switch off a
module behind one seam, not a `#[cfg]` at every call site: the core asks
a framework hook and gets nothing back when the framework is compiled
out. That is also a clearer layout for the code than today's, where
framework knowledge is reached into from everywhere.

The work is split so two people can carry it in parallel:

1. P103 and P104 in parallel: move shared helpers out of the framework
   modules, so no framework needs another one compiled in just to reuse
   a utility.
2. P102 alone: settle the seam and prove it on one framework.
3. P105 and P106 in parallel: move the remaining frameworks behind the
   seam.
4. P107: build the wasm module without them and measure.

P105 and P106 both edit the core call sites in `completion/`,
`diagnostics/`, `type_engine/` and `symbol_map/`, at different places.
Land them one framework per PR and rebase often rather than keeping two
long-lived branches.

---

## P103. Move the helpers Laravel and Blade share with other frameworks into core

**Impact: Medium-High · Complexity: Medium**

Part of [framework support behind Cargo features](#framework-support-behind-cargo-features).
Can be done in parallel with P104.

Other frameworks call general-purpose code that happens to live in the
Laravel and Blade modules. Magento uses `laravel::find_string_key_usages`
and `find_laravel_string_key_references`; Yii uses `laravel::array_file`
and `laravel::config_values`; Drupal and Symfony use `laravel::helpers`
and the `walk_*_expressions` walkers; Tempest uses
`blade::call_site_inference`, `blade::component_tags` and
`blade::signature`; Twig uses `blade::call_site_inference`; Symfony uses
`blade::typed_receiver`; Doctrine uses `blade::state` and
`laravel::declared_env_value`.

Move each of these into a framework-neutral core module (renaming any
that carry a framework name but are not framework-specific) and update
the callers. No behaviour change. Leave calls that express a real
framework dependency, such as Blade asking Laravel for view data, for
P105.

---

## P104. Move the helpers Symfony, Twig, Drupal, Magento and Doctrine share with other frameworks into core

**Impact: Medium-High · Complexity: Medium**

Part of [framework support behind Cargo features](#framework-support-behind-cargo-features).
Can be done in parallel with P103.

The same problem as P103, for helpers owned by the other frameworks.
`symfony::resources` (mostly `yaml_content_before_comment`) is used by
Drupal and Doctrine; `symfony::translations` and `symfony::routes` by
Twig and Drupal; `symfony::bundles` by WordPress;
`symfony::service_arguments` by Magento; `drupal::hooks` by WordPress,
Yii, Twig and Symfony; `twig::callables` and `twig::variables` by
Symfony and Drupal; `magento::declaration_names` and
`magento::layout_names` by Laravel and Symfony; `doctrine::connection`
by Laravel.

Move the parts that are general-purpose into a framework-neutral core
module and update the callers. No behaviour change. Some of these are
genuine dependencies (Drupal really does use Symfony's container and
routes, and Twig); keep those, and record them as feature dependencies
in P106 instead (for example `drupal = ["symfony", "twig"]`).

---

## P102. Put WordPress behind a Cargo feature and settle the framework seam

**Impact: Medium-High · Complexity: Medium-High**

Part of [framework support behind Cargo features](#framework-support-behind-cargo-features).
Needs P103 and P104 first. P105 and P106 follow the pattern it sets.

Decide how the core reaches a framework that may be compiled out, and
prove it on WordPress, which has the fewest call sites outside its own
module. The suggested shape is a facade module per framework that the
core calls, with a stub of the same signatures returning nothing when
the feature is off. That keeps each framework's migration independent.
A shared hooks trait that every framework implements would make P105
and P106 contend over one interface.

Deliverables:

- A `wordpress` Cargo feature in the default set, with WordPress code
  reachable from the core only through its facade.
- WordPress integration tests gated on the feature.
- A CI job that builds and runs the tests with
  `--no-default-features` (plus whichever non-framework features the
  build needs), so a missing gate fails in CI and not in the wasm build.
- A short note in `docs/ARCHITECTURE.md` describing the seam, for P105
  and P106 to follow.

---

## P105. Put Laravel, Blade, Livewire and Inertia behind Cargo features

**Impact: Medium-High · Complexity: High**

Part of [framework support behind Cargo features](#framework-support-behind-cargo-features).
Needs P102. Can be done in parallel with P106.

Move Laravel (`backend/laravel`, `virtual_members/laravel`), Blade
(`blade`, `formatting/blade`), Livewire and Inertia behind features using
the seam from P102. These are the most widely reached framework modules:
Laravel is referenced from about 190 files outside its own modules and
Blade from about 70. Laravel and Blade depend on each other, so decide
whether they are one feature or `laravel` implies `blade`. Make `oxc_*`
optional under the Inertia feature and `sqlparser` under the feature that
reads schema dumps. Gate the matching integration tests. One PR per
framework where the dependencies allow it.

---

## P106. Put Symfony, Twig, Doctrine, Drupal, Magento, Yii and Tempest behind Cargo features

**Impact: Medium-High · Complexity: High**

Part of [framework support behind Cargo features](#framework-support-behind-cargo-features).
Needs P102. Can be done in parallel with P105.

Move each remaining framework behind its own feature using the seam from
P102, with feature dependencies for the genuine links P104 kept (Twig
and Doctrine under Symfony, Drupal on Symfony and Twig). Gate the
matching integration tests. Land one framework per PR, starting with the
ones with the fewest core call sites (Tempest, Yii, Magento) and leaving
Symfony, which the others build on, for when its dependents are done.

---

## P107. Build the wasm module without framework support

**Impact: Medium-High · Complexity: Medium**

Part of [framework support behind Cargo features](#framework-support-behind-cargo-features).
Needs P105 and P106.

Build the wasm module with the framework features off, and check that
the dependencies only frameworks need (`oxc_*`, `sqlparser`) no longer
appear in it. Measure the module raw, gzipped and with Brotli before and
after, record the result in `docs/wasm.md`, and run
`scripts/wasm-smoke-test.mjs`.

The 4.95 MiB estimate above comes from an unstripped `wasm-release` build
(`CARGO_PROFILE_WASM_RELEASE_STRIP=false`), summing the code-section
bodies of functions whose demangled names (from the `name` section)
mention a framework module or one of those dependencies. It is a lower
bound: framework logic inside shared `Backend` methods is not counted.
If the module is still well above the estimate afterwards, the same
method run again shows which framework logic is left in the core.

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
