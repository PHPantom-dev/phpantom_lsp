<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/method-exists-false/exists.php. See README.md.

namespace App;

abstract class Platform
{
    public function fold(string $c): string
    {
        return $c;
    }
}

class Pg extends Platform {}

final class Sqlite {}

function f(Platform $p, string $c): string
{
    if (method_exists($p, 'fold')) {
        return $p->fold($c);
    }

    assertType('App\\Platform', $p);
    if ($p instanceof Pg) {
        return strtolower($c);
    }

    return $c;
}

function g(Platform|Sqlite $p): string
{
    if (! method_exists($p, 'fold')) {
        assertType('App\\Platform|App\\Sqlite', $p);

        return 'none';
    }

    assertType('App\\Platform', $p); // SKIP: method_exists() does not rule out a final class that lacks the method

    return 'some';
}
