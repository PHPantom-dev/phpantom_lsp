<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/phpdoc-unions/controls.php. See README.md.

namespace PhpdocUnions;


/**
 * @param null|100|101 $left
 * @param 100|null|101 $middle
 * @param 100|101|null $right
 * @param null|(100|101) $nestedRight
 * @param (100|101)|null $nestedLeft
 * @param 100|(null|101) $insideRight
 * @param (null|100)|101 $insideLeft
 * @param null|null|100 $duplicates
 */
function nullOrder($left, $middle, $right, $nestedRight, $nestedLeft, $insideRight, $insideLeft, $duplicates): void
{
    assertType('100|101|null', $left);
    assertType('100|101|null', $middle);
    assertType('100|101|null', $right);
    assertType('100|101|null', $nestedRight);
    assertType('100|101|null', $nestedLeft);
    assertType('100|101|null', $insideRight);
    assertType('100|101|null', $insideLeft);
    assertType('100|null', $duplicates);
    assertType('0|3', strlen($left));
    assertType('0|3', strlen($middle));
    assertType('0|3', strlen($right));
    assertType('0|3', strlen($nestedRight)); // SKIP: strlen() does not see into a parenthesized docblock union
    assertType('0|3', strlen($nestedLeft)); // SKIP: strlen() does not see into a parenthesized docblock union
    assertType('0|3', strlen($insideRight)); // SKIP: strlen() does not see into a parenthesized docblock union
    assertType('0|3', strlen($insideLeft)); // SKIP: strlen() does not see into a parenthesized docblock union
    assertType('0|3', strlen($duplicates));
}

/**
 * @param null|string $string
 * @param int|null $int
 * @param null|float $float
 * @param object|null $object
 * @param null|scalar $scalar
 * @param null|null $null
 * @param null|never $bottom
 * @param never|(null|never) $nestedBottom
 * @param mixed|null|int $mixedLeft
 * @param int|null|mixed $mixedRight
 * @param (?int)|float|null $nullable
 */
function nullableKinds($string, $int, $float, $object, $scalar, $null, $bottom, $nestedBottom,
    $mixedLeft, $mixedRight, $nullable): void
{
    assertType('string|null', $string);
    assertType('int|null', $int);
    assertType('float|null', $float);
    assertType('object|null', $object);
    assertType('bool|float|int|string|null', $scalar);
    assertType('null', $null);
    assertType('null', $bottom); // SKIP: `never` is not dropped from a docblock union
    assertType('null', $nestedBottom); // SKIP: `never` is not dropped from a docblock union
    assertType('mixed', $mixedLeft);
    assertType('mixed', $mixedRight);
    assertType('float|int|null', $nullable); // SKIP: a `?T` inside a docblock union is not flattened
}

/**
 * @template T of 'a'|'ccc'
 * @param null|T $left
 * @param T|null $right
 * @param T|(null|T) $nested
 */
function templates($left, $right, $nested): void
{
    assertType('(T of \'a\'|\'ccc\' (function PhpdocUnions\\templates(), argument))|null', $left); // SKIP: a template bounded by literals is replaced by its bound in a docblock union
    assertType('(T of \'a\'|\'ccc\' (function PhpdocUnions\\templates(), argument))|null', $right); // SKIP: a template bounded by literals is replaced by its bound in a docblock union
    assertType('(T of \'a\'|\'ccc\' (function PhpdocUnions\\templates(), argument))|null', $nested); // SKIP: a template bounded by literals is replaced by its bound in a docblock union
    assertType('0|1|3', strlen($left));
    assertType('0|1|3', strlen($right));
    assertType('0|1|3', strlen($nested));
}

/** @template T = 13 */
class Defaults
{
    /** @var T */
    public $value;
}

/**
 * @param null|Defaults $left
 * @param Defaults|null $right
 * @param Defaults|(null|Defaults) $nested
 */
function defaultMetadata($left, $right, $nested): void
{
    if ($left !== null) {
        assertType('13', $left->value);
    }
    if ($right !== null) {
        assertType('13', $right->value);
    }
    if ($nested !== null) {
        assertType('13', $nested->value);
    }
}
