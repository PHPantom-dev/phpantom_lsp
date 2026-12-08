<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/constant-function/constant.php. See README.md.

namespace App;

const LOCAL = 'x';

class K
{
    public const A = 3;
}

function f(string $s): int
{
    assertType('10100', constant('CURLOPT_SHARE'));
    assertType('8', constant('PHP_INT_SIZE')); // PHPStan says `4|8`; PHPantom assumes a 64-bit build
    assertType('\'x\'', constant('App\LOCAL'));
    assertType('3', constant('App\K::A'));
    assertType('3', constant('\App\K::A'));
    assertType('mixed', constant($s));

    return (int) constant('CURLOPT_SHARE') + (int) constant($s);
}
