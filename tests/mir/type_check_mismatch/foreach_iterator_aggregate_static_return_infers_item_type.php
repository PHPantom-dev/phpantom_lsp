<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/foreach_iterator_aggregate_static_return_infers_item_type.phpt. See README.md.
//
// `getIterator(): static { return $this; }` — a common self-iterating
// IteratorAggregate+Iterator class — resolves the loop's item type through
// the class's own Iterator implementation instead of leaking `mixed` because
// `static` is a `TStaticObject`, not a `TNamedObject`, atom.

namespace MirForeachIteratorAggregateStaticReturnInfersItemType;

use function PHPStan\Testing\assertType;
use Iterator;
use IteratorAggregate;

/** @template T */
class Bag implements IteratorAggregate, Iterator {
    /** @var list<T> */
    private array $items = [];
    private int $pos = 0;

    /** @param T $item */
    public function add($item): void {
        $this->items[] = $item;
    }

    public function getIterator(): static {
        return $this;
    }

    /** @return T */
    public function current(): mixed { return $this->items[$this->pos]; }
    public function key(): int { return $this->pos; }
    public function next(): void { $this->pos++; }
    public function rewind(): void { $this->pos = 0; }
    public function valid(): bool { return isset($this->items[$this->pos]); }
}

class Animal {}

/** @extends Bag<Animal> */
class AnimalBag extends Bag {}

function sumAnimals(AnimalBag $bag): void {
    foreach ($bag as $x) {
        assertType('Animal', $x);
        $_ = 1;
    }
}
