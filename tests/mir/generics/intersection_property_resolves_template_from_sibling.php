<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/intersection_property_resolves_template_from_sibling.phpt. See README.md.
//
// Reading a templated property through `C<string>&B`, where the bare `B`
// implements `C<T>`, binds `B`'s template from the `C<string>` part.

namespace MirIntersectionPropertyResolvesTemplateFromSibling;

use function PHPStan\Testing\assertType;

/** @template T */
interface Container {
    /** @return T */
    public function get(): mixed;
}

/**
 * @template T
 * @implements Container<T>
 */
final class Box implements Container {
    /** @param T $value */
    public function __construct(public mixed $value) {}

    public function get(): mixed {
        return $this->value;
    }
}

/** @param Container<string>&Box $v */
function bareClassPart(Container&Box $v): int {
    assertType('mixed', $v->value); // mir says `string`; `Box` is bare here; PHPStan also gives `mixed`.
    echo 1;
    return strlen($v->value);
}

/** @param Container<string>&Box<int> $v */
function ownTypeArgsWin(Container&Box $v): int {
    assertType('int', $v->value);
    echo 1;
    return $v->value;
}
