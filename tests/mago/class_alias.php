<?php
// Ported from Mago (MIT OR Apache-2.0)
// crates/analyzer/tests/cases/issue_2323.php. Each argument Mago checks
// against a parameter type became an assertType(). See README.md.
namespace MagoClassAlias;

use function PHPStan\Testing\assertType;

class Real
{
    public const int VALUE = 42;

    public static int $count = 0;

    public function __construct(public int $number = self::VALUE) {}

    public static function create(): self
    {
        return new self();
    }

    public function value(): int
    {
        return self::VALUE;
    }
}

class_alias(Real::class, Alias::class);
class_alias(Alias::class, ChainedAlias::class);

class StringReal {}

class_alias('MagoClassAlias\StringReal', 'MagoClassAlias\StringAlias');

class NamespaceReal {}

class_alias(NamespaceReal::class, __NAMESPACE__ . '\NamespaceAlias');

class NamedReal {}

class_alias(alias: NamedAlias::class, class: NamedReal::class);

class AutoloadReal {}

\CLASS_ALIAS(AutoloadReal::class, AutoloadAlias::class, false);

trait Behavior
{
    public function behave(): int
    {
        return 42;
    }
}

class_alias(Behavior::class, BehaviorAlias::class);

final class UsesBehavior
{
    use BehaviorAlias;
}

enum State
{
    case Ready;
}

class_alias(State::class, StateAlias::class);

class ParentClass
{
    public function fromParent(): int
    {
        return 1;
    }
}

class_alias(ParentClass::class, ParentAlias::class);

final class ChildClass extends ParentAlias {}

/** @template T */
class Box
{
    /** @param T $value */
    public function __construct(public mixed $value) {}

    /** @return T */
    public function get(): mixed
    {
        return $this->value;
    }
}

class_alias(Box::class, BoxAlias::class);

/** @param BoxAlias<int> $box */
function generic_alias(BoxAlias $box): void
{
    assertType('int', $box->get()); // SKIP C7: `class_alias()` is not read
    assertType('int', (new BoxAlias(42))->get()); // SKIP C7: `class_alias()` is not read
}

function narrow_alias(object $value): void
{
    if ($value instanceof Alias) {
        assertType('int', $value->value()); // SKIP C7: `class_alias()` is not read
    }
}

function aliases(): void
{
    $alias = new Alias();
    assertType('int', $alias->value()); // SKIP C7: `class_alias()` is not read
    assertType('int', $alias->number); // SKIP C7: `class_alias()` is not read
    assertType('42', Alias::VALUE); // SKIP C7: `class_alias()` is not read
    assertType('int', Alias::$count); // SKIP C7: `class_alias()` is not read
    assertType('MagoClassAlias\Real', Alias::create()); // SKIP C7: `class_alias()` is not read
    assertType('int', (new ChainedAlias())->value()); // SKIP C7: `class_alias()` is not read
    assertType('int', (new UsesBehavior())->behave()); // SKIP C7: `class_alias()` is not read
    assertType('MagoClassAlias\State', StateAlias::Ready); // SKIP C7: `class_alias()` is not read
    assertType('int', (new ChildClass())->fromParent()); // SKIP C7: `class_alias()` is not read
}
