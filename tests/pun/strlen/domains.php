<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/strlen/domains.php. See README.md.

namespace StrlenReturns;


/**
 * @param 'a'|'bb' $contiguous
 * @param 'a'|'ccc' $holes
 * @param 'a'|'b' $duplicate
 * @param 1|2|5|10|123|'1234'|false $scalars
 * @param ''|false|null $empty
 * @param ''|bool|null $boolean
 * @param non-empty-string|int|float $positive
 * @param non-empty-string|false $possiblyEmpty
 * @param 'abc'|int $broad
 * @param int<9, 11> $finiteRange
 * @param int<100, 999> $sameLengthRange
 * @param non-empty-string $nonempty
 * @param non-falsy-string $truthy
 * @param numeric-string $numeric
 * @param class-string $class
 * @param literal-string $literal
 * @param lowercase-string $lowercase
 */
function domains($contiguous, $holes, $duplicate, $scalars, $empty, $boolean, $positive,
    $possiblyEmpty, $broad, $finiteRange, $sameLengthRange, $nonempty, $truthy,
    $numeric, $class, $literal, $lowercase, bool $bool, int $int, float $float,
    string $string, mixed $mixed, array $array, \stdClass $object): void
{
    assertType('1|2', strlen($contiguous)); // PHPStan says `int<1, 2>`; the same values
    assertType('1|3', strlen($holes));
    assertType('1', strlen($duplicate));
    assertType('0|1|2|3|4', strlen($scalars)); // PHPStan says `int<0, 4>`; the same values
    assertType('0', strlen($empty));
    assertType('int<0, 1>', strlen($boolean));
    assertType('int<1, max>', strlen($positive));
    assertType('int<0, max>', strlen($possiblyEmpty));
    assertType('int<1, max>', strlen($broad));
    assertType('int<1, max>', strlen($finiteRange));
    assertType('int<1, max>', strlen($sameLengthRange));
    assertType('int<1, max>', strlen($nonempty));
    assertType('int<1, max>', strlen($truthy));
    assertType('int<1, max>', strlen($numeric));
    assertType('int<1, max>', strlen($class));
    assertType('int<0, max>', strlen($literal));
    assertType('int<0, max>', strlen($lowercase));
    assertType('int<0, 1>', strlen($bool));
    assertType('int<1, max>', strlen($int));
    assertType('int<1, max>', strlen($float));
    assertType('int<0, max>', strlen($string));
    assertType('int<0, max>', strlen($mixed));
    assertType('int<0, max>', strlen($array));
    assertType('int<0, max>', strlen($object));
}

// Grouping bounds docblock type-construction recursion, not this extension's 129-scalar extraction.
/** @param (100|101|102|103|104|105|106|107|108|109|110|111|112|113|114|115)|(116|117|118|119|120|121|122|123|124|125|126|127|128|129|130|131)|(132|133|134|135|136|137|138|139|140|141|142|143|144|145|146|147)|(148|149|150|151|152|153|154|155|156|157|158|159|160|161|162|163)|(164|165|166|167|168|169|170|171|172|173|174|175|176|177|178|179)|(180|181|182|183|184|185|186|187|188|189|190|191|192|193|194|195)|(196|197|198|199|200|201|202|203|204|205|206|207|208|209|210|211)|(212|213|214|215|216|217|218|219|220|221|222|223|224|225|226|227)|228 $value */
function moreThan128Scalars($value): void
{
    assertType('3', strlen($value)); // SKIP: strlen() does not see into a parenthesized docblock union
}
