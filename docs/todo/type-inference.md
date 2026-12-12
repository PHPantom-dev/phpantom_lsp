# PHPantom — Type Inference

Type resolution gaps: generic resolution, conditional return types,
type narrowing, PHP version features, and stub attribute handling.
Items that are purely about *completion UX* or *stub metadata
extraction* live in [completion.md](completion.md).

Items are ordered by **impact** (descending), then **complexity** (ascending)
within the same impact tier.

| Label      | Scale                                                                                                                  |
| ---------- | ---------------------------------------------------------------------------------------------------------------------- |
| **Impact** | **Critical**, **High**, **Medium-High**, **Medium**, **Low-Medium**, **Low**                                           |
| **Complexity** | **Low** (mechanical/boilerplate, no design decisions), **Medium** (self-contained, follows an existing pattern), **Medium-High** (spans modules, some new design), **High** (shared/core subsystem, correctness or performance tradeoffs), **Very High** (cross-cutting architecture, wide blast radius) |

---

## T49. A closure passed to a constructor gets no parameter types from it

**Impact: Medium · Complexity: Medium**

```php
class Foo {
    /** @param callable(Bar): void $cb */
    public function __construct(callable $cb) {}
}

new Foo(function ($bar) {
    $bar->  // PHPantom: nothing. Passed to a method instead: Bar
});
```

A closure passed to a function's or method's typed callable parameter gets
its parameter types from it, but `infer_callable_params_for_call`
(`forward_walk/callable_inference.rs`) only takes a `Call`, so a
constructor argument gets none. The diagnostic walk passes no call for an
`Instantiation`'s arguments (`walk_closures_in_call_args` in
`diagnostic_walk.rs`), and the cursor walk (`try_enter_closure` in
`forward_walk/closures.rs`) only enters closures among a `Call`'s
arguments. Completion, hover and diagnostics inside the body all see an
untyped parameter. An anonymous class's constructor arguments
(`walk_closure_in_partial_call_args`) have the same gap.

**Plan.** Teach the inference an `Instantiation` and an anonymous class's
argument list: resolve the class the way `new` resolves it, read the
callable parameter of `__construct` at the argument's position the way
`infer_callable_params_from_static_receiver_fw` does for a static call,
and use it from both walks so diagnostics and completion agree.

---

**Upstream cases** (PHPStan `nsrt/`, 7 assertions): `closure-passed-to-type-fiberscope-php81.php` (4), `closure-in-attribute.php` (3).

## T72. Diagnostic changes on real projects are only caught by hand

**Impact: Medium · Complexity: Medium**

Whether a change adds false positives on real code is checked by running
`analyze` over the local sample projects and comparing counts by hand.
CI never does it, so a regression that only real code triggers reaches
`main` unless someone remembers to look, and a fix that removes findings
is never recorded either.

Pin a few public projects at fixed commits (laravel/framework,
symfony/symfony, WordPress, Drupal core), install their Composer
dependencies from a lock file kept in the repo, and commit what
`analyze` reports on each as a baseline in F72's format (path, code and
message, no line numbers). A CI job runs `analyze` over each pinned
checkout and fails when a finding appears or disappears, printing the
new ones with their positions. A script rewrites the baselines after an
intended change, so every shift in findings shows up in the PR diff.
Cache the checkouts and dependencies by the pinned commit, and run the
projects as a matrix so the job's wall time stays close to the slowest
project. The `analyze --resolutions` dump can later ride on the same checkouts.

Tusk PHP does exactly this (`scripts/field-baseline.sh`,
`testdata/field/`, the `field-baseline` job in its
`.github/workflows/conformance.yml`) for Laravel, Symfony, WordPress and
Magento 2.

---

## T34. `static::CONST` over-narrows to the declaring class's value
**Impact: Medium · Complexity: Medium-High**

Late static binding is ignored for class constants: `static::CONST`
resolves to the value declared on the *current* class, even though a
subclass may redeclare it. This is unsound in the false-positive
direction, since the narrowed literal can drive a bogus argument-type
mismatch or mark a live `match` arm dead.

```php
class Foo {
    const NO_TYPE = 1;
    /** @var string */
    const TYPE = 'foo';

    public function doFoo(): void {
        self::NO_TYPE;      // 1      (correct)
        static::NO_TYPE;    // 1      (PHPStan: mixed — a child may redeclare it)
        static::TYPE;       // 'foo'  (PHPStan: string — a child must respect @var)
    }
}
```

PHPStan's model: `self::` always yields the declared value. `static::`
(and `$this::`) yields the value only when it cannot be overridden, i.e.
the class is `final` or the constant is `final`/`@final`; otherwise it
widens to the constant's declared type, or `mixed` when the constant is
untyped.

**Where to change:** `class_expression_name` (`src/class_lookup.rs`) maps
`Expression::Static` to the current class exactly like `Expression::Self_`,
and `$this::` lands in the same place through the expression branch.
`class_constant_type` (`type_engine/call_resolution/return_types/class_constants.rs`) then
always prefers the initializer's value and never asks whether the class or
the constant is final.

**Tests to update once fixed:** the `static::`/`$this::` assertions in
upstream's `nsrt/class-constant-types.php` were dropped when
`tests/phpstan_nsrt/class-constant-types.php` was ported (only the
`self::` cases survive); port them back. The `static::`/`$this::`
assertions in `tests/phpstan_nsrt/class-constant-native-type.php` are
`// SKIP` against this item, and so is the `$hw::C` read of a typed
constant initialised to an enum case in
`tests/phpstan_data/Rules/Constants/bug-10212.php`.

---

## T29. Definite vs possible variable existence tracking

**Impact: Medium · Complexity: High**

PHPantom currently treats all assigned variables as definitely in
scope. This causes false negatives: a variable assigned only inside
one branch of an `if` (without the other branch) is treated as
always available after the `if`. The undefined-variable diagnostic
(`diagnostics/undefined_variables/`) only checks that some write
precedes the read, whichever branch it sits in.

**Fix:** Split variable tracking into two maps:

