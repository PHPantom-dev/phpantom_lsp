# PHPantom — Diagnostics

Items are ordered by **impact** (descending), then **complexity** (ascending)
within the same impact tier.

| Label      | Scale                                                                                                                  |
| ---------- | ---------------------------------------------------------------------------------------------------------------------- |
| **Impact** | **Critical**, **High**, **Medium-High**, **Medium**, **Low-Medium**, **Low**                                           |
| **Complexity** | **Low** (mechanical/boilerplate, no design decisions), **Medium** (self-contained, follows an existing pattern), **Medium-High** (spans modules, some new design), **High** (shared/core subsystem, correctness or performance tradeoffs), **Very High** (cross-cutting architecture, wide blast radius) |

---

## Severity philosophy

PHPantom assigns diagnostic severity based on runtime consequences:

| Severity        | Criteria                                                                                                                                                                                                                                                                                                                                                                                     | Examples                                                                                                                                                                                                                                                                      |
| --------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Error**       | Would crash at runtime. The code is definitively wrong.                                                                                                                                                                                                                                                                                                                                      | Member access on a scalar type (`$int->foo()`). Calling a function that doesn't exist (`doesntExist()`).                                                                                                                                                                      |
| **Warning**     | Likely wrong but could work for reasons we can't verify statically. The types are poor but the code might be correct at runtime.                                                                                                                                                                                                                                                             | Accessing a member that neither the class nor any of its subclasses declares (`$user->grantAccess()` where no class in `User`'s hierarchy has the method, though a subclass's `__call` might answer it). Unknown class in a type position (`Class 'Foo' not found`). Subject type resolved to an unknown class so members can't be verified. |
| **Hint**        | The codebase lacks type information. Off by default or very subtle. Poorly typed PHP is so common that showing these by default would be noise for most users. Anyone who does care about type safety is likely running PHPStan already. Unless our engine becomes very strong, these diagnostics either expose our own inference gaps or bother users who never opted into static analysis. | `mixed` subject member access (opt-in via `unresolved-member-access`). A member only a subclass declares (opt-in via `subtype-members`). Deprecated symbol usage (rendered as strikethrough).                                                                                                                                                   |
| **Information** | Advisory. Something the developer might want to know.                                                                                                                                                                                                                                                                                                                                        | Unused `use` import (rendered as dimmed). Unresolved type in a PHPDoc tag.                                                                                                                                                                                                    |

---

## D5. External tool diagnostic suppression actions

**Impact: Low · Complexity: Low (per tool, after proxy exists)**

