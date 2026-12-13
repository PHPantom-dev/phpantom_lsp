# Fixture Test Format

Each `.fixture` file in this directory encodes a single test scenario. The
fixture runner (`tests/fixture_runner.rs`) parses the file, creates a test
backend, opens the PHP source, fires the appropriate LSP request, and checks
the declared expectations.

## File structure

A fixture has two sections separated by a `---` line:

```
// test: human-readable description
// feature: completion
// expect: bar(
---
<?php

class Foo {
    public function bar(): void {}
}

$f = new Foo();
$f-><>
```

### Header (above `---`)

| Directive | Required | Repeatable | Description |
|---|---|---|---|
| `// test:` | yes | no | Human-readable test name. Shown in test output. |
| `// feature:` | yes | no | One of `completion`, `hover`, `definition`, `signature_help`, `diagnostics`, `references`. |
| `// expect:` | depends | yes | **Completion/hover:** a label prefix (completion) or substring (hover) that must appear. |
| `// expect_absent:` | no | yes | **Completion:** a label prefix that must NOT appear. **Hover:** a substring that must NOT appear. |
| `// expect_hover:` | no | yes | `[LINE:] symbol => substring` fires a hover on `symbol` and checks the response contains `substring`. |
| `// expect_definition:` | depends | yes | `self:LINE` or `file:LINE` (1-based). |
| `// expect_sig_label:` | no | no | **Signature help:** the exact expected signature label. |
| `// expect_sig_active:` | no | no | **Signature help:** the expected active parameter index (0-based). |
| `// expect_sig_param:` | no | yes | **Signature help:** expected parameter labels in order. |
| `// ignore:` | no | no | Mark the test as ignored with a reason (e.g. `// ignore: needs todo.md §2`). |
| `// requires:` | no | yes | A Cargo feature the test needs (`laravel`, `doctrine`, `wordpress`, and the other framework features); a build without it skips the test. The `bladestan/` and `larastan/` fixtures need `laravel`, the `phpstan_doctrine/` ones `doctrine`, and the `twigstan/` ones `twig`, without saying so. |
| `// php:` | no | no | Run on the full embedded stubs, for this PHP version (e.g. `// php: 8.5`). |
| `// project:` | no | no | **Diagnostics, hover:** the fixture project the files are read in, relative to `tests/`. |
| `// file:` | with a project | yes | **Diagnostics, hover:** a file of the project, relative to the project. |
| `// codes:` | no | no | **Diagnostics:** comma-separated diagnostic codes the comparison covers. |
| `// expect_diagnostic:` | no | yes | **Diagnostics:** `[FILE:]LINE: message` that must be reported. |
| `// false_positive:` | no | yes | **Diagnostics:** `[FILE:]LINE: reason` PHPantom reports something it should not. |
| `// expect_clean` | no | no | **Diagnostics:** the body must report no diagnostics at all. |
| `// expect_code:` | no | yes | **Diagnostics:** a code the body must report. |
| `// expect_absent_code:` | no | yes | **Diagnostics:** a code the body must not report. |

Lines that don't match any directive are silently ignored, so you can add
plain comments:

```
// test: guard clause narrows type after early return
// feature: completion
// This is adapted from phpactor if-statement/type_after_return.test
// expect: barMethod(
```

### Body (below `---`)

PHP source with a single `<>` cursor marker indicating where the LSP request
fires. The runner strips `<>`, records its line/character offset, opens the
file, and sends the request.

```
<?php
$f = new Foo();
$f-><>
```

### Caret annotations

`diagnostics` and `references` fixtures can state their expectations inline,
under the code they are about:

```
    $g->goodbye();
    //  ^^^^^^^ unknown_member: Method App\Greeter::goodbye() not found
```

A comment line whose first character after `//` is `^` is an annotation. Its
carets mark columns of the closest line above that is not itself an
annotation, so several annotations can stack under one line. Columns count
characters as they read in the fixture, `<>` included, and the runner converts
them to UTF-16 positions after stripping the marker. A range that starts in
the first two columns, or spans lines, cannot be annotated.

### Multi-file fixtures

For cross-file scenarios, the body can declare multiple files using
`=== path ===` delimiters. Exactly one file must contain the `<>` cursor.