1. **`vars_in_scope`** — variables with a definite type (assigned on
   all code paths reaching this point).
2. **`vars_possibly_in_scope`** — variables that *might* exist
   (assigned in only one branch). Accessing these without a guard
   could be flagged as "possibly undefined."

Psalm's `Context` uses exactly this split. The `vars_in_scope` map
holds `Union` types for definitely-typed variables. The
`vars_possibly_in_scope` map is a boolean set tracking variables that
might exist. After an if/else where only one branch assigns `$x`,
`$x` moves from `vars_in_scope` to `vars_possibly_in_scope` (or is
removed from `vars_in_scope` and added to `vars_possibly_in_scope`).

Additionally, contextual flags like `inside_isset` and
`inside_conditional` should suppress diagnostics about undefined
variables in those positions (accessing `$x` inside `isset($x)` is
intentional).

**Design:**

1. Add a `possibly_defined: HashSet<SmolStr>` alongside the existing
   variable type map in the forward walker state.
2. When merging branches (if/else, try/catch), variables assigned in
   only one path move to `possibly_defined`.
3. Hover shows `T|undefined` or similar annotation for possibly-defined
   variables.
4. Future diagnostic (D-series) can warn on access of possibly-undefined
   variables.

Knowing that a target is definitely set also settles `??=`: on a target
that is set and never null (a non-nullable parameter, a required shape
key) the fallback can never be assigned, so `$string ??= 1` is still
`string`. Today the fallback is always added; the assertions in
`tests/phpstan_nsrt/coalesce-assign.php` are `// SKIP` against this item.

**References:**
- Psalm: `Context::$vars_in_scope` and `Context::$vars_possibly_in_scope`
  (`Psalm\Context`)

---

**Upstream cases** (PHPStan `nsrt/`, 3 assertions): `bug-2816.php` (3).

## T46. Template arguments are not inferred from how the object is used later
**Impact: Medium · Complexity: High**

```php
/** @template T */
class Box {
    /** @param T $item */
    public function add($item): void {}
    /** @return T */
    public function first() {}
}

$box = new Box();
$box->add(new Foo);
$box->first()->  // PHPStan 2.3: Foo; PHPantom: mixed (`Box<mixed>`)
```

A `new` whose constructor leaves a template open erases it to its default,
then its bound, then `mixed` (`default_type_arg` in
`inheritance/generics.rs`, reached from `instantiate_class` in
`call_resolution/template_binding.rs`), and members are substituted with
that immediately. PHPStan 2.3 keeps the template open and fills it from
the rest of the body. It ships behind the `unresolvedTemplateArguments`
bleeding-edge flag, so it is not yet on by default there either.

**How PHPStan does it.** The open template becomes a placeholder type
(`UnresolvedTemplateArgumentType`) that answers every type question as its
default or bound, so nothing downstream needs to know about it. While the
body is walked, facts about each placeholder accumulate:

- a value flows into it (`add(T $v)` called with `Foo`, `offsetSet` on an
  `ArrayAccess`): a lower bound;
- the object is passed to, returned as, or assigned to something declared
  `Box<int>`: a send, with that position's variance;
- the object is passed to `mixed` or an untyped slot: it escaped, and the
  placeholder falls back to default or bound.

Lower bounds are unioned (each first checked against the template's bound,
so `add('x')` on `T of object` leaves `Box<object>`). An invariant send
wins over lower bounds. Invariant sends between two placeholders unify
them, so `$a->add(1); $b->add('x'); join($a, $b);` gives both
`Box<1|'x'>`.

The body is then walked a second time with the solved arguments. That is
where the 1-3% cost comes from: statements before the first `new` replay
from a recording, and a later statement is re-walked only if it holds a
site or mentions a variable whose type changed (a syntactic check, cached
on the AST node). Everything else replays its recorded scope delta. The
second walk stops early once no variable differs and no site remains.
(`StatementsHandler::processBodyStmtNodesTwoPass`,
`Analyser/Generics/TemplateArgumentSolver.php`.)

**What this means for an LSP.** In PHPStan an earlier line's type can
depend on a later line: `$box->first()` hovered on the line before
`takesInts($box)` reads `int`. Our cursor-bounded walk stops at the cursor's
statement, so hover would read `mixed` there and `int` below, while
diagnostics (which walk the whole body) would disagree with hover. The
facts therefore have to come from a cursor-free pass over the whole body
(`ctx.with_cursor_offset(u32::MAX)`, as `by_ref.rs`, `foreach.rs` and
`while_for.rs` already do for discovery), cached per body and content
version so hover and completion don't pay for a full walk per request. The
solved arguments seed the cursor walk before any snapshot is recorded.

Inferring from code below the cursor means half-typed code can flip a type
while the user is typing. Two rules keep that stable: union lower bounds
instead of PHPStan's "first invariant send wins" (which depends on order),
and never narrow below default or bound from a lone escape.

**First slice.** `new` with no arguments that bind the template, assigned
to a plain variable; lower bounds from template-typed method parameters
and `offsetSet`; union merging; no cross-variable unification. That covers
the common "empty collection, then fill it" shape. Returns, property
writes and sends to typed parameters can follow.

**Shared work with T47.** Both need the same machinery: a cursor-free fact
pass over the body, a per-body cache, and a "does this statement mention
one of these variables" filter to limit the re-walk. `assignment_deps.rs`
already collects the variables a statement reads and writes
(`collect_rhs_variables`, `collect_assignment_target_vars`) and has a
convergence check (`scope_has_changes`); `seed_by_ref_capture_fixed_point`
in `by_ref.rs` is the closest existing probe-then-reseed pattern. Build it
once, for whichever of the two lands first.

