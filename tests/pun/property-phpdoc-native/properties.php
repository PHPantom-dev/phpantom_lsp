<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/property-phpdoc-native/properties.php. See README.md.

declare(strict_types=1);

namespace App;

/** @template T */
class Coll
{
    public function count(): int
    {
        return 0;
    }
}

class TaxBreakdown
{
    /** @var Coll<int> */
    public Coll $amounts;

    public function __construct()
    {
        $this->amounts = new Coll();
    }
}

interface Shape {}

class Circle implements Shape {}

class Other {}

class Cart
{
    /** @var null|Coll<TaxBreakdown> */
    public ?TaxBreakdown $taxBreakdown = null;

    /** @var int */
    public string $scalar = '';

    /** @var mixed */
    public Circle $mixedDoc;

    /** @var iterable<int> */
    public array $iterableDoc = [];

    /** @var Circle */
    public Shape $subclass;

    /** @var Other|Circle */
    public Shape $partial;

    /** @var Other */
    public Shape|int $unionNative = 0;

    /** @var array<int, Other> */
    public array $array = [];

    /** @var Circle|null */
    public Shape $nullableDoc;

    /** @var Coll<int> */
    public static ?TaxBreakdown $shared = null;

    /** @var Circle */
    public static Shape $sharedSubclass;
}

function resetBreakdown(Cart $cart): void
{
    assertType('App\\TaxBreakdown|null', $cart->taxBreakdown);
    $cart->taxBreakdown = new TaxBreakdown();
    assertType('App\\TaxBreakdown', $cart->taxBreakdown);
    $cart->taxBreakdown->amounts->count();
}

function reads(Cart $cart): void
{
    assertType('string', $cart->scalar);
    assertType('App\\Circle', $cart->mixedDoc); // SKIP: a `@var` wider than the native property type replaces it
    assertType('array<int>', $cart->iterableDoc); // SKIP: a `@var` that is not an array replaces the native `array`; PHPStan says `array`
    assertType('App\\Circle', $cart->subclass);
    assertType('App\\Shape', $cart->partial);
    assertType('App\\Shape|int', $cart->unionNative);
    assertType('array<int, App\\Other>', $cart->array);
    assertType('App\\Circle', $cart->nullableDoc);
    assertType('App\\TaxBreakdown|null', Cart::$shared);
    assertType('App\\Circle', Cart::$sharedSubclass);
}

function writes(Cart $cart): void
{
    $cart->scalar = 'text';
    $cart->partial = new Circle();
    Cart::$shared = new TaxBreakdown();
    assertType('App\\TaxBreakdown', Cart::$shared);
    Cart::$shared->amounts->count();
}

/** @template T of object */
class Box
{
    /** @var T */
    public object $item;

    public string $plain = '';

    public $untyped;

    public function __construct(object $item)
    {
        $this->item = $item;
    }
}

/** @param Box<Circle> $box */
function others(Box $box): void
{
    assertType('App\\Circle', $box->item);
    assertType('string', $box->plain);
    assertType('mixed', $box->untyped);
}

class Coercions
{
    /** @var int */
    public float $float = 0.0;

    /** @var callable(int): string */
    public \Closure $closure;

    /** @var null */
    public string $onlyNull = '';

    public function __construct()
    {
        $this->closure = static fn (int $i): string => (string) $i;
    }
}

class Specific extends Circle {}

class Holder extends Circle
{
    /** @var Specific */
    public parent $value;

    /** @var Other */
    public parent $unrelated;

    public function __construct()
    {
        $this->value = new Specific();
        $this->unrelated = new Circle();
    }
}

/**
 * @template TInt of int
 * @template TShape of Shape
 */
class Bounds
{
    /** @var TInt */
    public string $string = '';

    /** @var TShape */
    public Shape $shape;

    /** @param TShape $shape */
    public function __construct(Shape $shape)
    {
        $this->shape = $shape;
    }
}

/**
 * @param Bounds<int, Circle> $bounds
 */
function decisions(Coercions $coercions, Holder $holder, Bounds $bounds): void
{
    assertType('float', $coercions->float);
    assertType('callable(int): string', $coercions->closure);
    assertType('string', ($coercions->closure)(1));
    assertType('string', $coercions->onlyNull);
    assertType('App\\Specific', $holder->value);
    assertType('App\\Circle', $holder->unrelated); // SKIP: a `@var` that contradicts the native property type replaces it
    assertType('string', $bounds->string);
    assertType('App\\Circle', $bounds->shape);
}

class Invokable
{
    public function __invoke(int $value): string
    {
        return (string) $value;
    }
}

trait HoldsSpecific
{
    /** @var Specific */
    public parent $traitValue;
}

class TraitHolder extends Circle
{
    use HoldsSpecific;

    /** @var Invokable */
    public \Closure $invokable;

    /** @var callable-string */
    public \Closure $callableString;

    /** @var callable-object */
    public \Closure $callableObject;

    /** @var array&callable */
    public \Closure $callableArray;
}

function callables(TraitHolder $holder): void
{
    assertType('App\\Specific', $holder->traitValue);
    assertType('Closure', $holder->invokable); // PHPStan says `App\Invokable`; only a `Closure` can be stored in the property
    assertType('Closure', $holder->callableString); // PHPStan says `callable-string`; only a `Closure` can be stored in the property
    assertType('bool', $holder->callableObject instanceof \Closure);
    assertType('Closure', $holder->callableArray); // SKIP: a `@var` that contradicts the native property type replaces it; PHPStan says `non-empty-list&callable(): mixed`
}

/** @template TInt of int */
class Edges
{
    /** @var never */
    public string $never;

    /** @var TInt */
    public float $float = 0.0;
}

/** @param Edges<int> $edges */
function edges(Edges $edges): void
{
    assertType('never', $edges->never);
    assertType('float', $edges->float);
}

class Numbers
{
    /** @var numeric */
    public float|string $numeric = 0.0;
}

function numbers(Numbers $numbers): void
{
    assertType('float|string', $numbers->numeric);
}

/**
 * @template TNullable of string|null
 * @template TInt of string|int
 */
class NullableBounds
{
    /** @var TNullable */
    public string $alone = '';

    /** @var TInt */
    public string $notNull = '';

    /** @var TNullable|null */
    public string $orNull = '';

    /** @var TNullable|int */
    public string|int $inUnion = '';

    /** @var TNullable|int|null */
    public string|int $withNull = '';
}

/** @param NullableBounds<'literal', 'literal'> $bounds */
function nullableBounds(NullableBounds $bounds): void
{
    assertType('\'literal\'', $bounds->alone); // SKIP: a template `@var` on a natively typed property keeps the native type
    assertType('string', $bounds->notNull);
    assertType('\'literal\'', $bounds->orNull); // SKIP: a template `@var` on a natively typed property keeps the native type
    assertType('int|string', $bounds->inUnion);
    assertType('\'literal\'|int', $bounds->withNull); // SKIP: a template `@var` on a natively typed property keeps the native type
}

/**
 * @template TOuter of string|null
 * @template TInner of TOuter
 * @template TNull of null
 */
class TemplateChains
{
    /** @var TInner */
    public string $nested = '';

    /** @var TNull */
    public string $onlyNull = '';
}

/** @param TemplateChains<'literal'|null, 'literal', null> $chains */
function templateChains(TemplateChains $chains): void
{
    assertType('\'literal\'', $chains->nested); // SKIP: a template `@var` on a natively typed property keeps the native type
    assertType('string', $chains->onlyNull);
}
