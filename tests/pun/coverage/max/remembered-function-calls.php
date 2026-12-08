<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/coverage/max/remembered-function-calls.php. See README.md.
declare(strict_types=1);

namespace MaxRememberedCalls;

function value(string $key): mixed
{
    return $key;
}

/** @phpstan-impure */
function impureValue(string $key): mixed
{
    echo $key;

    return $key;
}

// rememberPossiblyImpureFunctionValues: a repeated call with the same arguments keeps its narrowed type
function confirmedAt(): int
{
    $at = is_int(value('auth.confirmed_at')) ? value('auth.confirmed_at') : 0;
    assertType('int', $at); // SKIP: a ternary's condition does not narrow a repeated call in its true arm
    if (is_int(value('a'))) {
        assertType('int', value('a'));
        assertType('mixed', value('b'));
    }
    if (is_int(impureValue('a'))) {
        assertType('mixed', impureValue('a'));
    }

    return time() - $at;
}