**Where to look:** PHPStan 2.3's `src/Type/Generic/UnresolvedTemplateArgumentType.php`,
`src/Analyser/Generics/`, `NewHandler::unresolvedArgumentList()`, and the
`tests/PHPStan/Analyser/nsrt/template-argument-*.php` files (PHPantom's
port of `bug-6732.php` in `tests/phpstan_nsrt/` is skipped for this). Ours:
`rhs_resolution/instantiation.rs`, `call_resolution/template_binding.rs`,
`forward_walk/mod.rs` (`resolve_in_method_body`, next to the existing
whole-body pre-passes `seed_static_locals` and
`try_generator_yield_inference`), `forward_walk/statements.rs`
(`process_expression_statement`, where receiver calls are already visited).

---

## T47. A closure assigned to a variable gets no parameter types from where it is used
**Impact: Medium · Complexity: High**

```php
$byName = function ($a, $b) {
    return $a->  // PHPStan 2.3: User; PHPantom: nothing
};
usort($users, $byName);   // list<User>
```

A closure literal passed straight to a typed callable parameter already
gets its parameter types, generics included (`try_enter_closure_expr` →
`infer_callable_params_for_call` in `forward_walk/closures.rs` and
`callable_inference.rs`). Assigned to a variable first, it gets nothing:
the assignment branch passes no inferred types, and the cursor walk stops
before the statements that use it. This is the same blind spot from the
other direction as T46, and the payoff is the same: completion and hover
on an untyped parameter inside the body. PHPStan 2.3 ships it behind the
`closureSignaturesFromUsages` bleeding-edge flag.

**What PHPStan infers from.** Direct calls (`$f(1); $f(2);` gives `1|2`),
passing the variable to a typed or generic callable parameter (`usort`,
`array_map`, `array_filter`, `$collection->map($f)`, taking the parameter
type after template resolution), aliases and ternaries (`$d = $f; $d(1);`),
closures stored in array offsets or lists and called from there, and
`return $f` / a typed property / `@var` against a declared `Closure(int):
void`. All observed argument types are unioned. If the closure escapes
(passed to `mixed`, bare `callable` or `Closure`, `call_user_func`, a
by-ref parameter, `global`, `compact`/`extract`/`get_defined_vars`, `$$`),
or the union doesn't fit the declared type, the declared type stands. A
body is only observed when nothing outside it can reach its variables
(`isClosedBody`).

The mechanism is the two-pass walk described in T46: an untyped parameter
starts as a placeholder that remembers its closure, and since it is an
ordinary type it flows through variables, array shapes and foreach without
special cases. Call sites add lower bounds, typed targets add bounds, and
the second walk re-enters the closure body with the solved types.
(`ClosureSignatureInference`, `TemplateArgumentObserver`,
`TemplateArgumentSolver::resolveClosureSignatureObservation`; tests in
`nsrt/closure-signature-from-usages*.php`.)

**Plan.**
1. When `try_enter_closure_expr` meets `$v = <closure>` (or an array
   offset or list element) with the cursor inside it and untyped
   parameters, scan the rest of the enclosing statement list for uses of
   `$v` and its aliases. Run the syntactic escape check first and give up
   on any hit.
2. For a direct call `$v(...)`, resolve the arguments at that position.
   For `$v` passed as an argument, reuse `infer_callable_params_for_call`
   on that call to get the callable parameter types, so `usort`,
   `array_map` and `->map()` come for free.
3. Union the observations, keep the declared hint unless the union fits
   inside it, and feed the result through the existing `inferred_params`
   slot of `try_enter_closure_body` / `seed_closure_params`. Run the same
   inference from `walk_closures_in_expr` so diagnostics and completion
   agree.
4. Later: give the variable's own type the inferred signature
   (`infer_closure_literal_type`), so `$f('x')` and `->map($f)` see it.

Resolving each use's arguments must go through the shared walker (a
cursor-free walk up to that offset, per T46's shared machinery), not a
separate resolver. Lower-value cases can wait: `use (&$x)` fixed points,
nested closures typed from an expected return type, generator escapes.

