<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/remembered-static-calls/calls.php. See README.md.

namespace RememberedStaticCalls;


class Html
{
    public static int $count = 0;

    public static function to(string $character): ?string
    {
        return $character === 'a' ? '&a;' : null;
    }

    public static function first(): ?string
    {
        return null;
    }

    /** @phpstan-impure */
    public static function next(string $character): ?string
    {
        self::$count++;

        return $character === 'a' ? '&a;' : null;
    }

    public function plain(string $character): ?string
    {
        return $character === 'a' ? '&a;' : null;
    }

    public static function reset(): void
    {
        self::$count = 0;
    }

    public function inside(string $character): void
    {
        if (self::to($character) !== null) {
            assertType('string', self::to($character));
            assertType('string|null', static::to($character));
        }

        if (static::to($character) !== null) {
            assertType('string', static::to($character));
        }

        if (Html::to($character) !== null) {
            assertType('string|null', self::to($character));
        }
    }
}

final class Child extends Html
{
    public function instanceThroughParent(string $character): void
    {
        if (parent::plain($character) !== null) {
            assertType('string', parent::plain($character));
        }
    }

    public function parentCall(string $character): void
    {
        if (parent::to($character) !== null) {
            assertType('string', parent::to($character));
        }
    }
}

function literal(): void
{
    if (Html::to('a') !== null) {
        assertType('string', Html::to('a'));
    }
}

function variable(string $character): void
{
    if (Html::to($character) !== null) {
        assertType('string', Html::to($character));
    }
}

function isString(string $character): void
{
    if (is_string(Html::to($character))) {
        assertType('string', Html::to($character));
    }
}

function noArguments(): void
{
    if (Html::first() !== null) {
        assertType('string', Html::first());
    }
}

function falsy(string $character): void
{
    if (Html::to($character) === null) {
        return;
    }

    assertType('string', Html::to($character));
}

function fullyQualified(string $character): void
{
    if (Html::to($character) !== null) {
        assertType('string', \RememberedStaticCalls\Html::to($character)); // SKIP: a remembered static call spelled with a fully qualified class name is not matched
    }
}

function otherArgument(string $character, string $other): void
{
    if (Html::to($character) !== null) {
        assertType('string|null', Html::to($other));
    }
}

function reassigned(string $character): void
{
    if (Html::to($character) !== null) {
        $character = 'b';
        assertType('string|null', Html::to($character));
    }
}

function impure(string $character): void
{
    if (Html::next($character) !== null) {
        assertType('string|null', Html::next($character));
    }
}

function callBetween(string $character): void
{
    if (Html::to($character) !== null) {
        Html::reset();
        assertType('string', Html::to($character));
    }
}

/** @param class-string<Html> $class */
function dynamicClass(string $class, string $character): void
{
    if ($class::to($character) !== null) {
        assertType('string', $class::to($character)); // PHPStan says `string|null`; PHPantom is more precise here: `$class` is the same class both times
    }
}

function takes(string $form): string
{
    return $form;
}

function argument(string $character): ?string
{
    if (Html::to($character) !== null) {
        return takes(Html::to($character));
    }

    return null;
}