PHPantom's own inline suppression (`// @phpantom-ignore code`) has
shipped. PHPStan suppression is also implemented ("Ignore PHPStan
error" / "Remove unnecessary @phpstan-ignore"). The PHPCS proxy itself
has also shipped (`src/diagnostics/external/phpcs.rs`, `[phpcs]` config
section), but nothing wires up a suppression action for it yet. What
remains is wiring up suppression actions for additional external tool
proxies:

- PHPCS: `// phpcs:ignore [Sniff.Name]` or `// phpcs:disable` /
  `// phpcs:enable` blocks. The proxy exists; only the suppression
  action is missing.
- PHPMD (3.0): `#[SuppressWarnings(RuleName::class)]` as a PHP
  attribute on the enclosing class or method, importing
  `PHPMD\Attribute\SuppressWarnings` and the rule class. The proxy
  (`src/phpmd.rs`, `[phpmd]` config section) carries the rule name as
  the diagnostic code; only the suppression action is missing. The
  rule's class is not in the report, so the action has to map the rule
  name to its `PHPMD\Rule\…` class.

---

## D16. `unreachable_match_arm` ignores literal subject types

**Impact: Low-Medium · Complexity: Medium**

`scalar_type_label` in `src/diagnostics/match_type_errors.rs` answers
`None` for a literal type (`'exception'`, `42`), so a subject the
resolver typed as one exact value never reaches the arm check and no
arm is ever reported unreachable. The comment there explains why: a
literal was as often what survived after resolution lost an
alternative it could not type as it was a genuine one-value subject,
and taking the claim without that evidence produced false positives.

The resolver no longer loses those alternatives. An unresolvable
branch now widens the union it belongs to instead of dropping out of
it, so a literal that reaches this diagnostic is a claim the resolver
stands behind.

**Fix:** Give `TypeKind::Literal` its scalar kind in
`scalar_type_label` and check the resulting arms. Cover the case the
old comment was guarding against with a test: a subject whose other
branch cannot be typed must still produce no diagnostic, because it
now resolves to `mixed` rather than to the surviving literal.



---

## D19. `inaccessible_member` cannot tell a property read from a write

**Impact: Medium · Complexity: Medium**

PHP dispatches an unreachable property to a different magic method
depending on what is being done to it: `__get` for a read, `__set` for a
write, `__isset` for `isset()`, and `__unset` for `unset()`. The span the
visibility check runs on records only that a property was accessed, so
the check cannot pick the handler that actually applies and treats the
presence of any of the four as reason enough to stand down.

The result is a missed report rather than a wrong one. A class that
declares `__set` but no `__get` silences a read it would in fact fatal
on, and the same holds for every other mismatched pairing.

PHP 8.4's asymmetric visibility needs the same distinction. A
`public private(set)` or `public protected(set)` property, plain or
promoted (and static, since PHP 8.5), can be read from anywhere but
written only from inside its scope. `PropertyInfo` records a single
visibility (`extract_visibility` in `parser/params.rs` keeps the first
modifier it finds), so a write from outside goes unreported, and
completion offers the property in write positions too. Hover drops the
set-visibility as well, showing `public PostTitle $title` for a
`public private(set)` property.

**Fix:** Carry the operation on the `MemberAccess` span — read, write,
`isset`, `unset` — the way `readonly_writes.rs` recovers write targets
from the AST, and require the handler that matches it. The same
information would let the readonly check drop its own separate walk.
Record a property's set-visibility as an optional `set_visibility` on
`PropertyInfo` and check writes against it.

---

## D20. `Foo::$bar` and `Foo::bar` are the same span

**Impact: Low · Complexity: Medium**

Symbol extraction strips the `$` from a static property access
(`member_access.rs`) and records only a name plus `is_static`, so a
static property and a class constant of the same name are
indistinguishable downstream. Every consumer has to guess a precedence;
the visibility check tries the constant first.

Two classes of mistake follow, both needing a class that declares a
constant and a static property under one name:

```php
class Collision {
    private const token = 'constant';
    public static string $token = 'property';
}

echo Collision::$token;   // reported as a private constant
```

and the reverse pairing, where a genuinely unreachable static property
is passed off as a public constant and nothing is reported.

**Fix:** Record the member kind the syntax actually names — instance
property, static property, constant, or method — rather than a name and
a static flag.

---

## D22. Member provenance is recomputed instead of recorded

**Impact: Medium · Complexity: Medium-High**

The inheritance merge knows which class each member it folds in came
from — `merge_traits_into()` is handed the host FQN — and drops that on
the floor. `MethodInfo`, `PropertyInfo`, and `ConstantInfo` have no field
for it, so the assembled class says what a class *has* and never who
declared it.

Every check that needs the declaring class therefore recomputes it by
walking the raw hierarchy, and every such walk is a partial
reimplementation of the merge's own rules. `inaccessible_member` has
one, and it is already known to be incomplete: it does not apply
`trait_aliases`, so a member a `use` clause renamed is untraceable and
the access goes unreported.

```php
trait Opens { public function open(): void {} }

class Vault { use Opens { open as private hidden; } }

class Intruder {
    public function probe(Vault $vault): void
    {
        $vault->hidden();   // fatal at runtime, reported by nothing
    }
}
```

The access has to be written inside a class to show the gap. From
outside every class the check reports anyway, because no scope can reach
a non-public member whoever declared it, and it falls back to naming the
receiver when the declaration cannot be traced.

**Fix:** Record the declaring class during the merge and let the checks
read it, rather than each one re-deriving the merge's rules. The cost is
a field on every member across the whole index, so it wants measuring
against the memory the index already uses before it is committed to.

---

## D23. A rebound closure's scope is added to the lexical one rather than replacing it

**Impact: Low-Medium · Complexity: Medium**

A closure can run with a different class as its scope than the one it is
written in — Laravel's `Macroable`, anything through `Closure::bind`, and
anything a `@param-closure-this` tag describes. The resolver already
works this out. The visibility check does not read it; it infers from the
subject text that `$this`, `self`, or `static` names a binding and adds
the receiver as an *additional* scope, keeping the enclosing class as
well.

Adding rather than replacing is safe in the direction that matters — it
cannot invent a report — but it hides one:

```php
class Owner {
    private function hidden(): void {}

    public function boot(Owner $o): void
    {
        Target::macro('x', function () use ($o): void {
            $o->hidden();        // fatal: the closure's scope is Target
        });
    }
}

class Target extends Owner {
    /** @param-closure-this static $macro */
    public static function macro(string $name, callable $macro): void {}
}
```

The closure is written inside `Owner`, so the enclosing class permits the
call, while at runtime the scope is `Target` and a parent's private
member is out of reach. (`self::hidden()` in the same closure is already
reported, because `self` itself resolves to the bound class.)

**Fix:** Take the bound class from the resolver, which already computes
it, and let it replace the enclosing class rather than joining it.
Inferring a binding from the spelling of the subject is guessing at
something the type engine has already decided.

## D28. "Remove unreachable code" is wired to PHPStan only

**Impact: Low-Medium · Complexity: Medium**

The action reads `phpstan_tool.last_diags` and nothing else
(`code_actions/phpstan/remove_unreachable.rs`), so the native
`unreachable_code` diagnostic never offers it. Adding the code to the
trigger is not enough on its own: the resolve step deletes from the
diagnostic's line to the next closing brace rather than using the
diagnostic's own range, which

- has nothing to delete for a dead run at the top level of a file, where
  no closing brace follows;
- ignores the reported span, so it would remove more than was dimmed;
- can swallow a hoisted declaration or a `goto` label sitting inside the
  run, both of which the diagnostic deliberately leaves reachable.

**Fix:** Take the range from the diagnostic and carry it through to the
resolve payload, and let the action accept a native diagnostic rather
than only a proxied one. Moving the file out of `phpstan/` is the
smallest part of it.

## D29. `namespace` and `declare` bodies break the reachability flow

**Impact: Low · Complexity: Low-Medium**

`unreachable_code` treats a braced `namespace` and a `declare` body as
fresh statement lists rather than as the transparent wrappers they are,
so reachability neither flows into them nor out of them:

```php
<?php
namespace First {
    return;          // ends the whole file
}

namespace Second {
    echo 'never';    // not reported
}
```

and, inside a function:

```php
return;

declare(ticks=1) {
    echo 'never';    // not reported
}
```

Neither wrapper is itself a runtime statement, so neither should be
dimmed, but the state on either side of it has to carry through.

**Fix:** Thread the reachable/unreachable state through both wrappers
instead of restarting the scan inside them.

---

## D30. Getting a private Symfony service from the container is not reported

**Impact: Low-Medium · Complexity: Medium**

```php
$container->get('app.mailer'); // throws: the service is private
```

Services are private by default since Symfony 3.4: a service is public only
when its declaration says `public: true` (or `->public()`, or
`public="true"` in XML), directly or through `_defaults`, or when an alias
to it is public. Getting a private one from the container throws at
runtime. PHPStan's Symfony extension reports it from the compiled
container; the service declarations PHPantom already reads say the same
for the project's own services. Only judge a service the project declares,
leave the test container (which exposes private services) alone, and treat
a service locator or a `ServiceSubscriberInterface` subscriber's own
`get()` as reading its locator rather than the container.

**Where to look:** `src/symfony/resources.rs` (the declarations),
`src/diagnostics/laravel_string_keys.rs` (where unknown service IDs are
judged), and PHPStan's Symfony extension (`ContainerInterfacePrivateServiceRule`).
The extension's fixture, `tests/fixtures/phpstan_symfony/private_service_in_test.fixture`,
guards the test container.

---

## D31. Doctrine mappings that disagree with the entity are not reported

**Impact: Low-Medium · Complexity: Medium-High**

```php
#[ORM\Column(type: 'string', nullable: true)]
private string $name; // the column can be null, the property cannot
```

PHPStan's Doctrine extension checks an entity's mapping against its PHP:

- a column's type and nullability against the property's type, both ways
  (what the database hands the property, and what the property writes);
- a relation against the property's type (a to-one is the target entity,
  a to-many a `Collection` of it);