**Where to look:** ours: `forward_walk/closures.rs`,
`forward_walk/callable_inference.rs`, `diagnostic_walk.rs`
(`walk_closures_in_call`, `seed_closure_params`), `rhs_resolution/function_calls.rs`
(`$f()` reads only the variable's callable return type today).

---

## T41. A reading of the callee's body overrides a declared `@param-out`
**Impact: Low-Medium · Complexity: Low**

```php
/**
 * @param-out list<string> $lines
 */
function readInto(string $path, ?array &$lines = null): int {
    $lines = [];
    // … filled through a helper the walk cannot follow …
    return 0;
}

readInto($path, $lines);
$lines; // array{}, where the tag promises list<string>
```

The tag is read: `ParameterInfo::param_out_type` holds it and
`ParameterInfo::out_type()` prefers it over the declared type and the
null-default heuristic. But `effective_out_type`
(`type_engine/call_resolution/out_param.rs`) then lets a reading of the
callee's body replace any declared out type it is a subtype of, the tag
included, so a body the walk only partly follows hands the caller a type
narrower than the author promised.

**Fix:** when the parameter carries an explicit `@param-out`, return it
without reading the body. The body reading should only sharpen a type the
author did not spell out for the write.

---

## T43. `self::TypeAlias` inside `@extends`'s generic argument is not resolved
**Impact: Low · Complexity: Medium**

Found while porting Mago's `issue_870.php`. A class can declare its own
`@type`/`@phpstan-type` alias and hand it to its own parent's template
parameter via `self::`:

```php
/** @template TData as array<string, mixed> */
abstract class Car {
    /** @return TData */
    abstract function getData(): array;
}

/**
 * @type DataArray = array{'Gewicht': int}
 * @extends Car<self::DataArray>
 */
class RedCar extends Car {
    public function getData(): array { return ['Gewicht' => 1000]; }
}
```

`getData()`'s inherited `@return TData` should resolve to the
`DataArray` shape (offering `Gewicht` for array-key completion), but it
reads as the unresolved `RedCar::DataArray`, so `TData` never gets the
shape and completion sees only the untyped `array` declared return.

Bare alias names in `extends_generics`/`implements_generics` are already
substituted (`type_engine/type_ops/aliases.rs`), but the match is an exact
comparison against a `Named` type, so `self::DataArray` never matches it,
and `qualify_self_constant` (`php_type/transform.rs`) reads it as a class
constant instead.

**Fix:** when substituting a generic argument off `@extends`/`@implements`/
`@template-implements` (parsed by `extract_generics_tag` in
`docblock/templates.rs`), recognise a `self::Identifier` that names one of
the *declaring* class's own `type_aliases` and resolve it through
`resolve_type_alias_typed` with that class as `owning_class_name`, before
substituting it into the parent's template. Mago's `issue_870.php` can be
ported once this lands.

---

## T52. Symfony return types an argument decides

**Impact: Low-Medium · Complexity: Medium**

PHPStan's Symfony extension narrows a list of framework methods by their
arguments, and its stubs declare a few framework classes more precisely
than Symfony does. The extension's fixtures run against Symfony 7.4 in
`tests/phpstan_symfony/data/`, where each case this lacks is marked
`// SKIP: Symfony return types an argument decides`:

- `Request::getContent($asResource)`, `HeaderBag::get($key, $default)`,
  `InputBag::get($key, $default)` (`null` once `has($key)` is false) and
  `InputBag::all($key)`, `ResponseHeaderBag::getCookies($format)`;
- `Envelope::all($stampFqcn)`, `SerializerInterface::deserialize()` and
  `DenormalizerInterface::denormalize()` by their `$type`;
- `FormInterface::getErrors($deep, $flatten)`, `CacheInterface::get()` by
  the callback's return type, `Extension::getConfiguration()`,
  `Command::getHelper()`, and BrowserKit's `getClient()`;
- `ContainerInterface::has()` and `hasParameter()`, and
  `ParameterBagInterface::has()`, as `true` or `false` by whether the
  project declares the name;
- the form's data class through `AbstractType<TData>`,
  `FormFactoryInterface::create()`, `createBuilder()`,
  `createNamedBuilder()`, `createForm()`, `FormInterface::getData()` and
  `FormBuilderInterface::getData()` (passing `null` as the data still binds
  the data class), and the shape of
  `TraceableMessageBus::getDispatchedMessages()`, which the extension's
  stubs declare;
- `TreeBuilder::getRootNode()` and the node definitions' `end()` returning
  their parent, for the Symfony versions that do not declare them as
  generics yet. Symfony 7.4 does, and its fixtures follow those
  declarations.

Where a rule fits a conditional return type, write it as a declarative
patch on the vendor class (the way `virtual_members/laravel/patches.rs`
patches Laravel's) rather than as code. The extension's `stubs/` directory
shows which declarations it overrides wholesale.

**Where to look:** `src/virtual_members/laravel/patches.rs`, and PHPStan's
Symfony extension (`src/Type/Symfony/`, `stubs/`).

---

## T53. Doctrine collections narrowed by `isEmpty()`

**Impact: Low · Complexity: Medium**

```php
if (!$order->lines->isEmpty()) {
    $first = $order->lines->first(); // OrderLine|false, should be OrderLine
}
```

`Collection::first()` and `last()` return `T|false`; once `isEmpty()` has
been ruled out they cannot return `false`. This is a narrowing of the
receiver's state rather than of a variable's type, which the narrowing
pass does not model for method calls yet. PHPStan's Doctrine extension
also adds `matching()` to every `Collection`, which only `Selectable` ones
declare. The extension's fixture is
`tests/phpstan_doctrine/data/Collection/collection.php`.

**Where to look:** the narrowing under `src/type_engine/`, and PHPStan's
Doctrine extension (`Type/Doctrine/Collection/IsEmptyTypeSpecifyingExtension`,
`DoctrineSelectableClassReflectionExtension`).

---

## T54. Messenger handlers a service tag registers

**Impact: Low-Medium · Complexity: Medium**

```yaml
services:
    App\Handler\GetOrderHandler:
        tags: [messenger.message_handler]
```

A query bus's `HandleTrait::handle()` returns what the message's one
handler returns, but only a handler `#[AsMessageHandler]` registers is
found. One registered by a `messenger.message_handler` tag in YAML or
XML, or autoconfigured because it implements the old
`MessageHandlerInterface` or `MessageSubscriberInterface`, is not, so
`handle()` stays `mixed` for its message, and the message's CodeLens
does not list it. A tag can name the message (`handles`) and the method
(`method`); without them the message is the type of the method's first
parameter, which only the class says, so a tag-registered handler has to
be recorded with its message still to be read from the class.

PHPStan's extension also follows a bus method that wraps `handle()` (its
`handleTraitWrappers` setting): `QueryBus::dispatch($query)` returning
`$this->handle($query)` returns what the handler returns. PHPantom reads
the wrapper's body, so the wrapper's result can follow from the call's
argument without a setting. The fixtures are
`tests/phpstan_symfony/data/messenger_handle_trait.php`, with the handlers
tagged in `tests/phpstan_symfony/config/services.xml`.

**Where to look:** `src/symfony/tags.rs` (which already reads the tag's
`bus`), `MessengerHandlerSite` and `Backend::symfony_message_handlers` in
`src/symfony/messenger.rs`, and PHPStan's Symfony extension
(`MessageMapFactory`).

---

## T55. Symfony array parameters are typed as plain `array`

**Impact: Low · Complexity: Medium**

```yaml
parameters:
    app.locales: [en, da]        # array, PHPStan says array<int, string>
    app.mailer:
        dsn: smtp://localhost    # array, PHPStan says array{dsn: string}
```

`getParameter()` is typed by the parameter's declared value, but an
array value is typed as `array` whatever it holds. PHPStan's Symfony
extension gives a map with string keys its shape and a list its element
type, each scalar generalized. The YAML scan reads values line by line
and records only the type of the whole value; reading the entries needs
the nested lines (and the flow sequences and mappings) read as values
too. An XML `type="collection"` parameter has the same gap; the
extension's fixtures declare theirs that way, in
`tests/phpstan_symfony/config/services.xml`, and assert them in
`tests/phpstan_symfony/data/ExampleAbstractController.php`.

**Where to look:** `src/symfony/resources.rs` (`scan_yaml`) and
`src/symfony/container.rs`, and PHPStan's Symfony extension
(`ParameterDynamicReturnTypeExtension::generalizeTypeFromValue`).

---

## T65. The expression builder's fragments are not literal strings

**Impact: Low · Complexity: Low-Medium**

```php
$qb->expr()->isNull('u.name'); // string, not 'u.name IS NULL'
```

The expression builder's methods that build a DQL fragment as a string
(`isNull()`, `between()`, `countDistinct()`, …) return `string`. PHPStan's
Doctrine extension folds them into the literal string they build when
their arguments are literal, so the fragment is known where a builder or
a query takes it.

The fixtures are the SKIP lines of `expressionBuilderGetQuery.php` and
`expressionBuilderGetQueryNoObjectManager.php` in
`tests/phpstan_doctrine/data/QueryResult/`.

**Where to look:** PHPStan's Doctrine extension
(`Type/Doctrine/QueryBuilder/Expr/`).

---

## T68. A DQL field is typed by its property, not its column's type

**Impact: Low · Complexity: Medium**

```php
#[ORM\Column(type: 'bigint')]
public int $views;

$em->createQuery('SELECT u.views FROM App\Entity\User u')
    ->getResult(); // list<array{views: int}>, though DBAL 4 gives int|string
```

A selected field is typed by the type its entity declares for the
property, but a scalar result is converted by the column's Doctrine type,
which can differ: `bigint` is `int|string` on DBAL 4, and `decimal` is a
`numeric-string` whatever the property says. Inside a DQL expression, where
the database's own value counts, a field is read by its property too: a
`string`, `int`, or `bool` property is taken for a column of that type, and
any other (a `float` one, which may map a `float` or a `decimal` column) is
`mixed`, so `SUM()` of it is too. PHPStan's Doctrine extension maps each
Doctrine type to the PHP type it converts to, and to the value each driver
fetches for it.

**Where to look:** `ResolverModel::field` in `src/doctrine/query.rs`, the
column type the mapping attributes and files record, and PHPStan's
Doctrine extension (`Type/Doctrine/Descriptors/`).

---

## T69. `IDENTITY()` in a DQL `SELECT` is `mixed`

**Impact: Low · Complexity: Low-Medium**

```php
$em->createQuery('SELECT IDENTITY(p.author) AS author FROM App\Entity\Post p')
    ->getResult(); // list<array{author: mixed}>
```

`IDENTITY()` gives the foreign key a to-one association holds: the
identifier column of the entity it targets, `null` when the join column is
nullable (as it is unless `#[JoinColumn(nullable: false)]` says otherwise).
Typing it needs the target's identifier field and the join column's
nullability, which the parsed mapping does not record. PHPStan's Doctrine
extension types it like any other column of the target, by the connection's
driver.

**Where to look:** `Scope::call` in `src/doctrine/query.rs`, the identifier
and join-column attributes the parser reads into `DoctrineMapping`, and
PHPStan's Doctrine extension (`QueryResultTypeWalker::walkFunction()`).

---

## T56. A DBAL result's row count ignores the connection's driver

**Impact: Low · Complexity: Low**

```php
$rows = $result->rowCount(); // int|numeric-string, though only mysqli returns a string
```

DBAL 4 declares `Result::rowCount()` as `int|numeric-string`, because the
`mysqli` driver can return a row count too large for an `int` as a string.
Every other driver returns an `int`, and PHPStan's Doctrine extension
narrows the return type by the driver the project's connection uses. The
driver is read already, for typing DQL expressions:
`doctrine::connection::project_connection()` gives the one the project's
`DriverManager::getConnection()` calls and Symfony configuration agree on.

The fixtures are `tests/phpstan_doctrine/data/DBAL/pdo/` and
`tests/phpstan_doctrine/data/DBAL/mysqli/`, each a project whose
`entity-manager.php` builds the connection.

**Where to look:** `src/doctrine/connection.rs`, and PHPStan's Doctrine
extension (`Type/Doctrine/DBAL/*RowCountReturnTypeExtension`).

---

## T58. `new<T>` is not supported

**Impact: Low-Medium · Complexity: Low-Medium**

```php
/**
 * @template T of string
 * @param T $class_name
 * @return ($class_name is 'WP_Posts_List_Table'|'WP_Users_List_Table'|… ? new<T> : false)
 */
function _get_list_table($class_name, $args = []) { … }

_get_list_table('WP_Posts_List_Table');   // want WP_Posts_List_Table, get new<<T>>
```

`new<T>` is PHPStan's type for an instance of the class a string names,
used where a function instantiates the class it is given by name. We
leave it unresolved, and hover shows `new<<T>>`. It should resolve like
`T` bound to a `class-string<C>` gives `C`: a class-name literal gives
that class, a `class-string<C>` gives `C`, anything else `object`. 21
assertions of the WordPress stubs fixtures (`tests/wordpress_stubs/`)
are marked with this, and three of Mago's
(`tests/mago/new_and_template_type.php`), which cover `new<Foo::class>`,
`new<class-string<Bar>>` and `new<class-string>` written outright.

---

**Upstream cases** (PHPStan `nsrt/`, 4 assertions): `bug-9704.php` (4).

## T59. `T[K]` on a class template is not resolved

**Impact: Medium · Complexity: Medium**

```php
/**
 * @template T of array = array<string, mixed>
 * @implements ArrayAccess<key-of<T>, value-of<T>>
 */
class WP_REST_Request implements ArrayAccess {
    /**
     * @template TOffset of key-of<T>
     * @param TOffset $key
     * @return T[TOffset]|null
     */
    public function get_param($key) { … }
}

/** @var WP_REST_Request<array{id: int, name: string}> $request */
$request->get_param('id');   // want int|null, get array{id: int, name: string}['id']|null
$request['id'];              // want int|null, get array{id: int, name: string}
```

An offset access type over a class template stays as written once the
template is bound, and array access on the object (through
`ArrayAccess<key-of<T>, value-of<T>>`) gives the whole `T` instead of
its value type. The offset should read the bound array's value type for
the key, or the union of its values for a key it does not declare. A REST
API endpoint that types its request this way gets every parameter wrong.
8 assertions of the WordPress stubs fixtures.

---

**Upstream cases** (PHPStan `nsrt/`, 3 assertions): `offset-access.php` (3).

## T62. A sealed hierarchy is not narrowed by ruling out its other members

**Impact: Medium · Complexity: Medium**

```php
/** @psalm-inheritors LeafNode|TreeNode */
interface NodeInterface {}

function at_index(NodeInterface $node): mixed {
    if ($node instanceof LeafNode) {
        return null;
    }
    $node->getChildren();   // Method NodeInterface::getChildren() not found
}
```

`@psalm-inheritors` and `@phpstan-sealed` list every class that may extend
or implement the type. Once a guard rules out all but one, the subject is
that one (`TreeNode` here), and a `match` over them is exhaustive. The tags
are recognised (`src/docblock/tag_kind.rs`) but nothing reads them, so
the subject keeps the declared interface. Store the permitted list on
`ClassInfo` and subtract from it in the `instanceof` narrowing, the way an
enum's cases are subtracted.

Found by `analyze` on azjezz/psl, whose tree nodes are sealed this way.
Mago's cases for both tags (`tests/mago/sealed_inheritors.php`) are skipped
for this.

---

**Upstream cases** (PHPStan `nsrt/`, 4 assertions): `bug-5259.php` (2), `allowed-subtypes-datetime.php`, `allowed-subtypes-throwable.php`.

## T71. A service `#[AsDecorator]` registers does not take over the ID

**Impact: Low-Medium · Complexity: Low**

```php
#[AsDecorator(decorates: 'app.mailer')]
final class LoggingMailer extends Mailer
{
    public function sentCount(): int { return 0; }
}

$container->get('app.mailer')->sentCount(); // Method Mailer::sentCount() not found
```

A lookup of a service that a services file or a PHP configurator
decorates is typed as the decorator's class too (`service_decorators` in
`src/symfony/container.rs`, fed by `SymbolMap::service_decorations`).
A class that the resource loader registers and that decorates a service
with Symfony's `#[AsDecorator]` attribute is not read, though that is how
most applications decorate. Record a `ServiceDecoration` for the
attribute's `decorates` argument (a string or `Foo::class`) with the
class as the decorator, where `#[AsMessageHandler]` is read in
`src/symbol_map/extraction/symfony.rs`, and count the file as one that
declares in `declares_symfony_keys`.

