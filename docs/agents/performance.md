# Performance and Recursion

Rules for hot paths, caches, recursion, threads, and hangs. Known instances
and their planned fixes are in [performance.md](../todo/performance.md).

## Fix it for every path, not one

Never guard a performance fix with `is_diagnostic_scope_active()` or a
similar check for which feature is asking. That hides the symptom in one
path (diagnostics) and leaves it live in the others (hover, completion,
go-to-definition). Whoever reports "the analyzer hangs" will report "hover
hangs" next.

A fix for exponential blowup, infinite recursion, or unbounded work must
apply to all paths through the affected code, whatever triggered it. This
matters most in the forward walker
(`src/type_engine/variable/forward_walk/`), which every feature shares.

The same goes for caches: don't activate one only for specific consumers.
When a cache is live for diagnostics but not for completion, completion
repeats the work and can arrive at a different type. A cache that improves
correctness or speed should benefit all consumers.

## Don't use depth caps as a fix

Do not add or raise a `MAX_*DEPTH` constant to fix a stack overflow or a
hang. A cap is a safety net: when it fires, the user silently gets wrong
results (missing completions, false diagnostics, incomplete hovers). Real
PHP rarely nests beyond 10-15 levels in any one dimension, so needing a
higher cap means the recursion is revisiting the same work.

Fix the structure instead:

- **Pre-compute and cache**, e.g. resolve classes up front so member
  lookups never recurse into class resolution. Mago does this.
- **Break cycles with a keyed visited set** that returns a well-defined
  partial result, not an empty one, on re-entry. Phpactor and PHPStan both
  do this.
- **Cache resolved expressions by identity**, so resolving a shared
  sub-expression again is O(1). PHPStan keys by printed expression,
  Phpactor by node identity.
- **Iterate loops to a fixed point**: walk again until the types stop
  changing, not a fixed number of times. Mago bounds the iterations by the
  assignment dependency depth and stops early when nothing changes.

Mago, PHPStan, and Phpactor all use recursive walkers. Recursion is fine;
repeating work inside it is not.

## Don't raise stack sizes to hide recursion

A bigger stack cannot rescue unbounded recursion, and it hides the defect.
If one of our own walkers (the type resolver, the forward walker,
`extract_symbol_map`) overflows, fix the recursion as above, or iterate a
deep left-associative chain instead of recursing into it.

The one legitimate reason for a larger stack is the `mago-syntax` parser.
It bounds its own recursion, but for an 8 MB stack, while spawned threads
and Tokio workers get 2 MB by default. Overflowing aborts the process, and
`catch_unwind` cannot catch it. So:

- Every thread that parses PHP or walks its AST sets its stack to
  `PARSE_WORKER_STACK_SIZE` (`src/lib.rs`). The worker pools in
  `src/parallel.rs` already do; prefer them over spawning your own.
- Don't go above 8 MB. That is the budget the parser is designed for.

## Re-entry guards

Thread-locals are fine and used throughout, but two shapes cause harm:

- **A `Cell<bool>` guard is too coarse.** It cannot tell a cycle on the
  same entity (break it) from nested work on a different one (let it
  through), so it silently drops legitimate work. Key the guard by entity,
  as `RESOLVING_VARS` in `type_engine/variable/resolution/reentry.rs` does.
- **A guard held across an `.await` breaks.** Tokio can resume the task on
  another thread, where the thread-local is missing or belongs to another
  task. Set and clear it within one synchronous call tree.

When re-entry is avoidable, restructure so it cannot happen, e.g. resolve a
right-hand side against an immutable scope snapshot. When it is inherent, as
in mutual class resolution, a keyed visited set is the right tool.

## Don't hold an index lock while loading a class

`find_or_load_class` and the `parse_and_cache_*` functions write to the
`Backend` indexes (`fqn_uri_index`, `uri_classes_index`, `fqn_class_index`).
Calling one while the same thread holds a read guard on such an index
deadlocks. No error is printed: the test or request just hangs, which looks
like an infinite loop.

A guard created in a `match` or `if let` scrutinee can live until the end of
the whole expression, so bind the lookup first:

```rust
let indexed = backend.fqn_uri_index.read().get(fqn).cloned();
match indexed {
    // The guard is gone, so loading a class here is safe.
}
```

## Keep project state on `Backend`

Anything that varies per project (config flags, project classification,
caches) belongs on `Backend` or a struct it owns, not in a static or a
thread-local. Several `Backend`s can share a process and its threads, as
they do under `cargo test`, and global state leaks from one into the next.