- a `final` entity or constructor, which Doctrine cannot proxy unless
  native lazy objects are enabled;
- a mapping Doctrine itself rejects, such as an entity without an
  identifier;
- a Doctrine proxy class named directly.

The column types map to PHP types through a table of Doctrine's built-in
types, which custom types have to extend. Read the mapping from attributes
and from XML, the same mapping the entity and repository CodeLens reads.

**Where to look:** `src/framework.rs` (the Doctrine mapping index), and
PHPStan's Doctrine extension (`Rules/Doctrine/ORM/`, `Type/Doctrine/Descriptors/`).
The extension's fixtures are the `entity_*.fixture` fixtures in
`tests/fixtures/phpstan_doctrine/`, on the entities under
`tests/phpstan_doctrine/rules/Doctrine/ORM/`, whose custom column types
`entity-manager.php` registers.

---

## D40. A Doctrine entity mapped in XML or YAML is not checked for uninitialized properties

**Impact: Low · Complexity: Medium**

`uninitialized_property` reads a Doctrine entity's mapping attributes to
tell the fields Doctrine generates (an identifier, a version field) from
the ones the class has to initialize. An entity mapped in XML or YAML
carries none, so the check skips the entities the Doctrine mapping index
pairs with a repository, and still reports the generated identifier of
one mapped without a repository class. Reading each mapped entity's
generated fields into the index would let the check treat both kinds the
same.