---

## T74. An untyped property is only typed from some of what is assigned to it

**Impact: Medium · Complexity: Medium-High**

```php
class ClockTest extends TestCase {
    private $mailer;
    private $columns = [];
    private $title = 'Untitled';

    protected function setUp(): void {
        $this->mailer = $this->createMock(Mailer::class);
    }
    public function add(Clock $clock): void {
        $this->columns[] = $clock;
    }
    public function testIt(): void {
        $this->mailer;   // nothing; Mailer&MockObject
        $this->columns;  // array; list<Clock>
        $this->title;    // nothing; string
    }
}
```

`infer_assigned_property_types` (`src/parser/classes/properties.rs`)
types a property that declares no type from the `$this->prop = …`
assignments in the class's methods, but only when the value is
`new Foo`, a typed parameter, or an array literal, because it runs at
parse time with no resolver. A method call, a function call, an element
appended or written under a key (`$this->prop[] = $x`,
`$this->prop['k'] = $x`), and the declared default all go unread, so the
most common setup in a test case (a mock assigned in `setUp()`) leaves the
property untyped everywhere else. Record the assigned expressions at parse
time and resolve them lazily on first read, through the shared resolver,
unioned with the default's type. A `null` default only joins a union that
has other members, so `private $x = null;` assigned a `Foo` reads as
`?Foo`, not `null`. A default is also what a lookup table holds:
`protected $helpers = ['pay' => Gateway::class, …]` read as
`app($this->helpers[$type])` should give the union of those classes.
Found by Phoxite's `phpunit_set_up_fields`,
`properties_filled_element_by_element` and
`the_container_makes_what_a_class_string_names`; the ported cases in
`tests/phoxite/resolver_chains.php` and
`tests/phoxite/untyped_properties.php` are skipped for this.

