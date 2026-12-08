<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/phpdoc-iterable-unions/orders.php. See README.md.

declare(strict_types=1);

namespace App;

final class Order
{
    public string $id = '';
}

final class Item {}

final class Orders
{
    /** @return \Generator|Order[] */
    public function each(): \Generator
    {
        yield new Order;
    }
}

final class Report
{
    /** @return list<string> */
    public function ids(Orders $orders): array
    {
        $ids = [];

        foreach ($orders->each() as $order) {
            $ids[] = $order->id;
        }

        return $ids;
    }
}

/**
 * @param \Generator|Order[] $generator
 * @param Order|Item[] $plain
 * @param \Generator<int, Item>|Order[] $generic
 * @param array|Order[] $array
 * @param iterable|Order[] $iterable
 * @param \Traversable|Order[] $traversable
 * @param \Generator|Order[]|Item[] $two
 * @param \Generator|int[] $ints
 * @param \Generator<int, Item> $items
 */
function types($generator, $plain, $generic, $array, $iterable, $traversable, $two, $ints, $items, bool $keep): void
{
    assertType('Generator&iterable<App\\Order>', $generator);
    assertType('App\\Order|array<App\\Item>', $plain);
    assertType('array<App\\Order>|Generator<int, App\\Item, mixed, mixed>', $generic);
    assertType('array<App\\Order>', $array); // SKIP: `array|Order[]` is not merged into `array<Order>`
    assertType('iterable<App\\Order>', $iterable);
    assertType('iterable<App\\Order>&Traversable', $traversable);
    assertType('Generator&iterable<App\\Item|App\\Order>', $two);
    assertType('Generator&iterable<int>', $ints);
    assertType('list<App\\Order>', iterator_to_array($generator, false)); // SKIP: iterator_to_array() loses the value type of a `Generator|Order[]` parameter
    assertType('array<App\\Order>', iterator_to_array($generator)); // SKIP: iterator_to_array() loses the value type of a `Generator|Order[]` parameter
    assertType('list<App\\Order>', iterator_to_array($traversable, false)); // SKIP: iterator_to_array() loses the value type of a `Generator|Order[]` parameter
    assertType('array<int, App\\Item>', iterator_to_array($items));
    assertType('array<int, App\\Item>', iterator_to_array($items, $keep));
}
