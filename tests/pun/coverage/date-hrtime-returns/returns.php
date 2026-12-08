<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/coverage/date-hrtime-returns/returns.php. See README.md.

declare(strict_types=1);

namespace DateHrtimeReturns;


function firstDayOfNextYear(int $timestamp): string
{
    return (date('Y', $timestamp) + 1) . '-01-01';
}

final class Timer
{
    private int $startedAt = 0;

    public function start(): void
    {
        $this->startedAt = hrtime(true);
    }

    public function elapsed(): int
    {
        return hrtime(true) - $this->startedAt;
    }
}

function types(int $timestamp, string $format, bool $asNumber): void
{
    assertType('numeric-string', date('Y', $timestamp));
    assertType('\'1\'|\'10\'|\'11\'|\'12\'|\'2\'|\'3\'|\'4\'|\'5\'|\'6\'|\'7\'|\'8\'|\'9\'', date('n'));
    assertType('non-falsy-string', date('Y-m-d'));
    assertType('\'000000\'', date('u'));
    assertType('\'000\'', date('v'));
    assertType('non-falsy-string', date('D, d M Y'));
    assertType('string', date($format));
    assertType('non-falsy-string&numeric-string', date_format(new \DateTime(), 'u'));
    assertType('(float|int<1, max>)', hrtime(true));
    assertType('array{int<1, max>, int<0, 999999999>}', hrtime());
    assertType('array{int<1, max>, int<0, 999999999>}', hrtime(false));
    assertType('array{int<1, max>, int<0, 999999999>}|float|int<1, max>', hrtime($asNumber));
}

/** @return array{int, int} */
function pair(): array
{
    // hrtime() without true is never a number
    return hrtime();
}