---

## T75. A function that calls itself returns nothing from its body

**Impact: Low-Medium · Complexity: Medium**

```php
function walk(array $node) {
    if (!$node) {
        return 1;
    }
    return walk($node['next']);
}
walk([]); // nothing; 1
```

Body inference reads every `return` and joins them, and the recursive one
re-enters the function being inferred. The re-entry guard
(`memoized_bounded_inference`) answers `None`, which the join takes as
`mixed`, so the whole body says nothing. A re-entered call should add
nothing to the join instead (the cycle contributes no value the other
returns don't), giving `1` here, with mutual recursion (`e()` calling
`f()` calling `e()`) settling the same way. Found by Phoxite's
`cycles_end`; two ported cases in
`tests/phoxite/resolver_chains.php` are skipped for this.

---

## T76. Templates are not bound through callables other than closures

**Impact: Medium · Complexity: High**

```php
/**
 * @template T
 * @return \Closure(T): T
 */
function id() {}

/**
 * @template A
 * @template B
 * @param list<A> $items
 * @param callable(A): B $ab
 * @return list<B>
 */
function map(array $items, callable $ab) {}

/** @var list<int> $ints */
map($ints, id());                  // list<mixed>; should be list<int>
map($ints, new Doubler());         // mixed for an invokable object
array_map('Str::upper', $names);   // items are mixed; [Str::class, 'upper'] works
```

A closure literal passed to a callable parameter gets its parameter types
and binds the callee's templates, but other callables do not take part:

- a callable that is itself generic (a function returning
  `Closure(T): T`, a first-class callable of a generic function) does not
  have its template decided by the earlier argument, so `B` stays unbound,
  in functions, methods and static methods alike;
