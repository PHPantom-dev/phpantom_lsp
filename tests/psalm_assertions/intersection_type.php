<?php
// Source: Psalm IntersectionTypeTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: intersectionNarrowedByItsOwnMainTypeIsNotRepeated
namespace PsalmTest_intersection_type_1 {
    interface A {}
    interface B {}
    interface C {}
    /** @template T */
    interface G {}

    /** @var A&B $ab */
    $ab = null;
    /** @var list<A> $a */
    $a = [];
    /** @var list<C> $c */
    $c = [];
    /** @var list<A&C> $ac */
    $ac = [];
    /** @var array<A&B> $y */
    $y = [];
    /** @var list<array<A>> $arrays */
    $arrays = [];
    /** @var G<int>&B $gi */
    $gi = null;
    /** @var list<G<int>> $listGi */
    $listGi = [];
    $sameMain = in_array($ab, $a, true) ? $ab : null;
    $other = in_array($ab, $c, true) ? $ab : null;
    $sameMainWithAnother = in_array($ab, $ac, true) ? $ab : null;
    $shape = in_array($y, $arrays, true) ? $y : null;
    $generic = in_array($gi, $listGi, true) ? $gi : null;

    assertType('A&B|null', $sameMain);
    assertType('C&A&B|null', $other); // SKIP: PHPantom gives `C|null`
    assertType('A&C&B|null', $sameMainWithAnother); // SKIP: PHPantom gives `(A&B)|null`
    assertType('array<array-key, A&B>|null', $shape);
    assertType('G<int>&B|null', $generic);
}

// Test: objectShapeAssertedWithAClassNameInAnotherCaseIsMerged
namespace PsalmTest_intersection_type_2 {
    class Card {}

    /** @psalm-assert card&object{brand: string} $c */
    function assertBrand(object $c): void {}

    /** @return Card&object{last4: string} */
    function card(): object {
        throw new \RuntimeException();
    }

    $card = card();
    assertBrand($card);
    $last4 = $card->last4;
    $brand = $card->brand;

    assertType('string', $last4);
    assertType('string', $brand); // SKIP: PHPantom gives no type
}

// Test: objectShapePropertyOnInterfaceIntersection
namespace PsalmTest_intersection_type_3 {
    interface Foo {}

    /** @var Foo&object{id: int} $x */
    $id = $x->id;

    assertType('int', $id);
}

// Test: objectShapePropertyOnTwoInterfacesIntersection
namespace PsalmTest_intersection_type_4 {
    interface Foo {}
    interface Bar {}

    /** @var Foo&Bar&object{id: int} $x */
    $id = $x->id;

    assertType('int', $id);
}

// Test: objectShapePropertyIsNotHiddenByUnrelatedMixin
namespace PsalmTest_intersection_type_5 {
    class Helper {
        public int $fromMixin = 1;
    }

    /** @mixin Helper */
    class WithMixin {}

    /** @var WithMixin&object{fromShape: string} $x */
    $fromShape = $x->fromShape;
    $fromMixin = $x->fromMixin;

    assertType('string', $fromShape);
    assertType('int', $fromMixin);
}

// Test: objectShapePropertyBeforeUnrelatedNamedIntersection
namespace PsalmTest_intersection_type_6 {
    class Row {}
    class Other {}

    /** @var Row&Other&object{id: int} $row */
    $id = $row->id;

    assertType('int', $id);
}

// Test: mixinPropertyIsNotLookedUpOnOtherIntersectedTypes
namespace PsalmTest_intersection_type_7 {
    class Helper {
        public int $fromMixin = 1;
    }

    /** @mixin Helper */
    class WithMixin {}

    interface Marker {}

    /** @var WithMixin&Marker $x */
    $fromMixin = $x->fromMixin;

    assertType('int', $fromMixin);
}
