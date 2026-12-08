<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/coverage/magic-members/members.php. See README.md.

namespace MagicMembers;

/** @template T of bool = false */
class Pending
{
    /** @return $this */
    public function withHeader(string $name)
    {
        return $this;
    }

    public function fluent(): static
    {
        return $this;
    }
}

/** @mixin Pending */
class Factory
{
    /** @param array<mixed> $arguments */
    public static function __callStatic(string $name, array $arguments): mixed
    {
        return null;
    }
}

/** @mixin Factory */
class Facade
{
    /** @param array<mixed> $arguments */
    public static function __callStatic(string $name, array $arguments): mixed
    {
        return null;
    }
}

final class Magic
{
    public function __get(string $name): self
    {
        return $this;
    }

    public function __set(string $name, int $value): void
    {
    }
}

function staticMixinCalls(): void
{
    assertType('Factory', Factory::withHeader('a')); // PHPStan says `MagicMembers\Pending`; PHPantom resolves a mixin method's `$this` to the class it is called on
    assertType('Factory', Factory::fluent()); // PHPStan says `MagicMembers\Pending`; PHPantom resolves a mixin method's `$this` to the class it is called on
    assertType('Facade', Facade::withHeader('a')); // PHPStan says `MagicMembers\Pending`; PHPantom resolves a mixin method's `$this` to the class it is called on
    assertType('Facade', Facade::fluent()); // PHPStan says `MagicMembers\Pending`; PHPantom resolves a mixin method's `$this` to the class it is called on
}

function undocumentedMagicProperty(Magic $magic): void
{
    assertType('bool', $magic->name instanceof Magic);
    $magic->name = 'text';
}

class Forwarding
{
    /** @return array<string> */
    protected function hidden(): array
    {
        return [];
    }

    /** @param array<mixed> $arguments */
    public function __call(string $name, array $arguments): mixed
    {
        return null;
    }
}

function inaccessibleMethodWithMagicCall(Forwarding $forwarding): void
{
    assertType('array<string>', $forwarding->hidden());
}