**Where to look:** `src/framework.rs` (the Doctrine mapping index, which
D31 also needs) and `src/diagnostics/uninitialized_properties.rs`.

---

## D50. `unused-parameters` skips methods a subclass can override

**Impact: Low · Complexity: Medium-High**

The opt-in `unused_parameter` diagnostic only judges a public or protected
method when nothing can override it: a final method, or one in a final
class, an enum, or an anonymous class. A method in an open class is part
of a contract, and an override may read the parameter its base ignores
(a no-op hook such as `protected function boot($app) {}` is the common
case), so flagging it from the method alone would be wrong.

Psalm's `PossiblyUnusedParam` settles this with the whole program: a
parameter is unused only when no override of the method reads it either.
Doing that here needs the subclasses of the class, which
`Backend::all_subtypes()` lists the same way however far indexing got,
as the unknown-member check uses it for members only a subclass declares.

**Where to look:** `src/diagnostics/unused_parameters.rs` (`can_be_overridden`)
and `src/subtype_index.rs` (`all_subtypes`).

---

## D52. `incompatible_override` only checks a `static` return type

**Impact: Medium · Complexity: Medium-High**

`incompatible_override` reports an override that does not return
`static` where the parent method does, and nothing else. PHP refuses
every override whose signature the parent's callers could not use: a
return type that is not a subtype of the parent's, a parameter type
narrower than the parent's, a parameter the parent has that the
override drops, a new required parameter, a narrower visibility, a
`static` method overriding an instance one or the reverse, and an
override of a `final` method. All of these are fatal when the class is
loaded, so all belong under this identifier, which was kept broad so the
check can grow into them without a rename.

Comparing types needs the subtype check `type_mismatch_*` already uses,
with the parent's templates substituted the way inheritance merging does,
and native types only: a docblock that disagrees with the parent is not
an error PHP raises.

Typed properties belong here too. A redeclared property must keep its
parent's native type exactly, since properties are invariant, and PHP
refuses the class otherwise ("Type of Child::$p must be ?Countable (as
in class Base)"). Nothing reports it today:

```php
class Base { public ?\Countable $p = null; }
final class Child extends Base { public ?\Iterator $p = null; } // fatal at load
```

**Where to look:** `src/diagnostics/incompatible_override.rs` and the
subtype check behind `src/diagnostics/type_errors/`.

## D53. `docblock_missing_null` skips a tag that refines a nullable hint

**Impact: Low · Complexity: Low**

`docblock_missing_null` only fires when the tag repeats the hint word for
word without its `null` (`@param string $name` on `?string $name`). A tag
that refines the type and also leaves out the `null` gets nothing:

```php
/** @param list<int> $items */
function takesItems(?array $items): void {}
```

The php-typing-conformance suite expects a report here
(`phpdoc_advanced_param_typehint_array_nullable_mismatch`, a `style`
test), next to the plain `string`/`?string` case that already passes.
The reader of `list<int>` has to look at the signature to learn that
`null` is accepted, which is the same problem the exact-copy case flags.

The reason the check stops at exact copies is that refining tags are
common, and PHPStan and Psalm read them as `list<int>|null` without
complaint, so flagging every `@param non-empty-string` on a `?string`
could be noisy. Decide where the line goes. One option is to flag any
plain `@param`/`@return` that leaves out a `null` its hint spells,
since the "Update docblock" fix (`|null`) is the same in both cases
and the diagnostic is only a `Hint`. Another is to stop at container
refinements (`list<int>` and `array<…>` on `?array`).

