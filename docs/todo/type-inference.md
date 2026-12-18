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

A definition guarded by a condition should count as definite where the
same condition holds again: after `if (isset($a['k'])) { $x = 1; }`,
`$x` is set inside a later `if (isset($a['k']))`, and after
`if ($row) { $found = true; $id = $row->id; }` inside `if ($found)`.
Two branches under complementary conditions (`!empty(…)` then
`empty(…)`) together define it. A write to anything the condition reads
in between drops the proof.

**References:**
- Psalm: `Context::$vars_in_scope` and `Context::$vars_possibly_in_scope`
  (`Psalm\Context`)
- mir: `assigned_vars`/`possibly_assigned_vars` in
  `crates/mir-analyzer/src/flow_state.rs`, with the flag-guarded case in
  its `tests/fixtures/flow/guarded_def_*.phpt`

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
`new<class-string<Bar>>` and `new<class-string>` written outright, and
both of PHPStan's `tests/phpstan_nsrt/bug-11188.php` (`new<T>` in the
then branch of a `class-string` conditional).
mir resolves it at the call site (`crates/mir-analyzer/src/subtype.rs`),
beside Mago and PHPStan as a reference.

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
8 assertions of the WordPress stubs fixtures. mir has a compact
implementation of `T[K]`, `new<C>` and `template-type` together
(`crates/mir-analyzer/src/subtype.rs`, parsed in
`src/parser/docblock/types.rs`).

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
`src/symfony/container.rs`, fed by `symfony::FileFacts::service_decorations`).
A class that the resource loader registers and that decorates a service
with Symfony's `#[AsDecorator]` attribute is not read, though that is how
most applications decorate. Record a `ServiceDecoration` for the
attribute's `decorates` argument (a string or `Foo::class`) with the
class as the decorator, where `#[AsMessageHandler]` is read in
`src/symfony/extraction/mod.rs`, and count the file as one that
declares in `FileFacts::declares_names`.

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

mir has the resolver-backed half: a property with no type and no `@var`
gets the union of what its constructor assigns, worked out on first read
by running the normal body analysis over `__construct`, so method and
function calls resolve (`crates/mir-analyzer/src/db/inferred_types.rs`
`inferred_property_type_demand`, read in `src/expr/objects.rs`
`effective_property_ty`). A property assigned on only one branch gets
nothing. It reads only the constructor; this item still needs `setUp()`
and the other methods, element writes and the default.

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

A single round under-answers a return that wraps the recursive call
(`return [$this->f()];`): the first round sees no value for the inner
call, so the wrapper never gets its element type. mir settles both by
iterating to a fixed point. The cycle head starts from an empty result,
the cycle re-runs until the inferred types stop changing, and anything
still changing after three rounds widens to `mixed`
(`crates/mir-analyzer/src/db/scopes.rs` `infer_scope`/`infer_member`,
`src/db/inferred_types.rs` `widen_unstable`). Our re-entry guard already
identifies the head; it needs to hold a provisional value and loop until
stable. mir's `tests/fixtures/by-kind/infer_convergence/`
(`cross_file_return_cycle.phpt`, `recursive_return_growth_widens.phpt`)
are the cases to port with it.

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
variable keeps its value until then and the closure body reads the value
the variable holds at each call. Sound either way, but the early merge
widens every read between the closure and its call. PHPStan's
`closure-passed-by-reference.php`, two lines of `constantTypes.php`,
`closure-byref-uses-at-invocation.php` and
`closure-by-ref-use-call-forgets-reads.php` (`tests/phpstan_nsrt/`) are
skipped for this.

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
of it. mir resolves it through `@extends` too
(`crates/mir-analyzer/src/subtype.rs`); its
`tests/fixtures/by-kind/generics/template_type_*.phpt` are more cases.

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
for this, and mir's `psalm_yield_types_yield_result.phpt` is one more case.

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
`#[AsMessageHandler]` is read (`src/symfony/extraction/mod.rs`),
following Symfony's own rules: with no ID the alias is the class's only
interface, and there is none when the class implements several or has a
parent; an attribute with a `target:` or a `when:` registers no plain
alias; another library's `AsAlias` counts for nothing; an alias a services
file declares wins over the attribute. Tusk PHP's
`internal/container/as_alias_test.go` has a case for each of these to port
with it.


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
when there is none. A default that names an earlier template
(`@template T`, `@template U = T`) is part of this: it takes whatever `T`
was given. Marked `// SKIP: a template's default is not applied
when a generic type omits it`. PHPStan's `template-default-substitution.php`
(4 of 13 lines pass) is the fixture to port with it.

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

## T88. Generic `@phpstan-type` aliases

**Impact: Medium · Complexity: Medium**

```php
/**
 * @phpstan-type Pair<TFirst, TSecond> array{first: TFirst, second: TSecond}
 * @phpstan-type WithDefault<T = string> array{value: T}
 */
class Holder
{
    /** @param Pair<string, int> $pair */
    public function doFoo(array $pair): void {}   // should be array{first: string, second: int}
}
```

An alias cannot take parameters: `TypeAliasDef::Local` holds a single
`PhpType` (`src/types/class_info.rs:39`), so `Pair<string, int>` is not
read as the alias applied to two arguments. PHPStan (575f03894) lets an
alias declare parameters with bounds and defaults, and substitutes the
arguments where it is used, including through a template of the method
(`@param MyType<U> $case`). Store the parameter list with the local alias
and substitute the arguments in the expansion
(`src/type_engine/type_ops/aliases.rs`), filling omitted ones from their
defaults as T85 does for class templates. PHPStan's
`generic-type-aliases.php` (5 of 59 lines pass) is the fixture to port.

---

## T89. `@phpstan-type` and `@phpstan-import-type` above a function or method

**Impact: Low-Medium · Complexity: Medium**

```php
/**
 * @phpstan-type BlockAttributes array{language: string, wrapLines: bool}
 * @param BlockAttributes $attributes
 */
function render_block(array $attributes): void
{
    /** @var BlockAttributes $value */
    $value = get();   // should be array{language: string, wrapLines: bool}
}
```

Aliases are read only from a class docblock and live on `ClassInfo`, so
one declared or imported above a function or method is an unknown class
name. PHPStan (33f5f548a) scopes such an alias to that function: its own
PHPDoc tags and every inline `@var` in its body, closures and anonymous
classes included, with the function's alias shadowing a class alias of the
same name. Another function does not see it. PHPStan's
`function-type-aliases.php` (6 of 24 lines pass) is the fixture to port.

---

## T90. Recursive `@phpstan-type` aliases

**Impact: Medium · Complexity: Low-Medium**

```php
/**
 * @phpstan-type Json null|bool|int|float|string|array<Json>
 * @phpstan-type Node array{value: int, children: list<Node>}
 */
class Foo
{
    /** @param Node $node */
    public function doFoo(array $node): void
    {
        $node['children'][0]['value'];   // mixed, should be int
    }
}
```

An alias that names itself, directly or through other aliases of the
class, expands to `mixed` (`local_alias_is_cyclic` in
`src/type_engine/type_ops/aliases.rs:593`), which was right while PHPStan
rejected such aliases. PHPStan now supports them (62e5c3b81 adds recursive
types, 1f42eaba5 lets aliases refer to themselves), so JSON values, trees
and nested selections are typed at any depth. The engine has a recursive
type node of its own since 95f2662c0 (`src/php_type/recursive.rs`), so
the expander can emit that at the point of recursion instead of `mixed`.
The changelog entry "A recursive `@phpstan-type` alias is `mixed`" should
be revised when this lands. PHPStan's `recursive-type-aliases.php` (0 of 14
lines pass) is the fixture to port.

