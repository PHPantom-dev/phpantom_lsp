<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/phpdoc-outside-native/cart.php. See README.md.

declare(strict_types=1);

namespace App;

/**
 * @template TKey of array-key
 * @template TValue
 * @implements \IteratorAggregate<TKey, TValue>
 */
final class Bag implements \IteratorAggregate
{
    /** @return \ArrayIterator<TKey, TValue> */
    public function getIterator(): \ArrayIterator
    {
        return new \ArrayIterator([]);
    }
}

class Amounts
{
    public function count(): int
    {
        return 0;
    }
}

final class LineAmounts extends Amounts
{
}

final class TaxBreakdown
{
    public Amounts $amounts;

    public function __construct()
    {
        $this->amounts = new Amounts();
    }
}

final class Cart
{
    /** @var null|Bag<int, TaxBreakdown> */
    public ?TaxBreakdown $taxBreakdown = null;

    /** @var null|Bag<TaxBreakdown> */
    public ?TaxBreakdown $oneArgument = null;

    /** @var Bag<int, string> */
    public ?Bag $bag = null;

    /** @var LineAmounts */
    public ?Amounts $amounts = null;

    /** @var list<int> */
    public ?array $ids = null;
}

function resetBreakdown(Cart $cart): int
{
    assertType('App\\TaxBreakdown|null', $cart->taxBreakdown);
    $cart->taxBreakdown = new TaxBreakdown();
    assertType('App\\TaxBreakdown', $cart->taxBreakdown);

    return $cart->taxBreakdown->amounts->count();
}

function documented(Cart $cart): void
{
    assertType('App\\TaxBreakdown|null', $cart->oneArgument);
    assertType('App\\Bag<int, string>|null', $cart->bag);
    assertType('App\\LineAmounts|null', $cart->amounts);
    assertType('list<int>|null', $cart->ids);
}
