<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/static-of-fewer-templates/statics.php. See README.md.

namespace StaticArity;

/**
 * @template A
 * @template B
 */
class Base2
{
    /** @return static */
    public function copy()
    {
        return clone $this;
    }
}

/**
 * @template A
 * @template B
 * @extends Base2<A, B>
 */
class Same extends Base2
{
}

/**
 * @template A
 * @extends Base2<A, string>
 */
class Fewer extends Base2
{
}

/**
 * @template X
 * @template Y
 * @extends Base2<Y, X>
 */
class Swapped extends Base2
{
}

/**
 * @param Same<int, string> $s
 * @param Fewer<int> $f
 * @param Swapped<int, string> $w
 */
function f(Same $s, Fewer $f, Swapped $w): void
{
    assertType('StaticArity\\Same<int, string>', $s->copy());
    assertType('StaticArity\\Fewer<int>', $f->copy());
    assertType('StaticArity\\Swapped<int, string>', $w->copy());
}

/**
 * @template A
 * @template B
 * @template C
 */
abstract class Relation
{
    /** @return static */
    public function clone()
    {
        return clone $this;
    }
}

/**
 * @template A
 * @template B
 * @extends Relation<A, B, list<A>>
 */
class HasMany extends Relation
{
}

/** @param HasMany<int, string> $relation */
function g(HasMany $relation): void
{
    assertType('StaticArity\\HasMany<int, string>', $relation->clone());
    assertType('StaticArity\\HasMany<int, string>', $relation->clone()->clone());
}
