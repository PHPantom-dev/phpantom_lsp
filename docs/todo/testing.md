# PHPantom — PHPUnit & Pest

Known gaps in PHPantom's support for test code. What works today:
PHPUnit's assertions narrow types; data providers, `@depends`, and
coverage metadata navigate, rename, and report a name that matches
nothing; a data provider PHPUnit cannot call and a `setUp()` or
`tearDown()` that skips the parent's are reported; a class shows a lens
listing the tests that cover it or are named after it, and a test one
back to its class, and a class without a test can have one created;
Pest closures know the test case `Pest.php` binds them to; Mockery mocks
keep the mocked class, and Prophecy prophecies offer its methods; and
the method a PHPUnit or Mockery expectation names by string completes,
navigates, renames, and is reported when the mocked class has no such
method.

PHPStan's PHPUnit extension (`phpstan/phpstan-phpunit`) is the
checklist of what a test author expects from diagnostics; PhpStorm's
PHPUnit support and Phpactor's PHPUnit and Prophecy integrations are
what they expect from an editor.

Items are ordered by **impact** (descending), then **complexity** (ascending)
within the same impact tier.

| Label      | Scale                                                                                                                  |
| ---------- | ---------------------------------------------------------------------------------------------------------------------- |
| **Impact** | **Critical**, **High**, **Medium-High**, **Medium**, **Low-Medium**, **Low**                                           |
| **Complexity** | **Low** (mechanical/boilerplate, no design decisions), **Medium** (self-contained, follows an existing pattern), **Medium-High** (spans modules, some new design), **High** (shared/core subsystem, correctness or performance tradeoffs), **Very High** (cross-cutting architecture, wide blast radius) |

---

## Out of scope for the server

**Running tests.** A test explorer, gutter run buttons, and re-running
one data set are what PHP Tools and PhpStorm offer, but LSP has no
request for them. They belong in the editor extensions (the VS Code
Testing API, Zed runnables), which is a separate decision from anything
in this document.

---

## TS5. Assertion libraries

**Impact: Low-Medium · Complexity: Low**

webmozart/assert, beberlei/assert, and azjezz/psl narrow through the
`@psalm-assert` / `@phpstan-assert` annotations they ship, which the
engine reads. Nothing tests them by name, so the README cannot claim
them. Add an assertion fixture per library covering the common forms
(`Assert::string()`, `Assert::isInstanceOf()`, `Assert::notNull()`,
`Assert::allIsInstanceOf()` and the `nullOr*` variants,
`Psl\Type\shape()->coerce()`), and file each one that fails as a bug.

---

## TS11. Mock unions in property docblocks

**Impact: Medium · Complexity: Low-Medium**

```php
/** @var \Drupal\Core\Entity\EntityTypeManagerInterface|\PHPUnit\Framework\MockObject\MockObject */
protected $entityTypeManager;

protected function setUp(): void {
    $this->entityTypeManager = $this->createMock(EntityTypeManagerInterface::class);
}

public function testLoad(): void {
    new Loader($this->entityTypeManager);   // expects EntityTypeManagerInterface, got …|MockObject
}
```

Before PHPUnit types could be intersections, a mock property was
documented as a union of the mocked class and `MockObject`, and
Drupal's tests and many older suites still are. Read as written, the
union fails every parameter that takes the mocked class. PHPStan's
PHPUnit extension (`MockObjectTypeNodeResolverExtension`) reads a
docblock union that names `MockObject` or `Stub` as the intersection of
its members, which is what the property holds. Do the same when a
docblock type is resolved. Inside the method that assigns the mock the
assignment already narrows it, so the reports are on the other test
methods.

A property typed natively as well, `/** @var Product|MockObject */` on
`private MockObject $product`, loses `Product` altogether: `Product` is
not a `MockObject`, so `resolve_effective_type_typed` keeps the native
type. Read as an intersection, the docblock refines it.

PHPStan's Mockery extension reads `MockInterface|Foo` the same way. The
ported fixtures mark both with this item's gap:
`tests/phpstan_phpunit/data/PHPUnit/mock-object-type-node.php` and the
`mockery` fixture in `tests/fixtures/phpstan_phpunit/`. The same file
expects `MockObject|Stub` written inside PHPUnit's own namespace to read
as `Stub`, the member the other extends, which PHPantom does not reduce
either.

---

## TS12. PHPUnit assertions that do not narrow

**Impact: Medium · Complexity: Low-Medium**

```php
$this->assertGreaterThan(2, count($rows));
$rows;   // array<Row>, should be non-empty-array<Row>

assertCount(3, $rows);   // the namespaced function form
$rows;   // array<Row>, should be non-empty-array<Row>
```

The assertions PHPUnit declares with `@phpstan-assert` narrow, and so do
`assertSame()`, `assertCount()`, `assertArrayHasKey()` and
`assertEmpty()`, which `phpunit_assertion()`
(`src/type_engine/type_ops/condition_facts/assert_annotations.rs`)
recognises by name. The port of PHPStan's PHPUnit extension
(`tests/phpstan_phpunit/data/PHPUnit/assert-function.php` and
`assert-method.php`) found what is missing, each assertion marked with the
reason:

- `assertGreaterThan()`, `assertGreaterThanOrEqual()`, `assertLessThan()`
  and `assertLessThanOrEqual()` do not narrow at all, though the comparison
  they stand for (`count($rows) > 2`, `$a > 5`) does in an `if`.
- `assertCount()` and `assertNotCount(0, …)` do not make an array
  non-empty.
- `assertContains()`, `assertContainsEquals()` and `assertNotContains()`
  do not narrow the haystack, nor `assertNotContains($needle, ['foo'])`
  the needle.