---

## T91. A closure held in a variable and bound later does not get that `$this`

**Impact: Medium · Complexity: Medium-High**

```php
function boundWithoutScope(Foo $foo): void
{
    $closure = function () {
        return $this->x;   // PHPantom: the enclosing $this; should be Foo
    };
    Closure::bind($closure, $foo)();
}
```

A closure literal written as the argument of `Closure::bind()`,
`bindTo()`, `call()` or a `@param-closure-this` parameter gets the bound
`$this`. One assigned to a variable first and bound or passed later keeps
the lexical one: `walk_expr_for_closure_this`
(`src/type_engine/variable/closure_resolution.rs:412-420`) does not rebind
a closure it meets outside a call argument. PHPStan (ed8f520d4) collects
every place the variable is bound or passed to such a parameter and walks
the body with the union of those `$this` types. This is the same "where it
is used later" shape as T47, and D23 (which only covers visibility) reads
the same binding. PHPStan's `closure-this-where-bound.php` (9 of 25 lines
pass) is the fixture to port.

---

## T92. A closure in a ternary, `match` or `??` argument gets no parameter types from the callee

**Impact: Medium · Complexity: Low**

```php
/** @param callable(int): mixed $cb */
function takesCb(callable $cb): void {}

takesCb($c ? fn ($x) => $x : fn ($y) => $y);   // $x and $y: nothing, should be int
takesClosure($maybe ?? fn ($x) => $x);         // same
```

A closure written as a branch of a ternary or a `match` arm is entered
with the branch's narrowing (05f5ddf00), but `try_enter_closure_in_branch`
passes `None` for the parameter types
(`src/type_engine/variable/forward_walk/closures.rs:1309`), so the
callable type of the parameter the whole expression is passed to is lost.
The right operand of `??` and `?:` takes the same path without any
branch handling. Carry the inferred parameter types through into each
branch, as PHPStan does (89e8a3fb1); a ternary that is not an argument
still gets nothing. PHPStan's `closure-argument-in-ternary-match-coalesce.php`
is the fixture to port.

---

## T93. A constant's `@var` naming `static` is not used

**Impact: Low · Complexity: Low-Medium**

```php
class Base
{
    /** @var class-string<static> */
    const IMPL = Base::class;
}

class Child extends Base
{
    public function inChild(): void
    {
        static::IMPL;   // 'Base', should be class-string<static(Child)>
    }
}
```

