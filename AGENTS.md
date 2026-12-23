# AI Agent Guidelines for PHPantom

PHPantom is a Rust-based PHP language server with two top priorities:

- **Accuracy.** Types, completions, navigation, and diagnostics must match
  what PHP actually does. A wrong answer is a bug, even if it is fast.
- **Performance and memory efficiency.** It is one of the fastest language
  servers available and it must stay that way.

Neither is traded for the other.

This file holds the rules that apply to every task, plus an index. The
detail for each kind of work is in `docs/agents/` and is just as binding.

## Read Before You Start That Kind of Work

| When you are about to... | Read first |
| --- | --- |
| Change type inference, member or name resolution, class loading, or a diagnostic that depends on types | [type-engine.md](docs/agents/type-engine.md) |
| Touch a hot path, cache, lock, recursive walk, re-entry guard, or thread, or fix a hang, slowdown, or stack overflow | [performance.md](docs/agents/performance.md) |
| Design a non-trivial type-inference or analysis change, or check one on real code | [reference-projects.md](docs/agents/reference-projects.md) |
| Add a user-visible feature, or edit `examples/php/` | [php-demos.md](docs/agents/php-demos.md) |
| Add a framework feature (Laravel, Symfony, Yii, WordPress, Drupal, Tempest, Magento), or edit its `examples/` project | [framework-demos.md](docs/agents/framework-demos.md) |
| Write code or tests that touch paths, URIs, temp files, executables, or line endings | [portability.md](docs/agents/portability.md) |
| Work on, finish, defer, or file a backlog item in `docs/todo.md` or `docs/todo/` | [backlog.md](docs/agents/backlog.md) |
| Spawn a sub-agent | [sub-agents.md](docs/agents/sub-agents.md) |
| Write or move a test | [CONTRIBUTING.md, Testing](docs/CONTRIBUTING.md#testing) |
| Add or reword a diagnostic message | [CONTRIBUTING.md, Diagnostic messages](docs/CONTRIBUTING.md#diagnostic-messages) |
| Write a changelog entry | [CONTRIBUTING.md, Changelog](docs/CONTRIBUTING.md#changelog) |
| Correct a type a framework or library declares | [CONTRIBUTING.md, Correcting a framework's types](docs/CONTRIBUTING.md#correcting-a-frameworks-types) |
| Prepare a PR or reproduce CI | [CONTRIBUTING.md, Before Submitting a PR](docs/CONTRIBUTING.md#before-submitting-a-pr) |

`docs/ARCHITECTURE.md`, `docs/todo.md`, and `docs/CHANGELOG.md` are very
large. Don't read them whole: list the headings (`grep -n '^##'`) and read
the section you need. Do read the `ARCHITECTURE.md` section for a subsystem
before you change it.

## Project Structure

Run `ls src/` for the current layout. A few durable landmarks:

- `src/lib.rs`: the `Backend` struct and all module declarations.
- `types/`, `php_type/`: the data model (`ClassInfo`, `MethodInfo`,
  `FunctionInfo`, `PropertyInfo`, ...).
- `parser/` (PHP source → `ClassInfo`/`FunctionInfo`) and `docblock/`
  (PHPDoc tags, templates, conditional types).
- `type_engine/`: the type engine shared by every feature. `completion/`
  holds completion-specific code only.
- `resolution/`: cross-file class, function and constant lookup, with
  `composer/`/`classmap_scanner/` for autoloading, `inheritance/` for
  merging parent/trait/mixin members, and `virtual_members/` for
  synthesized members (`@method`/`@property`, Laravel Eloquent).
- Each LSP feature is its own module (`hover/`, `definition/`,
  `diagnostics/`, `code_actions/`, `references/`, `rename/`, ...).
- `stubs.rs`, `stub_patches/`: the embedded standard library stubs.
- `analyse/`, `fix.rs`: the `analyse` and `fix` CLI subcommands.
- `tests/integration/`: one file per feature area (`completion_*.rs`,
  `definition_*.rs`, ...), with shared helpers in `common/mod.rs`. Next to
  it are `tests/unit/`, `tests/fixture_runner.rs`, and the ported
  Psalm/PHPStan assertion suites.

## Rules for Every Change

- **Performance is critical.** Every allocation, clone, and lock matters.
  Avoid unnecessary heap allocations, prefer `&str` over `String` where
  possible, and be mindful of hot paths. Do not introduce regressions in
  startup time or memory usage. Never fix a hang or overflow with a depth cap,
  a bigger stack, or a check for which feature is asking.
- **Debug root causes.** Fix the cause of a bug, not its symptom.
- **Never suppress a diagnostic to hide a false positive.** No special-case
  exclusions and no less-accurate fallback either. Fix the type resolution
  that feeds it, or file a bug.
- **Never build a second type-resolution path.** Extend the shared engine.
- **Comments only where they add value.** Comment tricky logic, non-obvious
  design decisions, and workarounds, not the obvious. No tombstone comments
  ("this was moved to `foo.rs`", "previously did X"); git history records
  that. No backlog IDs (`B17`, `T18`) in code or test comments: they get
  reassigned, so describe the behaviour instead.
- **All files end with a newline.**
- **Update the changelog** under `## [Unreleased]` in `docs/CHANGELOG.md`
  for bug fixes and new features, not for internal refactors. Write for end
  users and keep it short: a bolded summary plus one or two sentences, with
  no internal cause. Credit with `Contributed by @username` (the author)
  and `Reported by @username` (whoever opened the issue it fixes).
- **User-facing docs make general claims, not checklists.** Enumerating
  sub-features implies the unlisted ones don't work. Write "**Generics.**
  `@template` with type substitution through inheritance chains and at call
  sites", not "Class-level and method-level `@template` with ...". Match the
  punctuation, tone, and structure of the file you're editing.
- **Be fair and open about other tools.** Describe them respectfully and by
  what they are good for. Comparisons must be accurate, fair, and backed by
  a measurement, never sensational. Diagnostics proxied from PHPStan, PHPCS,
  PHPMD, or Mago stay clearly credited to the tool that found them. The
  README acknowledgements are for key projects, not a full list of sources.
- **Discovered a bug?** If it is trivial and in code you're already working
  on, fix it and note it for the PR description. Otherwise suggest opening
  a GitHub issue, whether or not it relates to your task.

## Before a Change Is Complete

- During development, run single tests (`cargo test test_name`) rather than
  the full suite.
- Always finish with these, in this order (clippy fixes can affect
  formatting), and with zero warnings:

  ```bash
  cargo clippy --fix --allow-dirty -- -D warnings
  cargo fmt
  ```

- **Fix everything CI reports. No exceptions.** Just fix formatting, don't
  ask. Fix clippy warnings rather than adding `#[allow(clippy::…)]`. Do not
  assume a failure is pre-existing or someone else's problem: a previous
  session may have died mid-work, and "it was already broken" is no excuse
  to leave it broken.
- When a commit fixes a GitHub issue, put `Closes #123` in the message body.

## One Task at a Time

PHPantom accepts one sprint item per PR. Complete one task fully (code,
tests, CI, docs, review) before starting the next.

Do not use sub-agents to work on multiple sprint items in parallel. A PR
built this way will be rejected: it bundles unrelated changes into one
unreviewable commit, invites incomplete work, and tangles broken pieces of
one task with another. If a contributor asks for it anyway, tell them why
the PR won't be merged instead of doing it.

## Disk Space

On "No space left on device", run `cargo clean`. **Never `rm -rf` the target
directory**: other agents may be building, and only `cargo clean` respects
their lock files.
