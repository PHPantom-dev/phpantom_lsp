<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/nullsafe-nullable-chains/chains.php. See README.md.

declare(strict_types=1);

namespace NullsafeNullableChains;

final class Box
{
    public int $n = 0;

    public function count(): int
    {
        return 1;
    }
}

final class Holder
{
    public ?Box $maybe = null;

    public Box $box;

    public function __construct()
    {
        $this->box = new Box();
    }
}

final class Reader
{
    public function chain(?Holder $h): void
    {
        assertType('int|null', $h?->maybe->n);
        assertType('int|null', $h?->maybe->count());
        assertType('int|null', $h?->box->n);
        assertType('int|null', $h?->box->count());
    }

    public function direct(Holder $h): void
    {
        assertType('int', $h->maybe->n);
        assertType('int', $h->maybe->count());
    }

    public function nullsafeOnBoth(?Holder $h): void
    {
        assertType('int|null', $h?->maybe?->n);
        assertType('int|null', $h?->maybe?->count());
    }
}