A class constant is typed from its literal initializer even when its
`@var` names `static`, so access through `static::` or `$this::` gives the
literal instead of a class-string of the late-bound class. PHPStan
(a5b2cc867) types such a constant from the tag, resolving `static` against
the class it is fetched on, while `self::IMPL` still gives the literal.
Properties typed with `static` already work this way (PHPStan's f05e6cee0).
PHPStan's `class-constant-static-type.php` (10 of 11 lines fail) is the
fixture to port.

---

## T94. A template is not inferred from what the rest of a union parameter leaves, nor pinned by invariance

**Impact: Low-Medium · Complexity: Medium**

```php
/**
 * @template T
 * @param array<T|array<T>> $a
 * @return T
 */
function flattenOne(array $a) {}

flattenOne([1, [2]]);   // 2, should be 1|2

/** @param Inv<int> $int */
put($int, 'a');         // int|'a', should be int (Inv<T> is invariant)
```

Three inference rules are missing. A naked `T` in a union parameter should
take the parts of the argument the union's other members take nothing from
(PHPStan b27c95e14, and 9009ca679 for a union bound). A template in a
contravariant position, such as `Consumer<T>` with
`@template-contravariant`, should be bounded from above by the argument
rather than joined with the other arguments (368e3af36). And an argument
in an invariant position should fix the template exactly, so a later
argument cannot widen it (d69b963af). PHPStan's
`template-union-naked-and-nested.php` (5 of 8 lines fail) and
`template-bounds-variance.php` (0 of 5 pass) are the fixtures to port. The
two SKIPs in the ported `tests/phpstan_nsrt/template-invariant-pin.php`
are this item.

---

## T95. A variable assigned from a ternary does not narrow when its condition is checked later

**Impact: Low-Medium · Complexity: Medium**

```php
$lines = $withImages ? 5 : 4;
if ($withImages) {
    $lines;   // 4|5, should be 5
} else {
    $lines;   // 4|5, should be 4
}
```

Assigning from a ternary forgets which branch gave which value. PHPStan
(549e80623) records, with the assignment, that the condition being true
means the variable holds the then-branch's type and false means the
else-branch's, so a later check of the same condition narrows the
variable too (and, through it, anything compared with it, such as an
`explode()` limit). The fact must be dropped when the variable or anything
the condition reads is reassigned. PHPStan's
`ternary-assign-condition-narrows-variable.php` (1 of 10 lines pass) is
the fixture to port.

---

## T96. `class-string-map` and templates declared by array keys

**Impact: Low-Medium · Complexity: Medium-High**

```php
/**
 * @param class-string-map<T of Foo, list<T>> $m
 * @param array<K of 'a'|'b'|'c', array{a: int, b: string, c: bool}[K]> $c
 */
function f(array $m, array $c): void
{
    $m[Bar::class];   // should be list<Bar>
    $c['a'];          // should be int
}
```

A key type can declare a template (`K of …`) that the value type then
depends on, so each key is paired with the value of its own type.
`class-string-map<T of Foo, V>` is the best-known form of this, used by
Psalm-annotated service locators and registries. Nothing in `src/`
handles either form: the docblock type parser does not accept a template
declaration in a key position. PHPStan supports both (90b17f01c). The
ported `tests/psalm_assertions/template_class_string_map.php` covers only
the method returns around such a map, not the map itself. PHPStan's
`class-string-map-outer-templates.php` (0 of 4 lines pass) and
`array-shape-template-key.php` (1 of 34 pass) are the fixtures to port,
and mir's `tests/fixtures/by-kind/invalid_argument/class_string_map_*.phpt`
(implementation in `crates/mir-analyzer/src/parser/docblock/types.rs`).

---

## T97. `@phpstan-assert` on a property hook

**Impact: Low · Complexity: Medium**

```php
public bool $sponsored {
    /** @phpstan-assert-if-true !null $this->sponsorName */
    get => $this->sponsorName !== null;
}

if ($sponsor->sponsored) {
    $sponsor->sponsorName;   // ?string, should be string
}
```

A `get` hook can carry `@phpstan-assert-if-true` and friends (above the
hook or above the property), so reading the property in a condition
narrows what the tag names, the way a call to an asserting method does.
The tags are not read there. PHPStan supports it, including tags on an
interface's hook declaration (61027562a). The value is low until hooks are
common. PHPStan's `property-hook-asserts.php` (5 of 19 lines pass) is the
fixture to port.

---

## T98. A pipe into a type check does not narrow

**Impact: Low · Complexity: Low**

```php
if ($a |> is_int(...)) {
    $a;   // mixed, should be int
}
```

PHP 8.5's pipe operator passes its left side as the argument of the
callable on its right, so `$a |> is_int(...)` is `is_int($a)` and should
narrow the same way, as should a pipe into a user function or method with
`@phpstan-assert-if-true`. The condition is not recognised as a call.
PHPStan (07b8ca32a) narrows by the call the pipe is analysed as. Rewrite
the pipe to that call where condition facts are extracted. PHPStan's
`pipe-operator-narrowing.php` (0 of 5 lines pass) is the fixture to port.

---

## T99. `instanceof` a subclass drops the generic parent's type arguments

**Impact: Medium · Complexity: Low-Medium**

```php
/** @param Collection<int, User> $users */
function f(Collection $users): void
{
    if ($users instanceof ArrayCollection) {
        $users;   // ArrayCollection, should be ArrayCollection<int, User>
    }
}
```

When the checked class is a subtype of the variable's class,
`instanceof_member` returns the bare checked class
(`src/type_engine/type_ops/condition_facts/class_checks.rs:940-942`), so
the template arguments the variable carried are lost. Psalm (91e9ccdd2d,
`AssertionReconciler::inferTemplateParamsFromParent`) maps the parent's
arguments back through the child's `@extends`/`@implements` when the
child passes its own templates straight through to the parent, giving
`ArrayCollection<int, User>`. A child that fixes or reorders them in a
way that cannot be inverted keeps the bare type. mir does the same
(`crates/mir-analyzer/src/narrowing/instanceof_core.rs`
`project_type_params_onto_subclass`), direct parent or interface only.
It also maps the arguments across when the child has no clause but the
same number of templates; that is a guess, don't copy it.

---

## T100. Overloaded signatures from `@psalm-overload` and repeated `@method` tags

**Impact: Low-Medium · Complexity: Medium**

```php
/**
 * @method PagedResult search(LimitedQuery $query)
 * @method PlainResult search(UnlimitedQuery $query)
 */
final class Searcher {}

$searcher->search(new UnlimitedQuery());   // PagedResult, should be PlainResult
```

A function or magic method can declare several signatures and return
different types depending on the arguments. `@psalm-overload` is not read
anywhere, and `add_own` (`src/virtual_members/phpdoc.rs:321-325`) keeps
every repeated `@method` tag, but the first one wins. `FunctionInfo::overloads`
(`src/types/function.rs:248`, and the call target's copy at line 57) holds
parameter lists only, for the argument checks of stub functions, not a
return type per signature. Psalm (36339e41b3, 53aeac6161) picks the first
overload whose parameters accept the arguments, and otherwise the last.
Pick the first overload the arguments fit, else the declared signature,
else the last overload, and let signature help show one signature per
overload. The ported `tests/psalm_assertions/magic_method_annotation.php`
has a SKIP for this ("PHPantom gives `PagedResult`").

---

## T101. A function whose body is a single type check does not narrow its argument

**Impact: Low-Medium · Complexity: Medium**

```php
function is_a_instance(A|B $ab): bool
{
    return $ab instanceof A;
}

if (is_a_instance($x)) {
    $x;   // A|B, should be A
}
array_filter($abs, is_a_instance(...));   // array<int, A|B>, should be array<int, A>
```

A function, method or closure whose whole body is one `return` of an
`instanceof`, an `is_*()` call, a `=== null` / `!== null` comparison or a
negation of one of these, and that has no assert tags of its own, acts as
a type guard on that parameter. Mago (14269d619,
`crates/codex/src/scanner/assertion_inference.rs`) derives if-true and
if-false assertions from such bodies at scan time. PHPantom reads a body
only for an inline filter callback (`src/type_engine/variable/callback_narrowing.rs`),
so a named function or a first-class callable passed to `array_filter()`
gives nothing; the SKIPs in `tests/mago/array_filter_predicates.php` are
this item. PHPStan does not do this, so it is a convenience beyond the
reference checkers rather than a gap against them.

---

## T104. A check on a property or array element does not prove its container exists

**Impact: Medium · Complexity: Medium**

```php
function f(?Bag $x, ?array $a): void
{
    if (count($x->items) > 0) {
        $x;   // ?Bag, should be Bag
    }
    if (in_array('k', $a, true)) {
        $a;   // ?array, should be array
    }
}
```

Reading a property of `null` gives `null` with a warning, so a check that
can only pass on a real value proves the object was there: a comparison
with a non-null value, `isset()`, `is_null()` in its false branch,
`str_contains()`, `is_a()`, `get_debug_type()` and the other checks that
narrow a variable. Likewise `count()`, `strlen()`, `in_array()`,
`array_key_exists()` and `array_key_first()` throw a `TypeError` on
`null`, so getting past one proves its array or string argument is not
`null`. The same holds through nullsafe chains (`$x?->a?->b === 'v'`
proves `$x` and `$x->a`) and for the argument an `@psalm-assert-if-true`
names. We narrow the property or the element but never its container.
The SKIPs in `tests/mir/type_check_mismatch/` naming this item cover the
cases.

---

## T105. Class-name checks narrow only some subjects and spellings

**Impact: Low-Medium · Complexity: Medium**

```php
function f(Foo|Bar $x): void
{
    if (get_class($x) == 'Foo') { $x; }   // Foo|Bar, should be Foo
    if ($x::class === 'Foo') { $x; }      // Foo|Bar, should be Foo
}
```

`get_class($x) === Foo::class` and `$x::class === Foo::class` narrow a
local variable (`src/type_engine/type_ops/condition_facts/class_checks.rs`),
but several spellings and subjects of the same check do not:

- a loose `==` or `!=`, a class name written as a string, or a reversed
  comparison;
- a property or static property as the subject, for `get_class()`,
  `::class`, `gettype()` and `get_debug_type()`;
- `get_parent_class($x) === Foo::class`, which proves a strict subclass;
- `array_key_exists(Foo::class, class_implements($x))` and
  `class_parents()`;
- `is_a($c, Foo::class, true)` and `is_subclass_of()` on a
  `class-string`, which should give `class-string<Foo>`;
- a loose `==` against an enum case, and the false branch of a check
  against `self`, `static` or `parent` in a final class.

The SKIPs in `tests/mir/type_check_mismatch/` naming this item are the
cases.

---

## T106. Writes PHPantom does not see leave a narrowed value in place

**Impact: Medium · Complexity: Medium**

```php
private int $foo = 0;

public function run(): void
{
    $this->foo = 1;
    $this->maybeWrite();   // returns int, sometimes sets $this->foo = 2
    $this->foo;            // 1, should be int
}
```

A write happens and the narrowing survives it, so the type is wrong
rather than loose, and diagnostics built on it can be false positives. The cases the ported suites found:

- a `$this` method call that returns a value is read as computing it
  only (`CallEffect::None` in
  `src/type_engine/variable/forward_walk/receiver_mutation.rs`), and so
  is one in an `if` condition (`if (!$this->load()) return;`);
- a closure that writes a property of an object it is passed or
  captures by reference, called later (`$c($this)`), and a closure body
  that keeps the narrowing of a captured object's property, or of
  `$this`'s, from where it was created;
- a by-reference closure called after its variable was rebound with
  `=&`, a by-reference `foreach` or `[&$x]`, after it escaped, or inside
  a `try` whose `catch` then sees only its last write;
- a variable bound by reference to a static property, when a call writes
  the property;
- a narrowed `$a[$k]` after a write or `unset()` through another key
  that may be the same one (`$g[$k]['lit'] = 6; $g['x']['lit'] = 's';`).

The SKIPs are in `tests/phpstan_nsrt/` (`method-call-preserved-properties.php`,
`bug-13735b.php`, `bug-13563.php`, `specified-types-closure-use.php`,
`closure-byref-uses-at-invocation.php`) and `tests/psalm_assertions/`
(`type_reconciliation_conditional.php`, `reference_constraint.php`,
`array_assignment.php`, `array_access.php`).

---

## T107. Built-in results that can change between calls are remembered

**Impact: Low-Medium · Complexity: Low**

```php
if (file_get_contents($path) === 'data') {
    file_get_contents($path);   // 'data', should be string|false
}
if (ob_get_level() === 2) {
    ob_get_clean();
    ob_get_level();             // 2, should be 1
}
```

A call compared in a condition is remembered for the next identical
call, which is only right when nothing can change its result in
between. `file_get_contents()`, `fopen()`, `shell_exec()`, `realpath()`,
`IntlCalendar::getNow()` and a function marked `@phpstan-impure` read
state outside the program, and `file_put_contents()`, `header()` and
`ob_get_clean()` change the state another built-in reports, so the
remembered result should be forgotten or updated. The SKIPs are in
`tests/phpstan_nsrt/` (`filesystem-functions.php`,
`side-effects-builtin-areas.php`, `side-effects-remembered-results.php`,
`impure-call-asserts-not-remembered.php`, `side-effects-headers-php8.php`,
`output-buffering.php`, `bug-13416.php`).

---

## T108. A loop or jump leaves a variable narrower than what reaches the code after it

**Impact: Medium · Complexity: Medium-High**

```php
$a = $b = $c = $d = $e = 'x';
while ($n-- > 0) { $e = $d; $d = $c; $c = $b; $b = $a; $a = 'y'; }
$e;   // 'x', should be 'x'|'y'
```

Values that need several iterations to propagate, or that leave a loop by
an unusual route, are missing after it:

- a loop stops re-walking before its types stop changing (the chain
  above, a `for` whose step pushes onto an array, a counter written in a
  nested `if` condition of `while (true)`, `$i--` in a `while`
  condition);
- `while (true)` left both by `break 2` from an inner loop and by its
  own `break` keeps only the `break 2` state;
- a `break` out of a `try` ignores what the `finally` block assigns.

The SKIPs are in `tests/phpstan_nsrt/` (`loop-widening-fixpoint.php`,
`loop-generalize-written-variables.php`, `by-ref-closure-list-widening.php`,
`nested-loop-counter.php`, `loop-join-conditional-expressions.php`,
`bug-15726.php`, `bug-15849.php`) and `tests/psalm_assertions/loop_while.php`.

---

## T109. A narrowing removes a type the value can still have

**Impact: Medium · Complexity: Low-Medium**

```php
class A {}   // not final
/** @var A|stdClass $x */
if ($x::class === A::class) {} else {
    $x;   // stdClass, should be A|stdClass (a subclass of A gets here)
}
```

Each of these narrows to something the value is not, or to `never`
where code still runs:

- the false branch of an exact class check (`$x::class ===`,
  `get_debug_type($x) !==`) removes a class that is not final;
- `is_a()` or `instanceof` of a class PHPantom cannot load replaces the
  type instead of intersecting it, and so do `===` and a strict
  `in_array()` against a value of another type (`A&B` becomes `C`, not
  `A&B&C`);
- an assignment on the right of a comparison is applied to its left
  operand (`$y < ($y = 10)`);
- a nullsafe call that writes its receiver by reference narrows it to
  `never`;
- a `list{…}` shape with a key a list cannot have, and the true branch
  of `array_is_list()` on a shape with optional string keys, become
  `never` instead of dropping the impossible keys;
- merging two large unions of shapes makes a key required that one
  side lacks.
- a readonly property keeps the value its constructor assigned in a
  class with `__sleep()`, whose objects can come back from
  `unserialize()` without the constructor running.

The SKIPs are in `tests/psalm_assertions/` (`type_reconciliation_conditional.php`,
`type_reconciliation_comparison_assertion.php`, `intersection_type.php`,
`type_reconciliation_value.php`, `type_reconciliation_type.php`) and
`tests/phpstan_nsrt/` (`array-shape-list-optional.php`, `bug-14938.php`,
`preserve-large-constant-array.php`, `bug-15056.php`).

---

## T110. Conditional return types take the wrong branch

**Impact: Low-Medium · Complexity: Medium**

```php
/** @template T @param T $val @return ($val is array ? T : null) */
function validateArray(mixed $val): ?array {}

/** @var array{a: int}|string $as */
validateArray($as);   // array{a: int}|string|null, should be array{a: int}|null
```

- The branch a condition picks keeps the template unnarrowed, so the
  `string` half of the argument comes back from the `array` branch.
- `($id is class-string<T> ? T : 'other')` binds `T` from the argument
  instead of testing it against the `T` the other arguments bound.
- A condition on a class template is tested against the template's
  bound, not the argument the class was given (`Map<string, int>` takes
  the `K is array-key` else branch).
- A template given `mixed` or a plain `iterable` takes only the true
  branch of `(T is array ? 'Y' : 'N')`, and one tested against an enum
  case takes both.
- A condition testing an array-shape parameter returns the argument's
  type instead of either branch.
- In a namespace, `falsy` the type and `\falsy` a class of that name
  are mixed up.
- A conditional on a variadic parameter called with no arguments is
  left undecided.

The SKIPs are in `tests/phpstan_nsrt/` (`conditional-type-for-parameter-template.php`,
`bug-8048.php`, `conditional-return-type-template-binding.php`,
`bug-15321.php`, `bug-3853.php`, `conditional-types-with-templates.php`),
`tests/psalm_assertions/template_conditional_return_type.php` and
`tests/mir/generics/conditional_return_template_enum_case_resolves.php`.

---

## T111. Inherited and merged docblocks give the wrong type

**Impact: Low-Medium · Complexity: Low-Medium**

```php
/** @extends Base<self> */ class Child extends Base {}
final class GrandChild extends Child {}

(new GrandChild())->get();   // GrandChild, should be Child
```

- `self` in an `@extends` or `@implements` argument becomes the class
  the member is called on, or stays `self`.
- An override that documents only some of its parameters replaces the
  inherited docblock instead of merging with it parameter by parameter,
  and one with no docblock does not inherit `@param-out`.
- An inherited `@return` replaces a narrower native return type on the
  override, where the two should be combined.
- An unresolvable `@psalm-param` overrides a valid `@param`, and an
  imported type alias the source class does not declare is read as a
  class name.
- With several `@mixin` tags, a templated `@mixin T` loses to a named
  mixin even when it comes first.
- Reading a magic property after a write gives the `@property-write`
  type instead of the `@property-read` one.
- `@phpstan-self-out` on a static method is applied to the receiver.

The SKIPs are in `tests/psalm_assertions/` (`template_class_template_extends.php`,
`docblock_inheritance.php`, `mixin_annotation.php`, `magic_property.php`),
`tests/phpstan_nsrt/` (`bug-15842.php`, `psalm-prefix-unresolvable.php`,
`self-out.php`) and `tests/mir/generics/` (`template_implements_self_arg.php`,
`import_type_cross_file_chain_and_unknown.php`).

---

## T112. A template's name leaks into a result

**Impact: Low-Medium · Complexity: Medium**

```php
/** @template R @param Closure<T>(T): R $cb @return R */
function m(Closure $cb) {}

/** @var Closure<U>(U): list<U> $own */
m($own);   // list<U>, should be mixed
```

A template that nothing binds should resolve to its bound (or `mixed`)
before it reaches the caller, but several paths hand its name on:

- a callable's own template, through a callee or a pipeline of
  callables, and a first-class callable's templates;
- substituting into a generic closure type captures the closure's own
  template of the same name;
- a parent's template through a subclass that declares none;
- a template bound that names another template;
- an unbound class template in a return type, which should fall back to
  the native return type;
- a template bound from a bare `callable` falls back to its default
  instead of `mixed`.

The SKIPs are in `tests/psalm_assertions/` (`template_callable_template.php`,
`template_function_template.php`, `callable.php`),
`tests/phpstan_nsrt/nested-generic-incomplete-constructor.php` and
`tests/mir/generics/` (`bare_subclass_infers_template_through_ancestor.php`,
`unbound_class_template_return_falls_back_to_native_hint.php`).

---

## T113. Built-ins and operators are typed narrower than what PHP returns

**Impact: Low-Medium · Complexity: Low**

```php
`ls`;                       // string, should be string|false|null
$s ** 0;                    // 1, should be 1|1.0
2 ** 62 + 2 ** 62 - 1;      // int, should be float (it overflows)
```

- A backtick command is typed `string`.
- `null ** $int` and `$string ** 0` leave out the float result, and an
  integer sum that overflows stays `int`.
- `settype()` on an array element does not change the element, and
  `settype($o, 'object')` on an object gives `stdClass`.
- `array_flip()` of numeric-string values keeps them as string keys,
  where PHP casts them to `int`.
- `array_splice()` with a replacement shape that has optional keys puts
  values at the wrong positions.
- `preg_match_all()` with `PREG_SET_ORDER` drops an unmatched group that
  comes before a matched one, and types `MARK` as a scalar.
- Destructuring an `ArrayAccess` object drops the `null` its offset type
  allows.
- A by-reference argument with no `@param-out` keeps its old type after
  the call, where it should take the parameter's type.
- Side effects in the keys of an array write (`$a[array_shift($q)]++`,
  `$a[$i++][$i++]`) are not evaluated once and in PHP's order.

The SKIPs are in `tests/phpstan_nsrt/` (`varying-expressions-not-remembered.php`,
`pow.php`, `set-type-type-specifying.php`, `array-flip.php`,
`array_splice.php`, `preg_match_all_shapes.php`) and
`tests/psalm_assertions/` (`binary_operation.php`, `loop_foreach.php`,
`template_function_template.php`, `array_assignment.php`).

---

## T114. Joining two branches merges shapes with different keys into one with optional keys

**Impact: Medium · Complexity: Medium-High**

```php
$x = ['ab'];
if (rand(0, 1)) { $x[] = 'xy'; }
if (count($x) > 1) {
    $x;   // list{0: 'ab', 1?: 'xy'}, should be array{'ab', 'xy'}
}

foreach ($rows as $k => $row) {
    $a[$k]['foo'][] = $row;
    $a[$k]['bar'][] = $row;   // every key optional, should keep which go together
}
```

Where the two sides of a join hold shapes with different keys, the
result is one shape whose differing keys are optional, so which keys go
together is lost and a later check cannot pick a side. PHPStan keeps the
shapes apart up to a size limit. The same happens to the entries of an
array written under a key that is not a literal. Most of the
`tests/phpstan_nsrt/preg_match_shapes.php` SKIPs are this, with
`bug11480.php`, `bug-10025.php`, `bug-10640.php`, `bug-12078.php`,
`bug-6173.php`, `bug-15906.php`, `bug-13786.php` and `bug-15854.php`.
Mind P87 in `performance.md`: keeping shapes apart must not make the
joins it measures slower.

---

## T115. Array functions lose a literal array's keys and shape

**Impact: Low-Medium · Complexity: Low-Medium**

```php
$i = [1, 2, 3];
array_diff($i, []);   // array<int<0, max>, 1|2|3>, should be array<0|1|2, 1|2|3>
key(['abc', 123]);    // int, should be 0|1
```

- `array_diff()`, `array_unique()`, `array_filter()` and `key()` widen a
  literal list's keys to `int<0, max>` or `int`, and `array_unique()`
  forgets that the list is non-empty.
- `array_keys()` of a shape with an optional key gives a list instead of
  a shape, and `array_intersect_key()` gives an unbounded `list<…>`
  where the number of entries is bounded.
- `array_filter()` with a `null` callback and a mode does not remove
  falsy values, and of an array whose values are all falsy is not
  `array{}`.
- `array_reduce()` over an empty array is not its initial value.
- `array_map()` over a union of shapes merges the union.
- `array_key_first()` of a list is not `0|null` (`0` once non-empty).
- `array_merge()` or `array_replace()` of a spread union of a literal
  list and an empty array gives a generic array.
- `array_splice()` on a literal list gives a generic array instead of a
  list.
- `array_change_key_case()` with an unknown case on a shape.
- `array_find()` does not see that the callback holds for the shape's
  first entry.
- An element read at a key found by a strict `array_search()` is not
  narrowed to the needle's type.

The SKIPs are in `tests/phpstan_nsrt/` (`array-functions.php`,
`array-intersect-key.php`, `array_keys-phpstan.php`, `array-filter-php8.php`,
`bug-14081.php`, `bug-14526.php`, `bug-14472.php`, `array-change-key-case.php`,
`array-search-existing.php`, `equality-narrowing-new-world.php`) and Pun's
`coverage/array-keys-constant/keys.php`, `argument-based-arrays/diff.php` and
`array-find-narrowing/rows.php`.

---

## T116. Array writes, spreads and operators lose a shape's keys

**Impact: Low-Medium · Complexity: Low-Medium**

```php
/** @var list<int>|null $a */
$a[0] = 5;   // non-empty-array<int, int>, should be list{5, ...<int>}

/** @var array{page?: int, search?: string} $q */
$copy = [...$q];   // array<string, int|string>, should be array{page?: int, search?: string}
```

- Writing index 0 into a list loses the list, and a nested write at a
  negative key is not keyed at that key.
- Spreading a shape with string keys, or a `non-empty-list` (which keeps
  its first element), into an array literal gives a generic array.
- `+` drops the keys its right-hand shape guarantees.
- An intersection of a shape and a generic array is not reduced to one
  shape.
- `unset()` with a variable holding a known key makes every entry
  optional.
- A nested read through a static property with a variable key ignores
  the narrowed write.
- A by-reference `foreach` over a shape keeps the old values and opens
  the shape, and one over an array writes the loop variable's
  intermediate types back into it.
- Destructuring a key an open shape does not list includes the listed
  keys' value types, and destructuring an iterable in a `foreach` value
  gives `mixed`.
- Writing another key of an array forgets that an element under a
  different key of it exists.
- A shape whose only key is optional and is known non-empty keeps the
  key optional.
- An auto-incremented key right below `PHP_INT_MAX` gives up the shape.
- After a `foreach` over a shape, the loop variables are not its last
  entry, and a `foreach` over a variable holding one of a few literal
  arrays, or appending to the array it iterates, is not followed entry
  by entry.

The SKIPs are in `tests/psalm_assertions/` (`array_assignment.php`,
`binary_operation.php`, `array_access.php`, `loop_foreach.php`,
`list.php`, `constant_test.php`), `tests/phpstan_nsrt/` (`bug-7776.php`,
`bug-15391.php`, `bug-13802.php`, `bug-15250.php`, `write-other-literal-offset.php`,
`foreach-loop-variables.php`, `bug-8924.php`, `bug-9753.php`,
`prestashop-breakdowns-empty-array.php`) and
`tests/mir/array_destructuring/identical_empty_array_keeps_open_and_optional_shapes.php`.

---

## T117. Unsealed array shapes are only partly modelled

**Impact: Low · Complexity: Medium**

```php
/** @param array{a: int, ...<'b'|'c', string>} $b */
$b;   // kept as written, should be array{a: int, b?: string, c?: string}

$a = [1, 2, 3];
$a[$i] = 4;   // non-empty-array<int, 1|2|3|4>, should be array{0: 1|4, 1: 2|4, 2: 3|4, ...<int, 4>}
```

`array{…, ...<K, V>}` is parsed and printed, but little else knows it:
extras over a finite key set should become optional keys and an invalid
key type `int|string`; reading a key the shape does not list should give
only the extras' value type; iterating should give the listed keys and
the extras' key type; `isset()` of an impossible key should give
`never`; `array_search()`, `array_sum()`, `array_combine()`,
`array_fill_keys()`, `array_flip()` and `+` should keep the listed
entries; a template in `...<int, T>` should bind from the extras only;
and a write at a key range that runs past the listed keys, or an array
literal mixing literal and variable keys, should give an unsealed shape
rather than `array<K, V>`. `array<'foo', string>` should also print as
`array{foo?: string}`. The SKIPs are in `tests/phpstan_nsrt/`
(`unsealed-array-shapes.php`, `constant-array-type-set.php`,
`array-combine-php8.php`, `array-fill-keys.php`, `array-flip.php`,
`array-sum.php`, `bug-14799.php`, `array-intersect-key.php`,
`bug-15890.php`).

---

## T118. Literal values the evaluator does not fold

**Impact: Low · Complexity: Low**

```php
strlen(INF);           // int, should be 3
7.0 % 4;               // int, should be 3
/** @param 1|2|3 $c */
$c % 3;                // int, should be 0|1|2
sprintf('%d-%d', $u, 1);   // string, should be the literals for each $u
```

- `INF`, `NAN` and `PHP_INT_MIN` converted to strings, `0.0` told apart
  from `-0.0`, and a double-quoted string's escapes decoded.
- A float literal argument typed `float` instead of its value, and
  `(float) '1e999'` and `(int) -9.2233720368547758E+18` folded.
- Arithmetic on null, bool, float or string operands, or on a small
  union of literals (`%`, `**`, `~`, `& 0`), and a negative exponent
  giving `float`.
- String interpolation of an integer range (`"$r"` for `int<0, 2>`)
  folded to its literals, as `strval()` already is, and `sprintf()` with
  a union of literal arguments.
- A built-in called with named arguments, or through a literal callable
  (`('strlen')('abc')`), evaluated on its arguments.
- A class constant initialised with `true` or `false` read as `bool`
  through `$foo::CONST`.

The SKIPs are in Pun's `strlen/values.php` and `strlen/flow.php`,
`tests/phpstan_nsrt/` (`modulo-operator.php`, `power-integer-intervals.php`,
`pow.php`, `integer-union-bounds.php`, `bug-13378.php`, `deducted-types.php`),
`tests/psalm_assertions/` (`binary_operation.php`, `cast.php`) and
`tests/wordpress_stubs/data/return/` (`maybe-serialize.php`, `stripslashes.php`).

---

## T119. Built-ins declare looser return types than PHP's

**Impact: Low-Medium · Complexity: Low**

```php
session_status();   // int, should be 0|1|2
filesize($f);       // int|false, should be int<0, max>|false
```

The stubs' return types are looser than what the functions can return:
`session_status()` (`0|1|2`), `json_last_error()` (its constants),
`filesize()` (`int<0, max>|false`), `headers_list()`
(`list<non-empty-string>`), `strcoll()` (`int<-1, 1>`),
`Locale::getDefault()` (`non-empty-string`), `array_unshift()`
(`int<1, max>`), `ini_get('precision')` (`numeric-string`),
`random_bytes(3)` (`non-empty-string`), `DateInterval::$days` from
`diff()` (`int`), `Randomizer::pickArrayKeys()`, and
`ReflectionClass::implementsInterface()`, which should narrow the
reflection's template as Psalm's stub does. Stub patches in
`src/stub_patches/`, as for B1149. The SKIPs are in `tests/phpstan_nsrt/`
(`side-effects-builtin-areas.php`, `side-effects-global-state.php`,
`side-effects-reads-written-arguments.php`, `side-effects-filesystem-writes.php`,
`bug-14428.php`, `bug-15256-shadowed-functions.php`) and
`tests/psalm_assertions/type_reconciliation_conditional.php`.

---

## T120. A check inside a larger expression does not narrow

**Impact: Medium · Complexity: Medium**

```php
if ($r = $min !== null) { $min; }    // ?int, should be int
if ($x ?? false) {} else { $x; }      // not narrowed
if ((bool) strlen($s)) {} else { $s; } // string, should be ''
```

The same check narrows on its own but not where it sits:

- an assignment in a condition does not pass on its right side's
  narrowing (`if ($v = $box?->get())` should prove `$box`);
- a falsy check on `$x ?? <falsy value>`, and a truthy
  `$a?->m() ?? <falsy value>` other than `?? false`;
- `instanceof` on `($arr['k'] ?? null)`;
- the falsy branch of a cast (`(bool) strlen($x)`, `(string) $int`), and
  `!($s != null)`;
- comparing `$x++` or `$x--` with a literal;
- `$x?->m() === null` where `m()` cannot return `null`;
- `array_key_exists()` inside `(… && …) === true`;
- comparing a ternary's result does not narrow the operands of the arm
  that produced it, and a ternary's condition does not narrow a repeated
  call in its true arm;
- an assertion call used as the receiver of a chained call, an `assert()`
  joined by `&&` in an expression statement, and an unconditional
  assertion in the left operand of a `&&` or `||` statement;
- a check on a variable assigned from `$c->current()->result` does not
  narrow that chain.

The SKIPs are in `tests/psalm_assertions/` (`type_reconciliation_type_algebra.php`,
`type_reconciliation_isset.php`, `type_reconciliation_conditional.php`),
`tests/phpstan_nsrt/` (`coalesce-non-null-left-in-falsey-context.php`,
`bug-7639.php`, `narrow-cast.php`, `loose-equality-narrowing.php`,
`bug-5473.php`, `boolean-and-conditional-holders-mixed-context.php`,
`bug-15307.php`, `bug-15785.php`), `tests/mago/short_circuit_assignment.php`,
`tests/mir/type_check_mismatch/nullsafe_method_call_null_check_narrows_receiver.php`
and Pun's `coverage/max/remembered-function-calls.php`.

---

## T121. Comparisons and type checks that do not narrow

**Impact: Medium · Complexity: Medium**

```php
if (!strlen($s)) { $s; }                        // string, should be ''
if (get_debug_type($m) === 'int') { $m; }       // mixed, should be int
match ($type) { 'org' => 1, 'prof', 'mp' => 2 };
$type;                                           // string, should be 'mp'|'org'|'prof'
```

- A falsy `strlen()` or `mb_strlen()`, including `== false`.
- A loose `==` does not remove the types that can never equal the other
  side (`bool|int == array`, `Plain|string == 'a'` without
  `__toString()`, `int == '5'`, `mixed == NAN`).
- `gettype() === 'resource'` (and `'resource (closed)'`) in its false
  branch, and `get_debug_type()` against a scalar name.
- A long `||` chain of string `===` checks in its true branch.
- A `switch` on `array-key` with string cases, a `match` arm on its
  subject, and a `match` with no `default` on its subject after it.
- `iterator_count()` compared with 0, `array_key_exists()` on `mixed`,
  and passing an untyped value to a built-in that accepts only arrays.
- `method_exists()` does not rule out a final class that lacks the
  method, nor add `hasMethod()` to a class-typed or template-typed value
  (and `hasMethod()`/`hasProperty()` are dropped by a later
  `instanceof`).
- `!is_countable()` keeps arrays and `Countable` classes, and the false
  branch of an `iterable<K, V>` assertion keeps a `Generator<K, V>` it
  covers.
- `instanceof $this`, `$x->{$name} instanceof Foo`, and `===` between
  two template-typed values.
- `@phpstan-assert-if-true` naming one member of a union of shapes in
  its true branch.
- A `foreach` that exits on some entries does not narrow the array
  after it.
- A `catch` after an earlier `catch` of the same class, and the false
  branch of `is_int($x) && ctype_digit($x)`.
- A function with an `@phpstan-assert-if-true` on a parameter loses its
  return type in a truthiness check (`scandir()`).

The SKIPs are in `tests/phpstan_nsrt/` (`bug-13688.php`, `loose-equality-narrowing.php`,
`bug-4890.php`, `bug-4890-php8.php`, `this-subtractable.php`, `bug-13301-php8.php`,
`array-reverse.php`, `template-bound-subtype.php`, `bug-13735b.php`,
`assert-if-true-merged-shapes.php`, `bug-12434.php`, `bug-15250.php`,
`bug-5755.php`, `bug-13959.php`, `dead-catch.php`, `ctype-digit.php`,
`bug-14705.php`), `tests/psalm_assertions/` (`type_reconciliation_conditional.php`,
`type_reconciliation_comparison_assertion.php`, `type_reconciliation_type_algebra.php`,
`type_reconciliation_value.php`, `switch_type.php`, `match.php`),
`tests/mir/` (`type_check_mismatch/iterator_count_narrowing.php`,
`type_check_mismatch/is_countable_and_iterable_false_branch_class_hierarchy_exclusion.php`,
`type_check_mismatch/self_static_parent_atom_false_branch_exclusion.php`,
`generics/match_literal_arm_narrows_subject.php`) and Pun's
`method-exists-false/exists.php`.

---

## T122. `isset()`, `array_key_exists()` and `in_array()` narrow arrays only in part

**Impact: Low-Medium · Complexity: Low-Medium**

```php
/** @param array{b?: ?string} $a */
if (!isset($a['b'])) { $a; }   // array{b?: ?string}, should be array{b?: null}

/** @param list{0?: string, 1?: string, 2?: string} $c */
if (isset($c[2])) { $c; }      // should be list{string, string, string}
```

- `!isset($a['k'])` does not narrow the entry to `null`, nor rule out an
  open shape that always has the key (or a property holding one).
- `isset()` on a list offset is only partly applied, and an `||` of
  `isset()` checks on optional keys does not split a shape that also has
  a required key.
- `isset()` on an optional object-shape property inside an intersection
  does not make it required.
- An `isset()`-and-throw inside a `foreach` over a literal array's keys
  does not make those keys required.
- Narrowing the key after `isset($a[$k])` does not re-read the element.
- A negated non-strict `in_array()` does not remove the elements that
  loosely equal the needle, a positive one does not narrow the only
  entry that can hold it, and one called with named arguments does not
  narrow at all.

The SKIPs are in `tests/psalm_assertions/` (`type_reconciliation_isset.php`,
`type_reconciliation_array_key_exists.php`, `array_access.php`,
`type_reconciliation_in_array.php`) and `tests/phpstan_nsrt/` (`bug-7224.php`,
`bug-15047.php`, `bug-11820.php`).

---

## T123. A guard over two variables is not remembered

**Impact: Low-Medium · Complexity: Medium-High**

```php
if ($nullable === null && $this === self::ALLOW_ONLY_INT) {
    throw new LogicException();
}
match ($this) {
    self::ALLOW_ONLY_INT => $nullable,   // ?int, should be int
};
```

A condition that ties two variables together narrows each one only
while both are known at once. After it, narrowing one does not narrow
the other:

- a negated compound guard and a later check of one of its operands (the
  enum discriminant above, a `||` of two variables);
- `$a === $b` followed by a check on `$b`;
- a correlation between two captured variables inside a closure;
- a branch a condition makes impossible (`isset($a['childs'])` on a
  shape without the key) keeps the other variables' types instead of
  leaving the code unreachable.

PHPStan records these as conditional expression holders. T95 is the
assigned-from-a-ternary case of the same mechanism. The SKIPs are in
`tests/phpstan_data/Analyser/scope-in-enum-match-arm-body.php` and
`tests/phpstan_nsrt/` (`bug-6663.php`, `relational-comparison-facts.php`,
`closure-use-conditional-guard-reassigned.php`, `bug-15909.php`,
`bug-10090.php`).

---

## T124. Templates are bound from callables only in part

**Impact: Low-Medium · Complexity: Medium**

```php
/** @template T @param T $a @return T */
function identity($a) {}

$g = identity(...);
$g(1);   // mixed, should be 1

/** @template R @param callable(): R $c @return R */
function call(callable $c) {}
call(fn (): string => 'x');   // string, should be 'x'
```

- A first-class callable of a generic function or method is not itself
  generic, and one of a built-in with several signatures has only one.
- A closure's declared return type, not the narrower type its body
  returns, binds the template; a body wider than the declared type binds
  the body's.
- Calling a generic callable does not bind its template through
  `class-string<T>`, and one that comes from a type alias is not
  instantiated.
- A template that appears only in a callable parameter is not bound as
  contravariant.
- Templates that callbacks feed back into are solved in a single round,
  and a callback's parameter is not narrowed to the template the other
  arguments decide.
- A call to a closure held in a variable is not evaluated with that
  call's arguments.

The SKIPs are in `tests/phpstan_nsrt/` (`first-class-callables.php`,
`template-bound-dependency-order.php`, `generic-callables.php`,
`template-return-variance.php`, `template-accumulator-fixed-point.php`,
`unresolved-template-argument-union-parameter.php`, `bug-15771.php`,
`bug-15415.php`, `closure-byref-uses-at-invocation.php`),
`tests/psalm_assertions/` (`template_callable_template.php`,
`template_class_template.php`, `template_function_template.php`,
`template_conditional_return_type.php`) and
`tests/mir/generics/override_without_docblock_interface_return.php`.

---

## T125. Template arguments are bound loosely or lost

**Impact: Low-Medium · Complexity: Medium**

```php
/** @template T of int|null @param T $a */
function f($a) {
    if (is_int($a)) { $a; }   // int, should be T of int
}

/** @template T of object @param T $t @return T */
function doFoo(object $t = new stdClass()) {}
doFoo();   // object, should be stdClass
```

- Narrowing a template-typed value (`is_int()`, a comparison, `abs()`,
  merging with a range, `instanceof` a class) drops the template instead
  of narrowing it.
- A float literal bound to a template with a float-range or
  float-literal bound is widened to `float`, and a template bounded by
  literals is replaced by its bound in a docblock union.
- An omitted argument does not bind a template from the parameter's
  default, and a template bounded by another template does not widen
  it.
- A template is not bound from a `class-string` argument when the union
  parameter also has generic object members, nor when both parameter
  and argument are nullable generics, nor from `$obj::class`, and
  binding `class-string<T>` ignores the template's bound.
- Call-site variance projections (`*`, `covariant`, `contravariant`) are
  lost or misread; the `contravariant` case reads the projection as the
  element type, which is unsound.
- Iterating a class whose `@extends` passes a wrapped template two
  levels up loses the wrapper.
- Array access on an `ArrayAccess` object does not bind
  `offsetGet()`'s method template.
- A static call through a union of class-strings gives the declared
  return type instead of each class's, and does not fold an enum's
  `from()`.

The SKIPs are in `tests/phpstan_nsrt/` (`bug-11894.php`, `bug-15714.php`,
`template-range-and-constant-float-bound.php`, `template-union-bound-in-union-param.php`,
`bug-9961.php`, `new-in-initializers.php`, `template-call-site-bounds.php`,
`generic-offset-get.php`, `method-call-return-type-fallback.php`),
`tests/psalm_assertions/` (`template_star_projection.php`,
`template_call_site_variance.php`, `template_class_template_extends.php`,
`template_function_class_string_template.php`, `loop_foreach.php`,
`try_catch.php`) and Pun's `phpdoc-unions/controls.php`.

---

## T126. `static`, `$this` and `@phpstan-self-out` lose their type arguments or their marker

**Impact: Low · Complexity: Low-Medium**

```php
/** @var static */ private $next;   // drops the receiver's type arguments
clone(new static, []);              // Foo, should be static(Foo)
```

- Methods called after `@phpstan-self-out static<T&U>` still return
  bare `T`, and a property declared `@var static` drops the receiver's
  template arguments.
- `static::class` passed to `class-string<T>` binds the class, not
  `static`; `new static($b)` in a generic class loses `static`; a
  `static` return through `class-string<self>` should give the class.
- Narrowing `$this` or `static` by `instanceof` drops the marker, so the
  branches do not merge back to `$this`, and a narrowed `static|false`
  result keeps printing as `static(Node)` outside the class.
- PHP 8.5's `clone($obj, [...])` is typed like a plain function call.
- A conditional `@psalm-self-out`/`@phpstan-self-out` is not resolved
  against the call's arguments, `@psalm-self-out $this<U>` is not read,
  one is not inherited through `@inheritDoc`, and one on part of an
  intersection receiver keeps the old type beside the new one.

The SKIPs are in `tests/phpstan_nsrt/` (`bug-12575.php`, `bug-15378.php`,
`bug-15850.php`, `bug-4247.php`, `generic-static-in-class.php`, `bug-7096.php`,
`this-subtractable.php`, `argless-call-narrowing-walked-type.php`,
`clone-with.php`), `tests/psalm_assertions/this_out.php` and
`tests/mir/self_out/`.

---

## T127. Docblock types and tags that are not read

**Impact: Low · Complexity: Low**

```php
/** @return NoReturn */ function f1() {}
f1();   // NoReturn, should be never

/** @var value-of<StringEnum::*> $s */   // left unresolved, should be 'bar'|'foo'
```

- `@return NoReturn` (any case) as `never` when no class has the name.
- An inline `@var` on a parameter that is not promoted.
- `@phan-assert`, `@phan-assert-true-condition` and
  `@phan-assert-false-condition`.
- `@pure-unless-parameter-passed`.
- A class's type alias in a closure's docblock, and a closure's
  `@return` written above it.
- A trait property's `@var` refining its native type.
- `value-of<Enum::*>`, and `->value` on the cases of a `value-of<CONST>`.
- A `class_alias()` name in `@mixin`.
- `T[K]` over function templates (T59 is the class-template case).
- Wildcard constant types `T::*` and `static::*` through a template or
  an interface, which should fall back to the native type when they
  cannot be resolved.
- `array<int, int, int>` and `iterable` with three type arguments, which
  should be `mixed`.

The SKIPs are in `tests/phpstan_nsrt/` (`bug-8242.php`, `bug-9000.php`,
`bug-15890.php`, `bug-4548.php`, `class-constant-wildcard-static-template.php`,
`side-effects-written-arguments.php`, `unresolvable-types.php`),
`tests/mago/parameter_docblock_var.php`, `tests/psalm_assertions/` (`enum.php`,
`mixin_annotation.php`) and `tests/mir/` (`type_check_mismatch/phan_assert_tags.php`,
`type_check_mismatch/arrow_function_docblock_expands_class_type_alias.php`,
`generics/type_alias_namespaced_body_not_re_resolved.php`,
`generics/trait_property_var_docblock_refines_native_hint.php`).

---

## T128. Unions are not simplified

**Impact: Low · Complexity: Low**

```php
/** @var array<int>|array<int|string> $a */   // should be array<int|string>
same($dog, $animal);                          // Dog|Animal, should be Animal
```

A union keeps a member another already covers: a narrower generic array
beside a wider one, `never`, a class beside an interface it implements
(`R|R&I`, `A|Shape`), a callable type beside its own `Closure` class,
`string|mixed` from a conditional return type, and `?:` on `mixed`
spelling out the falsy values. The SKIPs are in `tests/phpstan_nsrt/`
(`array-union-keep-separate.php`, `bug-14571.php`, `bug-15016.php`,
`template-call-site-bounds.php`, `bug-15943.php`, `bug-14799.php`) and
`tests/mir/` (`flow/instanceof_union_absorbs_redundant_intersection.php`,
`type_check_mismatch/or_disjunct_recognizes_is_a_leaf.php`,
`type_check_mismatch/inline_var_closure_signature_resolves_imports.php`,
`flow/conditional_return_type_operator_subject.php`).

---

## T129. Closures, first-class callables and partial application lose their signature

**Impact: Low · Complexity: Low-Medium**

```php
Closure::fromCallable([$plain, 'to']);   // Closure(): string, should be Closure(int): string
sum(1, 2, 3.5, ...);                     // Closure(), should be Closure(float...)
```

- `Closure::fromCallable([$obj, 'm'])` drops the method's parameters.
- Partial application (PHP 8.6) with placeholders over a variadic
  parameter is mistyped, its bound arguments' assignments and
  by-reference writes are not applied, one whose placeholder decides a
  conditional return picks one branch, and one of a static method is not
  a `static` closure.
- `instanceof Closure` on a callable-typed property drops its signature.
- An arrow function passed for `callable(never...)` keeps its declared
  parameter type.
- A closure declared `iterable` is not typed by the `Generator` its body
  yields.
- `::class` on an intersection-typed object has no type.
- A function declared inside another function's body is not analysed.

The SKIPs are in `tests/psalm_assertions/` (`template_class_template.php`,
`partial_function_application.php`), `tests/phpstan_doctrine/data/QueryResult/queryBuilderExpressionTypeResolverPartialFunctionApplication.php`,
`tests/mir/type_check_mismatch/or_instanceof_union_keeps_closure_atom.php`
and `tests/phpstan_nsrt/` (`bug-15285.php`, `iterator_to_array.php`,
`bug-15406.php`, `bug-4875.php`, `bug-15415.php`).

---

## T130. Facts PHPantom forgets though nothing can have changed them

**Impact: Low · Complexity: Low**

```php
if ($foo->bar === null) return;
var_dump($foo);
$foo->bar;   // ?int, should be int
```

- Passing an object to a built-in that only reads it (`var_dump()`), or
  an `(object) [...]` object to a function that writes one of its
  properties, forgets the other properties.
- A remembered call is not kept for `ftell()`, a truthy `session_id()`,
  `isset($arr[printf(…)])`, or a static call spelled with a fully
  qualified class name.
- `??` on a readonly property the constructor assigned still adds
  `null`.
- Nullsafe short-circuiting does not extend through `::`
  (`$a?->b::get()`, `$a?->b::$value`).

The SKIPs are in `tests/phpstan_nsrt/` (`side-effects-written-arguments.php`,
`filesystem-functions.php`, `side-effects-global-state.php`,
`side-effects-remembered-results.php`, `bug-15056.php`,
`bug-nullsafe-prop-static-access.php`),
`tests/psalm_assertions/type_reconciliation_redundant_condition.php` and
Pun's `remembered-static-calls/calls.php`.

---

## T131. `@psalm-external-mutation-free` is not read

**Impact: Low · Complexity: Low-Medium**

```php
class Service {
    /** @psalm-external-mutation-free */
    public function save(Logger $logger): void {}
}

function f(Service $s, Logger $logger): void
{
    $logger->tag = 'set';
    $s->save($logger);
    $logger->tag;   // ?string, should be 'set'
}
```

A method that returns nothing is read as changing the objects it is
handed (`CallEffect::Changes` in
`src/type_engine/variable/forward_walk/receiver_mutation.rs`), so what was
narrowed on an argument goes after the call.
`@psalm-external-mutation-free` and `@psalm-mutation-free` promise the
method writes nothing outside its own object (the second not even that),
which Psalm and mir read to keep the argument's narrowing. The SKIP in
`tests/mir/property_narrowing_invalidation/impure_call_argument_invalidates_narrowing.php`
naming this item is the case.