- an invokable object, and a callable named by a constant, a
  `'Class::method'` string or a `['Class', 'method']` / `[$obj, 'method']`
  array, binds nothing;
- a first-class callable's own templates leak by name (`list{A, B, C}`), or
  widen a literal argument (`42` read as `int`);
- a callback that omits its parameter (`fn() => …`) leaves the template
  that the other argument decides unbound.

Template binding (`src/type_engine/call_resolution/template_binding.rs`)
needs a callable argument's signature, with its own templates instantiated
from the arguments before it, wherever that signature comes from. Psalm's
`CallableTest` (`tests/psalm_assertions/callable.php`) is skipped for this
in 13 cases.

---

## T77. Templates in an object-shape parameter are not bound from the argument's properties

**Impact: Low · Complexity: Medium**

```php
/** @template T */
final class Value {
    /** @param T $value */
    public function __construct(public readonly mixed $value) {}
}

/**
 * @template T
 * @param object{value: T} $object
 * @return T
 */
function getValue(object $object): mixed {}

getValue(new Value(new Value(42)));   // Value<Value<int>>; should be Value<42>
```

An `object{…}` parameter type is matched against the argument as a whole
instead of property by property, so `T` binds to the object itself. Binding
should read each named property's type from the argument's class (with its
own templates substituted), nested shapes included. Psalm's three
`inferTypeFromAnonymousObjectWithTemplatedProperty*` cases
(`tests/psalm_assertions/function_call.php`) are skipped for this.

---

## T78. A `callable-array` gives its entries no type

**Impact: Low · Complexity: Low-Medium**

```php
/** @param callable-array $callable */
function f(array $callable) {
    [$classOrObject, $method] = $callable;   // both untyped
    $callable[0];                            // untyped; should be class-string|object
}
```

`callable-array` is accepted as a type but not given its shape, so reading
or destructuring it types nothing. It is
`list{class-string|object, string}`. Psalm's `destructureCallableArray` and
`callableArrayTypes` (`tests/psalm_assertions/callable.php`) are skipped for
this.

---

## T79. A closure's by-reference `use` writes apply where it is created

**Impact: Low-Medium · Complexity: Medium**

```php
$started = false;
$cb = function () use (&$started): void { $started = true; };
$started;   // bool; should be false until $cb runs
$cb();
$started;   // bool; should be true
```

What a closure writes through a `use (&$x)` capture is merged into `$x` at
the closure literal, as if the body ran there and might run again. PHPStan
now applies those writes where the closure is called (directly, through
the variable holding it, or by a function it is passed to), so the
variable keeps its value until then and the closure body starts from the
value at its creation. Sound either way, but the early merge widens every
read between the closure and its call. PHPStan's
`closure-passed-by-reference.php` and two lines of `constantTypes.php`
(`tests/phpstan_nsrt/`) are skipped for this.

---

## T80. `template-type<T, Class, 'Name'>` is not supported

**Impact: Low · Complexity: Low-Medium**

```php
/**
 * @template T of ModelInterface
 */
class Helper
{
    /** @return template-type<T, ModelInterface, 'TChild'> */
    public function getFirstChild(): ChildInterface { … }
}

(new Helper(new Model()))->getFirstChild();   // want Child, get template-type<T, ModelInterface, 'TChild'>
```

`template-type<Object, Class, 'Name'>` is PHPStan's type for the argument an
object gives one of a class's templates: the value of `ModelInterface`'s
`TChild` for whatever `T` is. We leave it unresolved, and hover shows the
type as written. Resolve it once the first argument is known, by walking
that type's `@extends`/`@implements` chain up to the named class and
reading the template there, the way a member's return type is substituted.
Mago's `new_and_template_type_utilities.php` (`tests/mago/`) has seven
lines skipped for this, and PHPStan's `bug-15971.php` is not ported because
of it.

---

## T81. `@psalm-yield` is not read

**Impact: Low · Complexity: Low**

```php
/**
 * @template-covariant T
 * @psalm-yield T
 */
interface Request {}

/** @return Generator<int, Request<mixed>, mixed, int> */
function postCount(int $id): Generator
{
    $user = yield loadUser($id);   // loadUser() returns Load<User>, a Request<User>
    $user;                         // mixed; should be User
}
```

`@psalm-yield T` on a class says what the coroutine runner sends back when
an instance of it is yielded, which is how Amp and Revolt code is typed. A
`yield` expression only takes the generator's declared send type, which
such code leaves as `mixed`. When the yielded value's class (or one it
implements) carries the tag, the `yield` expression should take the tag's
type with the object's template arguments substituted, ahead of the declared
send type. Mago's `issue_2944.php` (`tests/mago/psalm_yield.php`) is skipped
for this.

---

## T82. An untyped Doctrine entity property is not typed from its mapping

**Impact: Medium · Complexity: Low-Medium**

```php
#[ORM\Entity]
class User
{
    #[ORM\Column(type: Types::DATETIME_IMMUTABLE)]
    private $createdAt;

    #[ORM\ManyToOne(targetEntity: Team::class)]
    private $team;

    public function age(): int
    {
        return $this->createdAt->diff(new \DateTime())->y;   // no type, no completion
    }
}
```

An entity property with no native type and no `@var` has no type, though
its mapping says what Doctrine puts in it. Entities written before typed
properties (and many generated ones) are all like this. Type such a
property from the mapping the entity already carries, in attributes, XML or
YAML: a column by its DBAL type (`integer` is `int`, `datetime_immutable`
is `DateTimeImmutable`, `decimal` is `string`, the `Types::*` constants by
their values, an unknown or custom type nothing), a to-one association as
the target entity or `null`, and a to-many association as
`Collection<int, Target>`. A `targetEntity` given as a bare string is read
in the entity's namespace, as Doctrine's
`ClassMetadata::fullyQualifiedClassName()` does. A declared type or a
`@var` always wins, and an attribute named `Column` that is not Doctrine's
counts for nothing. Tusk PHP's cases
(`tests/phpstan_doctrine/data/Tusk/mapped_properties.php`) are skipped for
this.