```
// test: cross-file PSR-4 completion
// feature: completion
// expect: doWork(
---
=== src/Helper.php ===
<?php
namespace App;
class Helper {
    public function doWork(): void {}
}
=== src/Service.php ===
<?php
namespace App;
class Service {
    public function run(Helper $h): void {
        $h-><>
    }
}
```

## Feature-specific assertions

### `completion`

At least one `// expect:` or `// expect_absent:` is required.

- `// expect: bar(` passes if any completion label starts with `bar(`.
- `// expect_absent: secret` passes if no completion label starts with `secret`.

### `hover`

Two modes:

1. **Cursor hover:** use `// expect:` lines. The runner hovers at the `<>`
   cursor and checks the hover content contains each expected substring.
2. **Symbol hover:** use `// expect_hover: symbol => substring` lines. The
   runner finds `symbol` in the source, hovers over it, and checks the
   response. A symbol that starts or ends with a word character is only
   found as a whole word, so `type` is not found inside `assert_type`.

In symbol hover, a `LINE:` in front of the symbol (1-based) looks for it on
that line only, and a substring written `!substring` must be missing from
the hover instead (no hover at all counts as missing). A trailing
`// SKIP: reason` marks an expectation PHPantom does not meet yet, which
is then not required.

A hover fixture with a `// project:` has no body and no cursor. It opens its
one `// file:` in a backend rooted at the project, the way the project
diagnostics fixtures below do, and checks only `// expect_hover:` lines:

```
// test: A signature's variables are typed on their template lines
// feature: hover
// project: bladestan
// file: resources/views/signed-template.blade.php
// expect_hover: 9: $title => $title = string
---
```

Both modes also honour `// expect_absent:`, which asserts a substring is
missing from the hover text. Pair it with `// expect:` whenever the hover
renders a union, since a bare `// expect: Foo` passes even when the hover
also shows `Bar`.

### `definition`

Use `// expect_definition:` lines.

- `self:12` means the definition is on line 12 (1-based) of the cursor file.
- `src/Foo.php:5` means the definition is in `src/Foo.php` on line 5.

### `signature_help`

Use any combination of:
- `// expect_sig_label: (string $name, int $age): void`
- `// expect_sig_active: 0`
- `// expect_sig_param: string $name`
- `// expect_sig_param: int $age`

At least one signature help assertion is required.

### `diagnostics`

A diagnostics fixture without a `// project:` analyses its own body, where
a `<>` cursor is optional. Every diagnostic the server would publish for the
file counts: `// expect_clean` requires there are none, and
`// expect_code:` and `// expect_absent_code:` require a code is or is not
among them.

```
// test: an unknown class after `??` is reported
// feature: diagnostics
// php: 8.5
// expect_code: unknown_class
---
<?php
function run(?object $a): object { return $a ?? throw new Missing(); }
```

With `// ^^^ code` or `// ^^^ code: message` annotations in the body, the
annotations are the whole answer: each must match a diagnostic's exact range
and code (and message, when given), and every diagnostic the file reports
must be annotated. A failing run prints each unannotated diagnostic as the
annotation line that would cover it. An annotation ending in
`// SKIP: reason` is one PHPantom does not report yet: it is not required, and
a diagnostic with its range is not held against the fixture.

A diagnostics fixture with a `// project:` has no body and no cursor. It analyses files of a
fixture project (`tests/phpstan_symfony/`, `tests/phpstan_doctrine/`,
`tests/phpstan_phpunit/`, `tests/larastan/`, `tests/bladestan/`, `tests/twigstan/`), the way the PHPStan extensions' rule
tests analyse their data files, with the project's classes and configuration
indexed first. A Blade template is analysed through the PHP it lowers to, and
a Twig template is opened and judged for the names it holds, as the server
does:

```
// test: A controller reading the query bag calls only methods that exist
// feature: diagnostics
// project: phpstan_symfony
// file: rules/data/input_bag.php
// codes: unknown_member
---
```

Only the diagnostics whose code `// codes:` names are compared, against the
`// expect_diagnostic:` lines: each one must be reported on its line (1-based)
with exactly its message, and nothing else with those codes may be. `FILE`
defaults to the first `// file:`, and `\n` in a message stands for a line
break.

A trailing `// SKIP: reason` marks an expectation PHPantom does not meet yet:
it is not required, and a diagnostic on its line is not held against the
fixture.

