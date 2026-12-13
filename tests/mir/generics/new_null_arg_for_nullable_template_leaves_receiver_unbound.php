<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/new_null_arg_for_nullable_template_leaves_receiver_unbound.phpt. See README.md.
//
// `new Box(null)` against `@param T|null` says nothing about T, so the
// receiver stays unparameterized and is accepted wherever a `Box<X>` is
// expected. A template bound by a real argument is still pinned and still
// checked.

namespace MirNewNullArgForNullableTemplateLeavesReceiverUnbound;

use function PHPStan\Testing\assertType;

/** @template T */
class Box {
    /** @param T|null $v */
    public function __construct(public $v = null) {}
}

/** @template T */
class Pair {
    /**
     * @param T|null $a
     * @param T $b
     */
    public function __construct(public $a, public $b) {}
}

/** @param Box<string> $b */
function takesStringBox(Box $b): void {}

/** @param Pair<string> $p */
function takesStringPair(Pair $p): void {}

takesStringBox(new Box(null));

$empty = new Box(null);
assertType('Box<null>', $empty); // mir says `Box`; as PHPStan binds it.
takesStringBox($empty);

$bound = new Box('x');
assertType('Box<string>', $bound);
takesStringBox($bound);

$int = new Box(1);
takesStringBox($int);

$pair = new Pair(null, 'x');
assertType('Pair<null|string>', $pair); // mir says `Pair<string>`; as PHPStan binds it.
takesStringPair($pair);
