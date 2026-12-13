<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/template_infers_through_implements_chain.phpt. See README.md.
//
// FN: a `@param Collection<T> $c` matched against a concrete argument of a
// DIFFERENT, more specific class (`TypedList<Dog>` where `TypedList
// implements Collection<T>`) never bound `T` at all — `infer_from_pair`'s
// `TNamedObject` arm only matched when the arg's class name was EXACTLY the
// param's declared class, so `T` fell back to `mixed` instead of the
// argument's actual type param, even though the class hierarchy is already
// walked for subtype checks elsewhere. `@mir-check` pins the return type at
// the call site.

namespace MirTemplateInfersThroughImplementsChain;

use function PHPStan\Testing\assertType;

/** @template T */
interface Collection {}

/**
 * @template T
 * @implements Collection<T>
 */
class TypedList implements Collection {
    /** @param T $item */
    public function __construct(private $item) {}
}

class Animal {}
class Dog extends Animal {}

/**
 * @template T
 * @param Collection<T> $c
 * @return T
 */
function firstOf(Collection $c) {
    throw new \Exception();
}

$x = firstOf(new TypedList(new Dog()));
assertType('Dog', $x);
echo "ok";