- The namespaced function forms of the assertions recognised by name
  (`PHPUnit\Framework\assertCount()`, `assertArrayHasKey()`,
  `assertEmpty()`) do not narrow, since only the methods declared on
  `PHPUnit\Framework\Assert` are recognised.
- `assertEmpty()` leaves out the `Countable` and `EmptyIterator` that
  PHPUnit's `IsEmpty` also accepts.
- An assertion called on an anonymous class extending `Assert` does not
  narrow.
- `assertObjectHasProperty()` does not narrow; PHPStan gives the object a
  `hasProperty()` type.
- `assertContainsOnlyInstancesOf()` does not narrow on PHPUnit 9. The
  ported `assert-function.php` passes only because the port installs
  PHPUnit ^12.5, which declares it with `@phpstan-assert iterable<T>`.
  Add it to the name-matched set in `phpunit_assertion()`, or patch
  PHPUnit 9's `Assert` declaratively; either way the function form needs
  the namespaced-function recognition above as well.

Remove each `// SKIP` as its case is fixed.

---

## TS13. Data sets checked against the test's parameters

**Impact: Medium · Complexity: Medium**

```php
public static function rows(): iterable
{
    yield ['admin', 3];
    yield ['guest', false];   // the test takes `int $count`
}

#[DataProvider('rows')]
public function testCount(string $role, int $count): void {}
```

PHPUnit passes each data set a provider returns to the test as its
arguments, by position, or by name from PHPUnit 11 on when the set has
string keys. A value of the wrong type, or a set with more or fewer values
than the test takes, fails only when the test runs. PHPStan's
`DataProviderDataRule` checks each literal data set like a call: a
`return` of an array, a `yield`, and a `yield from` of one. The ported
fixtures (`data_provider_data`, `data_provider_data_named`,
`data_provider_variadic_method`, `data_provider_trimming_args` in
`tests/fixtures/phpstan_phpunit/`) list the expected reports, all marked
`// SKIP`. Report them with the argument-type and argument-count checks'
messages, so the test reads as the call it is.

---

## TS14. The mocks PHPUnit's intersection factories return

**Impact: Low-Medium · Complexity: Low**

```php
$mock = $this->createMockForIntersectionOfInterfaces([Reader::class, Writer::class]);
$mock;   // MockObject, should be Reader&Writer&MockObject
```

`createMockForIntersectionOfInterfaces()` and
`createStubForIntersectionOfInterfaces()` take a list of interfaces and
return a mock of all of them, but PHPUnit declares them returning plain
`MockObject` and `Stub`. Read the `::class` constants of a literal list
argument, as PHPStan's `MockForIntersectionDynamicReturnTypeExtension`
does; a list that is not one literal array stays `MockObject`. Then
`$mock->method('read')` is checked against the interfaces too.

`getMock()` and `createMock()` of a final class cannot succeed, and
PHPStan types them `never`, which also silences the mocked-method check
on them.

The ported `mock-for-intersection.php`, `mock-builder.php` and the
`mock_method_call` fixture mark both with this item's gaps.

---

## TS15. The checks PHPStan's PHPUnit rules make that PHPantom does not

**Impact: Low · Complexity: Low-Medium**

The port of PHPStan's PHPUnit rules recorded these as `// SKIP` in
`tests/fixtures/phpstan_phpunit/`. Most are style or strictness checks,
which may be better left to PHPStan itself, so each needs a decision
before it is built:

- A data provider named in the wrong case, the class of a
  `Class::method` provider that does not exist, and a provider that
  provides no data sets (an error from PHPUnit 10 on).
- `@coversDefaultClass` written twice or on a method, an empty `@covers`,
  `@covers` naming an interface, and a method `@covers` the class already
  has.
- An annotation with no space before its value (`@dataProvider\rows`).
- `#[RequiresPhp]` and `#[RequiresPhpunit]` versions that are invalid,
  incomplete, or that the project's PHP version never meets.
- `assertSame(true, …)`, `assertSame(null, …)` and
  `assertSame(…, count(…))` where a more specific assertion is meant,
  `assertEquals()` between two scalars of one type, and `assertEmpty()` at
  all.
- An `assertSame()` or `assertEmpty()` that always passes or always fails.
- A static assertion called on an instance (`$this->staticFn()`).

---

## TS9. PHPUnit and Pest demo project

**Impact: Medium · Complexity: Low-Medium**

The PHPUnit demos in `examples/php/definition.php` work without PHPUnit
installed, so the attributes, Pest, and Mockery are described there
rather than shown. Add `examples/testing/`, a Composer project in the
shape of `examples/symfony/` that installs `phpunit/phpunit`,
`pestphp/pest`, and `mockery/mockery`, with a small library under
`src/` and its tests under `tests/`: assertion narrowing, data
providers and `@depends` in both annotation and attribute form
(including the check that a provider is public and static, with its
quick fixes, which `examples/php/diagnostics.php` can only describe),
coverage attributes and the lens they feed, a `Pest.php` binding a test
case, and a Mockery mock. Put a "Try:" comment at each site and a line
in its README. Since the tests can actually run, `vendor/bin/phpunit`
and `vendor/bin/pest` passing is the runtime check the other demos
need an `assertions.php` for, and `analyze` on it must report no
errors.

---

## TS10. Benchmark for test code

**Impact: Low-Medium · Complexity: Low**

Laravel, Symfony, and Yii have Criterion benchmarks in `benches/`; test
code has none, though the coverage lens on a class looks through every
test that names it. Add `benches/testing.rs`: generate a few hundred
test classes covering a few dozen source classes, with data providers
and Pest files, and time the code lens on a covered class, completion of
a data provider name, and member completion inside a Pest closure.
Register it in `Cargo.toml` so `benches/ci_benchmarks.py` picks it up.
