# Learning From Other PHP Tools

Before inventing a solution to a tricky type-inference problem, or to slow
analysis of pathological source, check how established tools solve it. They
are open source, and PHPantom openly builds on their work (see the
acknowledgements in the README).

- **[PHPStan](https://github.com/phpstan/phpstan-src)**: the gold standard
  for PHP type inference. Narrowing, generics substitution, conditional
  return types, PHPDoc parsing, analysis architecture.
- **[Psalm](https://github.com/vimeo/psalm)**: on par with PHPStan. Best
  for type reconciliation (narrowing through conditions, `isset`, `empty`,
  `in_array`), templates, array shapes, closure inference, and enums. Its
  `$variable => 'ExpectedType'` tests port directly to our assertion runner
  (`tests/assert_type_runner.rs`).
- **[Mago](https://github.com/carthage-software/mago)**: a PHP toolchain in
  Rust. We use several of its crates but run our own type engine. Best for
  idiomatic Rust analysis over the AST we share. Check that a checkout
  matches the crate versions in `Cargo.toml` before relying on parser
  details.
- **[Phpactor](https://github.com/phpactor/phpactor)**: a language server in
  PHP. Completion, go-to-definition, rename, and workspace indexing.
- **[Larastan](https://github.com/larastan/larastan)**: the most complete
  reference for Eloquent relationships, query builders, container bindings,
  and facades. It models Laravel for PHPStan's needs, which differ from
  ours, so verify against the
  [Laravel source](https://github.com/laravel/framework).

These tools can be wrong too. What PHP and the framework actually do is the
final word. If you come across a bug in one of them along the way, mention it
briefly at the end of your work so the user can report it upstream if they
want to. Don't go looking for bugs there or start fixing them unasked.

When you port code or tests rather than an idea, check the project's
license, keep the notices it requires, and credit the source.

## Trying a change on real code

Run `phpantom_lsp analyze --project-root <project> --no-colour` with the
base build and with yours, and compare the diagnostics and the time taken.
For type-engine changes, compare the resolutions as well (see
[Testing](../CONTRIBUTING.md#testing)). [PDepend](https://github.com/pdepend/pdepend)
and [PHPMD](https://github.com/phpmd/phpmd) are good open-source stress
tests for deeply nested code.