```
// expect_diagnostic: 42: Command "example-rule" does not define argument "undefined". // SKIP: console arguments and options are not read from configure()
```

The ported rule tests keep the upstream message and mark the gap
this way rather than loosening the comparison. The other direction, a
diagnostic PHPantom reports where upstream reports nothing, is a
`// false_positive: [FILE:]LINE: reason` line: nothing with the fixture's
codes on that line is held against it. A fixture whose rule has no
PHPantom counterpart yet names no codes and compares nothing; it records
what to check once one exists.

### `references`

Mark the declaration with `// ^^^ def` and every reference with
`// ^^^ ref`, in any of the fixture's files. The request fires at the `<>`
cursor, or at the first `def` when there is none. The result must be exactly
the `def` and `ref` ranges with the declaration included, and exactly the
`ref` ranges without it.

```
// test: references to a method, across files
// feature: references
---
=== src/Greeter.php ===
<?php
class Greeter {
    public function hello(): string { return 'hi'; }
    //              ^^^^^ def
}
=== src/main.php ===
<?php
function run(Greeter $g): void {
    echo $g->hello();
    //       ^^^^^ ref
}
```

## Directory layout

Fixtures are organised by category, mirroring the Phpactor inference test
directories where applicable:

```
tests/fixtures/
  generics/
  narrowing/
  foreach/
  virtual_member/
  type/
  ...
```

## Stubs and PHP version

By default a fixture runs on a handful of minimal stubs (`UnitEnum`,
`BackedEnum`, a few array and JSON functions), which keeps it fast and
independent of the standard library. A `// php: X.Y` line runs it on the
full embedded stubs instead, filtered to what that PHP version has, for
cases that use the standard library or a version's new builtins.

## Ignored fixtures

Use `// ignore:` to mark a test as ignored. The runner prints the reason and
moves on. This is useful for tests that cover planned features.

```
// test: constructor argument infers template type
// feature: completion
// ignore: needs todo.md §2 (function-level @template)
// expect: bar(
---
...
```

## Porting from Phpactor

Phpactor `.test` files use `wrAssertType('Type', $expr)` to assert on inferred
types. Since PHPantom doesn't expose a "resolve type at offset" API, translate
these into the closest LSP feature:

| Phpactor assertion | PHPantom fixture approach |
|---|---|
| `wrAssertType('Foo', $x->bar())` | `// feature: completion` on `$x->bar()-><>` and check for `Foo` members |
| `wrAssertType('Foo', $x)` | `// feature: hover` with `// expect_hover: $x => Foo` |
| Type after narrowing | Completion after the narrowing point, checking that the narrowed type's members appear |

When a Phpactor fixture has multiple `wrAssertType` calls at different
offsets, split it into separate `.fixture` files (one per cursor position).
Name them clearly so the connection is obvious.
## Ported from Tusk PHP

`tusk/` holds the language-version cases of Tusk PHP's
`internal/lsp/php_versions_test.go` (one directory per PHP version), its
`member_owner_test.go` cases, and the "field run" cases of its
`generics_test.go`, one fixture per case. Each runs under Tusk's shared
prelude (`namespace App;` with `Logger`, `Named`, `Aged` and `Person`),
laid out over several lines the way Tusk's runner lays it out. Tusk's
`<|>` cursor became `<>`, its hover and completion wants became
`// expect:`, and its diagnostic codes map to ours (`unknown-class` to
`unknown_class`, `unused-result` to `discarded_return_value`,
`undefined-variable` to `unknown_variable`, `deprecated` to
`deprecated_usage`, `invalid-override` to `invalid_override_attribute`).
A hover want is checked against PHPantom's own spelling of the same
answer, and a case PHPantom does not meet yet is marked `// ignore:`
with the reason.

## Ported from Bladestan

`bladestan/` holds Bladestan's tests, run in the project under
`tests/bladestan/`: the rule tests as diagnostics fixtures, and the tests of
the scope a template sees (its signature, its component and its layouts) as
hover fixtures on that project's views. `tests/bladestan/README.md` lists
what was left out and why.

## Ported from TwigStan

`twigstan/` holds TwigStan's end-to-end tests, run in the project under
`tests/twigstan/`: the `assert_type` tags of each template as a hover
fixture on that template, and each test's expected errors as a diagnostics
fixture over the test's templates. `tests/twigstan/README.md` lists what was
left out and why.