**Where to look:** `omits_only_null_of` and its caller in
`src/diagnostics/docblock_native_mismatch.rs`. The module comment there
explains the current rule and will need updating.

---

## D55. Implicitly nullable parameters are not reported

**Impact: Medium · Complexity: Low**

```php
function legacy(array $values = null): void {}   // deprecated since PHP 8.4
```

PHP 8.4 deprecates a typed parameter that is only nullable through its
`null` default. The "Make parameter explicitly nullable" quick fix exists,
but PHPantom reports nothing itself, so the fix is only found by placing
the cursor on the parameter or through a PHPStan report. phpy, Qodana and
Intelephense all flag it.

Report it as a `Hint` when the project's PHP version is 8.4 or later, on
functions, methods, closures and arrow functions, and attach the existing
fix. A type that already admits `null` (`?T`, `T|null`, `mixed`) and an
untyped parameter are fine. A promoted parameter is not deprecated but
refused by PHP, which belongs to D56. Do not repeat a PHPStan
`parameter.implicitlyNullable` report on the same parameter
(`phpstan_equivalents.rs`).

**Where to look:** `src/code_actions/explicit_nullable.rs` already decides
which parameters qualify. Share that check rather than writing a second
one. The php-typing-conformance test is
`historical_implicit_nullable_parameter`.

---

## D56. A default value of the wrong type is not reported

**Impact: Medium · Complexity: Medium**

```php
final class Config
{
    public int $limit = 'ten';        // fatal
    public const int MAX = 'ten';     // fatal
    public function __construct(public string $name = null) {}   // fatal
}
function wait(int $seconds = 'ten'): void {}   // fatal
```

PHP refuses each of these, and nothing reports them. Only assignments are
checked against a property's type, not the declaration's own default, and
the defaults of parameters and the values of typed constants are not
checked at all.

Check the default against the native type with the comparison
`type_mismatch_*` already uses. PHP allows an `int` default on a `float`
and no other conversion, whatever `strict_types` says. A `null` default on
a plain parameter makes it nullable, so it is D55's, not a mismatch. A
docblock type the default does not satisfy is not an error PHP raises.

PHP 8.6 also allows a default on a `readonly` property. It counts as the
initialization, so assigning the property again, even in the constructor,
is an error that `readonly_writes.rs` should report.

**Where to look:** `src/diagnostics/property_type_errors.rs` and
`src/diagnostics/readonly_writes.rs`. The php-typing-conformance test
`properties_readonly_default_value` covers the property default and the
readonly rule.

---

## D57. A value written to an `ArrayAccess` object by key is not checked

**Impact: Low-Medium · Complexity: Low-Medium**

```php
/** @param \WeakMap<\stdClass, int> $map */
function f(\WeakMap $map, \stdClass $key): void
{
    $map->offsetSet($key, 'x');   // reported: expects int, got 'x'
    $map[$key] = 'x';             // nothing
}
```

`$map[$key] = $value` calls `offsetSet($key, $value)`, so both arguments
should be checked against that method's parameters with the object's
template arguments substituted, as the explicit call is. `$map[] = $value`
passes `null` as the key. A reference assignment (`$map[$key] = &$value`)
on a `WeakMap` stores the value too and should be checked the same way.
Plain arrays are not affected.

**Where to look:** `src/diagnostics/type_errors/arguments.rs` for the
check on the explicit call. The php-typing-conformance test is
`objects_weakmap_reference_assignment`.

---

## D58. A member access on a nullable receiver is not reported

**Impact: Medium · Complexity: Medium**

```php
function f(?User $user): void
{
    $user->rename('x');          // nothing, fatal when $user is null
    takesString($user->name);    // nothing, `null` when $user is null
}
```

`scalar_member_access` reports a receiver that is certainly `null`, but one
that only may be is passed over, and `$user->name` is typed `string` as if
the receiver were always set. Report both behind an opt-in setting, as
`possibly-empty-mismatches` does for values that only fail on `null`, since
loosely annotated code has many of these. Whether the read itself should be
typed `string|null` needs deciding first: PHPStan reports the receiver and
keeps `string`.

This relies on narrowing the receiver correctly, so T104 removes false
reports here. The php-typing-conformance test is
`objects_nullsafe_narrowing`, whose guarded read must stay silent.

---

## D59. A `@var` property type that differs from the parent's is not reported

**Impact: Low · Complexity: Low-Medium**