---

## T83. `#[AsAlias]` does not register its alias

**Impact: Low-Medium · Complexity: Low**

```php
#[AsAlias(id: 'app.mailer')]
#[AsAlias(MailerInterface::class)]
final class SmtpMailer implements MailerInterface {}

$container->get('app.mailer');              // unknown service
$container->get(MailerInterface::class);    // MailerInterface, should be SmtpMailer
```

Symfony's `#[AsAlias]` on a class the resource loader registers aliases an
ID, or an interface, to that class. It is not read, so the ID is unknown
and a lookup by the interface stays the interface. Read it where
`#[AsMessageHandler]` is read (`src/symbol_map/extraction/symfony.rs`),
following Symfony's own rules: with no ID the alias is the class's only
interface, and there is none when the class implements several or has a
parent; an attribute with a `target:` or a `when:` registers no plain
alias; another library's `AsAlias` counts for nothing; an alias a services
file declares wins over the attribute. Tusk PHP's
`internal/container/as_alias_test.go` has a case for each of these to port
with it.


---

## T84. A template in an object-shape key is not substituted

**Impact: Medium · Complexity: Low-Medium**

```php
/**
 * @template TAccessor of string = 'pivot'
 * @extends Relation<TRelatedModel, TDeclaringModel, Collection<int, TRelatedModel&object{TAccessor: TPivotModel}>>
 */
class BelongsToMany extends Relation {}

$user->roles()->first();   // Role&object{TAccessor: Pivot}, should be Role&object{pivot: Pivot}
```

Laravel's `BelongsToMany` names the pivot accessor with a template
(`as('subscription')` changes it), and every row the relation returns is
the related model with an object shape keyed by that template. The key is
read as the literal name `TAccessor`. A shape key that names a template
whose argument is a string literal should take the literal's value. With
T85 (the template's default), this is what types `$role->pivot` on every
many-to-many relation. Marked `// SKIP: the pivot accessor template in an
object shape key is not substituted`.

---

## T85. A template's default is not applied when a generic type omits it

**Impact: Low-Medium · Complexity: Low**

```php
/** @return BelongsToMany<Team, $this> */
public function teams(): BelongsToMany {}

$user->teams();   // BelongsToMany<Team, User>, should be BelongsToMany<Team, User, Pivot, 'pivot'>
```

A generic type written with fewer arguments than the class has templates
leaves the rest unbound, where each should take its `= default`
(`@template TPivotModel of Pivot = Pivot`). Fill the missing trailing
arguments from the defaults when the type is resolved, and from the bound
when there is none. Marked `// SKIP: a template's default is not applied
when a generic type omits it`.

---

## T86. A method template bound through `class-string<T>` resolves to its bound

**Impact: Low · Complexity: Medium**

```php
/**
 * @template TPost of Post
 * @param class-string<TPost> $class
 */
function load(string $class) { return $class::findOrFail(1); }   // Post, should be TPost
```

Inside a function whose template is bound through `class-string<T>`, a
static call on the class-string resolves against the template's bound and
returns the bound, so the template is lost: the caller passing
`Comment::class` gets `Post` back. The call should keep the template
(`TPost`, or `PostBuilder<TPost>`) so it is substituted at the call site.
The ported Larastan fixtures mark it with this item's title.

---

## T87. `value()` and `transform()` are not typed through a closure or a union argument

**Impact: Low · Complexity: Low-Medium**

```php
/** @param int|Closure(): string $intOrClosure */
value($intOrClosure);                      // string, should be int|string
transform(optional(), fn () => 1, 'default'); // 1, should be 1|'default'
```

Laravel declares `value()` as `TValue|Closure(TArgs): TValue` to
`TValue`, and `transform()` with a callable default. Binding a template
from a union argument that is part closure and part value, from an array
or a callable that is not a closure, and from a default that is itself a
callable, each gives the wrong type. The ported
Larastan fixtures mark it with this item's title.

---

## T88. A global read at a file's top level is not typed

**Impact: Medium · Complexity: Medium**

```php
require_once __DIR__ . '/../config.php';

echo $OUTPUT->header();   // nothing, though `@global core_renderer $OUTPUT` documents it
```

A `global $x;` inside a function takes the type the project's `@global`
tags give `$x` (`load_global_tag_type` in
`src/resolution/global_variables.rs`). A file's own top level is global
scope too, but a variable read there before the file assigns it gets no
type. Legacy entry scripts work this way: they include a bootstrap file
and then use the globals it set up (`$DB`, `$PAGE`, `$OUTPUT` in Moodle,
`$wpdb` and `$post` in WordPress).

At a file's top level, a variable the file has not assigned on the way to
the read should take the global's type. A file included from inside a
function shares that function's scope instead, so the type is a best
guess, not a fact. It only fills a variable that otherwise has no type and
gives way to a `@var` above the read. Only names some `@global` tag
documents qualify, so a project that uses no globals pays one lookup in an
empty index and sees no change.

---

## T89. A global no `@global` tag documents is not typed from what is assigned to it

**Impact: Low-Medium · Complexity: Medium-High**

```php
// config.php
$CFG = new stdClass();

// lib/dmllib.php
function setup_DB() {
    global $DB;
    $DB = moodle_database::get_driver_instance($dbtype, $library);
}

function anywhere() {
    global $CFG, $DB;   // nothing for either without an `@global` tag
}
```

What a global holds is decided where it is assigned in global scope: a
file's top level, or a function that declares it with `global $x;`. When
no `@global` tag documents a global, its type should be the join of those
assignments, read lazily and cached the way the tag types are
(`global_tags` in the symbol index). A tag wins when there is one, since
it is a declaration and an assignment is only evidence, and some
assignments are less precise than the tags (Moodle's `$OUTPUT` is
assigned the `renderer_base` its `get_renderer()` declares). Only names
that a `global $x;` statement somewhere imports are tracked, so a file's
ordinary top-level variables are not, and a project without globals
indexes nothing. A top-level read (T88) uses the same type.
