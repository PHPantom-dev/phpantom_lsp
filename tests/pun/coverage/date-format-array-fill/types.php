<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/coverage/date-format-array-fill/types.php. See README.md.

namespace DateFormatArrayFill;


/**
 * @param int<-5, -1> $negative
 * @param int<0, 3> $range
 * @param positive-int $positive
 * @param non-empty-string $nonEmpty
 * @param 'Y'|'D' $either
 * @param T $template
 * @param U $negativeTemplate
 * @template T of int<1, 5>
 * @template U of int<-5, -1>
 */
function arrays(int $n, int $negative, int $range, int $positive, string $s, string $nonEmpty, string $either, int $template, int $negativeTemplate, mixed $m): void
{
    assertType('array{\'x\', \'x\', \'x\'}', array_fill(0, 3, 'x'));
    assertType('array{5: 1, 6: 1}', array_fill(5, 2, 1));
    assertType('array{-3: true, -2: true, -1: true}', array_fill(-3, 3, true)); // PHPStan says `array{-3: true, 0: true, 1: true}`; PHP 8 counts the keys up from a negative start
    assertType('array{9223372036854775807: \'a\'}', array_fill(PHP_INT_MAX, 1, 'a')); // PHPStan says `non-empty-array<int, 'a'>`; PHPantom is more precise here
    assertType('never', array_fill(PHP_INT_MAX, 2, 'a')); // PHPStan says `non-empty-array<int, 'a'>`; the second key would pass `PHP_INT_MAX`, which throws
    assertType('non-empty-list<\'x\'>', array_fill(0, 101, 'x'));
    assertType('list<\'x\'>', array_fill(0, $n, 'x'));
    assertType('non-empty-array<int, \'x\'>', array_fill(3, $positive, 'x'));
    assertType('array<int, \'x\'>', array_fill($n, $range, 'x'));
    assertType('non-empty-list<\'x\'>', array_fill(0, $template, 'x')); // PHPStan says `list<'x'>`; PHPantom is more precise here: the template's bound is at least 1
    assertType('*NEVER*', array_fill(0, $negative, 'x'));
    assertType('*NEVER*', array_fill(0, -1, 'x'));
    assertType('list<\'x\'>', array_fill(0, $s, 'x')); // PHPStan says `*NEVER*`; without strict types a numeric string is coerced to the count
    assertType('never', array_fill(0, $negativeTemplate, 'x')); // PHPStan says `list<'x'>`; every count the template allows is negative, which throws
    assertType('list<\'x\'>', array_fill(0, $m, 'x'));
    assertType('array', array_fill(0, 2));
}

function dates(\DateTime $d, \DateTimeImmutable $i, \DateTimeInterface $t, string $s, string $nonEmpty, string $either): void
{
    assertType('\'01\'|\'02\'|\'03\'|\'04\'|\'05\'|\'06\'|\'07\'|\'08\'|\'09\'|\'10\'|\'11\'|\'12\'|\'13\'|\'14\'|\'15\'|\'16\'|\'17\'|\'18\'|\'19\'|\'20\'|\'21\'|\'22\'|\'23\'|\'24\'|\'25\'|\'26\'|\'27\'|\'28\'|\'29\'|\'30\'|\'31\'', date_format($d, 'd'));
    assertType('\'1\'|\'10\'|\'11\'|\'12\'|\'13\'|\'14\'|\'15\'|\'16\'|\'17\'|\'18\'|\'19\'|\'2\'|\'20\'|\'21\'|\'22\'|\'23\'|\'24\'|\'25\'|\'26\'|\'27\'|\'28\'|\'29\'|\'3\'|\'30\'|\'31\'|\'4\'|\'5\'|\'6\'|\'7\'|\'8\'|\'9\'', date_format($d, 'j'));
    assertType('\'1\'|\'2\'|\'3\'|\'4\'|\'5\'|\'6\'|\'7\'', date_format($d, 'N'));
    assertType('\'0\'|\'1\'|\'2\'|\'3\'|\'4\'|\'5\'|\'6\'', date_format($d, 'w'));
    assertType('\'01\'|\'02\'|\'03\'|\'04\'|\'05\'|\'06\'|\'07\'|\'08\'|\'09\'|\'10\'|\'11\'|\'12\'', date_format($d, 'm'));
    assertType('\'1\'|\'10\'|\'11\'|\'12\'|\'2\'|\'3\'|\'4\'|\'5\'|\'6\'|\'7\'|\'8\'|\'9\'', date_format($d, 'n'));
    assertType('\'28\'|\'29\'|\'30\'|\'31\'', date_format($d, 't'));
    assertType('\'0\'|\'1\'', date_format($d, 'L'));
    assertType('\'1\'|\'10\'|\'11\'|\'12\'|\'2\'|\'3\'|\'4\'|\'5\'|\'6\'|\'7\'|\'8\'|\'9\'', date_format($d, 'g'));
    assertType('\'0\'|\'1\'|\'10\'|\'11\'|\'12\'|\'13\'|\'14\'|\'15\'|\'16\'|\'17\'|\'18\'|\'19\'|\'2\'|\'20\'|\'21\'|\'22\'|\'23\'|\'3\'|\'4\'|\'5\'|\'6\'|\'7\'|\'8\'|\'9\'', date_format($d, 'G'));
    assertType('\'01\'|\'02\'|\'03\'|\'04\'|\'05\'|\'06\'|\'07\'|\'08\'|\'09\'|\'10\'|\'11\'|\'12\'', date_format($d, 'h'));
    assertType('\'00\'|\'01\'|\'02\'|\'03\'|\'04\'|\'05\'|\'06\'|\'07\'|\'08\'|\'09\'|\'10\'|\'11\'|\'12\'|\'13\'|\'14\'|\'15\'|\'16\'|\'17\'|\'18\'|\'19\'|\'20\'|\'21\'|\'22\'|\'23\'', date_format($d, 'H'));
    assertType('\'0\'|\'1\'', date_format($d, 'I'));
    assertType('non-falsy-string&numeric-string', date_format($d, 'u'));
    assertType('non-falsy-string&numeric-string', date_format($d, 'v'));
    assertType('non-falsy-string', date_format($d, 'dDjlNSwzWFmMntLoXxYyaABgGhHisuveIOPpTZcrU'));
    assertType('numeric-string', date_format($d, 'Ymd'));
    assertType('non-falsy-string', date_format($d, 'zLGIZUoxXyBghHisuvWdmjnNwt'));
    assertType('\'Y-m\'', date_format($d, '\Y\-\m')); // PHPStan says `non-falsy-string`; PHPantom is more precise here
    assertType('\'Q\'', date_format($d, 'Q'));
    assertType('non-falsy-string', date_format($d, '\\'));
    assertType('\'\'', date_format($d, ''));
    assertType('string', date_format($d, $s));
    assertType('string', date_format($d, $nonEmpty));
    assertType('string', date_format($d, $either));
    assertType('string', date_format($d));
    assertType('numeric-string', $d->format('Y'));
    assertType('\'Fri\'|\'Mon\'|\'Sat\'|\'Sun\'|\'Thu\'|\'Tue\'|\'Wed\'', $i->format('D')); // SKIP: a date format's day names are not spelled out
    assertType('non-falsy-string', $t->format('H:i'));
    assertType('string', $i->format($s));
    assertType('string', $d->format());
}

class NotADate
{
    public function format(string $f): string
    {
        return $f;
    }
}

function other(NotADate $n): void
{
    assertType('string', $n->format('Y'));
}