```php
class Base { /** @var ChildInterface|null */ public $item = null; }
class Child extends Base { /** @var ParentInterface|null */ public $item = null; }
```

Properties are invariant: a wider type lets a read through the parent give
a value the parent never promised, a narrower one lets a write through the
parent store a value the child does not expect. PHP enforces this for
native types (D52). For an untyped property only the docblock says it, so
nothing fails at load and this must be a separate, milder report than
`incompatible_override`.

Narrowing a property's `@var` in a subclass is common in framework code, so
measure it on the sample projects before choosing the severity and whether
it is on by default. Psalm reports it as `NonInvariantDocblockPropertyType`.

The php-typing-conformance test is `properties_docblock_type_invariance`.

---

## D60. `#[\Override]` is not checked on constants and enum cases

**Impact: Low-Medium · Complexity: Low**

```php
interface HasCode { public const string CODE = 'base'; }

class Child implements HasCode
{
    #[\Override]
    public const string OTHER = 'x';   // fatal in PHP 8.6, nothing reported
}
```

PHP 8.6 allows the attribute on class constants and enum cases, and refuses
the class when no parent or interface declares a constant of that name.
`invalid_override_attribute` checks methods and properties only. Extend it
to both, gated on PHP 8.6, with private parent constants and a trait's own
constants treated as the other members are.

**Where to look:** `Target` and `MemberKind` in
`src/diagnostics/override_attribute.rs`. The php-typing-conformance test is
`constants_override_attribute`.

---

## D61. A constant value that contradicts its `@var` is not reported

**Impact: Low-Medium · Complexity: Low-Medium**

```php
/** @var positive-int */
public const RETRIES = 0;   // nothing
```

Compare a constant's value with its `@var`, for class constants and
global ones, and warn when it cannot satisfy it. A value of unknown type,
and a constant with no `@var`, are left alone. The check D56 adds for a
constant's native type reads the same value, so the two should share it.

The php-typing-conformance test is `phpdoc_basics_constant_var`.

---

## D62. An inline `@var` that the assigned value contradicts is not reported

**Impact: Low-Medium · Complexity: Low-Medium**

```php
/** @var int $count */
$count = 'not-an-int';   // nothing
```

An inline `@var` is trusted, which is right when it refines what the value
is known to be. When the two have no value in common, the tag is wrong and
every later read of the variable is too. Warn only in that case, and stay
silent when the value is `mixed` or unknown, when either type contains the
other, or when they may overlap (two interfaces, a non-final class and an
interface). Intelephense reports this by default.

The php-typing-conformance test is `phpdoc_basics_local_var_contract`.

---

## D63. A type check that can never pass is not reported

**Impact: Low-Medium · Complexity: Medium-High**

```php
function f(Foo|Bar $x, int|string $y): void   // both classes final
{
    switch (get_class($x)) {
        case Foo::class:
            $x instanceof Bar;   // always false
    }
    switch (gettype($y)) {
        case 'integer':
            is_string($y);       // always false
    }
}
```

The branches narrow correctly (`$x` is `Foo`, `$y` is `int`), but nothing
reports a check the narrowed type rules out. Report `instanceof` and the
`is_*()` functions when the type before the check cannot satisfy it.

Only count what PHP guarantees. A type that comes from a docblock can be
wrong, and checking it at runtime is deliberate, so it must not trigger the
report. Neither must a check inside a trait, where the answer depends on
the class using it, or one in a loop before its types have settled.

The php-typing-conformance test is
`assertions_switch_get_class_gettype_narrowing`.

---

## D45. A promoted parameter's own `@deprecated` does not deprecate the property

**Impact: Low · Complexity: Low**

```php
class Field
{
    public function __construct(
        /** @deprecated Use `$name` instead. */ public string $old = '',
    ) {}
}

echo $field->old;                  // nothing reported
new Field(old: 'x');               // …nor the label
```

A property a constructor parameter promotes carries no deprecation at all:
the parser writes `deprecation_message: None` for it, so no use of one is
ever reported whichever spelling it is written in. PHP itself cannot help
(`#[\Deprecated]` does not target a parameter), so the docblock the parameter
carries is the only place an author can say it. Note that the engine already
reads that same docblock for the property's type.

Once the property carries the message, the deprecated-usage pass also needs
an arm for a named-argument label, reporting one whose
`named_argument_location` promotes a deprecated property.

**Where to look:** `src/parser/classes/methods.rs`
(`push_promoted_properties`), `src/diagnostics/deprecated.rs`.
