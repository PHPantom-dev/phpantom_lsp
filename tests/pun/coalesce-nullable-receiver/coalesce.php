<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/coalesce-nullable-receiver/coalesce.php. See README.md.

declare(strict_types=1);

namespace CoalesceNullableReceiver;


final class Inner
{
    public string $plain = 'x';

    public function __construct(public string $key, public readonly string $ro)
    {
    }
}

final class Holder
{
    public ?Inner $inner = null;

    public Inner $set;

    public function __construct(Inner $set)
    {
        $this->set = $set;
    }
}

function fetch(?Inner $inner, ?string $fallback, Holder $holder, Inner $set): void
{
    $key = $inner->key ?? $fallback;
    assertType('string|null', $key);
    if ($key !== null) {
        echo $key;
    }

    assertType('string|null', $inner->ro ?? $fallback);
    assertType('string|null', $inner->plain ?? $fallback);
    assertType('string', $inner->plain ?? 'default');
    assertType('string|null', $holder->inner->ro ?? $fallback);
    assertType('string|null', $holder->inner?->ro ?? $fallback);
    assertType('string', $set->ro ?? $fallback); // SKIP: the fallback of a `??` on a property that is always set is still added
    assertType('string|null', $holder->set->ro ?? $fallback);
}
