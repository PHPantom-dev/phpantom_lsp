<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/aggregate-iterators/iterate.php. See README.md.

namespace App;

use DatePeriod;
use DateTimeImmutable;
use Generator;

/** CarbonPeriod's shape: a DatePeriod whose getIterator() is a Generator without PHPDoc. */
final class Period extends DatePeriod
{
    public function getIterator(): Generator
    {
        yield 0 => new DateTimeImmutable();
    }
}

final class Dates extends DatePeriod
{
    /** @return Generator<int, DateTimeImmutable> */
    public function getIterator(): Generator
    {
        yield 1 => new DateTimeImmutable();
    }
}

final class Inherited extends DatePeriod
{
}

function iterate(Period $period, Dates $dates, Inherited $inherited, DatePeriod $native): void
{
    foreach ($period as $key => $date) {
        assertType('mixed', $key); // SKIP: foreach reads the parent's iterator type, not the one the override returns
        assertType('mixed', $date); // SKIP: foreach reads the parent's iterator type, not the one the override returns
        $date->clone()->startOfMonth();
    }
    foreach ($dates as $key => $date) {
        assertType('int', $key);
        assertType('DateTimeImmutable', $date); // SKIP: foreach reads the parent's iterator type, not the one the override returns
    }
    foreach ($inherited as $date) {
        assertType('DateTimeInterface', $date);
    }
    foreach ($native as $date) {
        assertType('DateTimeInterface', $date);
    }
}
