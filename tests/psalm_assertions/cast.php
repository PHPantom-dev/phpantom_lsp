<?php
// Source: Psalm CastTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: intCastOfStringNotRepresentableAsInt
namespace PsalmTest_cast_1 {
    $a = (int) "1e999";
    $b = (int) "9223372036854775807";
    $c = (int) "1e3";
    $d = (float) "1e999";

    assertType('int', $a);
    assertType('9223372036854775807', $b);
    assertType('1000', $c);
    assertType('float(INF)', $d); // SKIP: PHPantom gives `float`
}

// Test: castOfFloatLiteralsToIntOnlyFoldsThoseInTheRangeOfAnInt
namespace PsalmTest_cast_2 {
    $tooBig = (int) 1e30;
    $notANumber = (int) NAN;
    $infinite = (int) INF;
    $negativelyInfinite = (int) -INF;
    $fraction = (int) 3.7;
    $lowest = (int) -9.2233720368547758E+18;
    $past = (int) 9.2233720368547758E+18;

    assertType('int', $tooBig);
    assertType('int', $notANumber);
    assertType('int', $infinite);
    assertType('int', $negativelyInfinite);
    assertType('3', $fraction);
    assertType('-9223372036854775808', $lowest); // SKIP: PHPantom gives `int`
    assertType('int', $past);
}

// Test: castOfFloatConstantsToIntOnlyFoldsThoseInTheRangeOfAnInt
namespace PsalmTest_cast_3 {
    const GLOBAL_BIG = 1.0e30;
    const GLOBAL_NAN = NAN;

    class A {
        public const BIG = 1.0e30;
        public const NEGATIVELY_BIG = -1.0e30;
        public const NOT_A_NUMBER = NAN;
        public const INFINITE = INF;
        public const NEGATIVELY_INFINITE = -INF;
        public const FRACTION = 3.7;
    }

    $globalBig = (int) GLOBAL_BIG;
    $globalNotANumber = (int) GLOBAL_NAN;
    $big = (int) A::BIG;
    $negativelyBig = (int) A::NEGATIVELY_BIG;
    $notANumber = (int) A::NOT_A_NUMBER;
    $infinite = (int) A::INFINITE;
    $negativelyInfinite = (int) A::NEGATIVELY_INFINITE;
    $fraction = (int) A::FRACTION;
    $negativelyBigLiteral = (int) -1e30;

    assertType('int', $globalBig);
    assertType('int', $globalNotANumber);
    assertType('int', $big);
    assertType('int', $negativelyBig);
    assertType('int', $notANumber);
    assertType('int', $infinite);
    assertType('int', $negativelyInfinite);
    assertType('3', $fraction);
    assertType('int', $negativelyBigLiteral);
}

// Test: strvalAndInterpolationConvertLikeAStringCast
namespace PsalmTest_cast_4 {
    /**
     * @param int<0, 2> $range
     * @param non-empty-lowercase-string $lower
     */
    function f(int $int, ?int $nullable, bool $bool, int $range, string $lower): void {
        $cast = (string) $int;
        $strval = strval($int);
        $interpolated = "$int";



        $nullable_strval = strval($nullable);
        $nullable_interpolated = "{$nullable}";


        $bool_strval = strval($bool);
        assertType('\'\'|\'1\'', $bool_strval);
        $range_strval = strval($range);
        $range_interpolated = "$range";
        assertType('\'0\'|\'1\'|\'2\'', $range_strval);
        assertType('\'0\'|\'1\'|\'2\'', $range_interpolated); // SKIP: PHPantom gives `lowercase-string&non-empty-string&uppercase-string`
        $lower_strval = strval($lower);
        $lower_interpolated = "$lower";


        $five = strval(5);
        assertType('\'5\'', $five);
        $concatenated = "id $int";

    }

}

// Test: floatIsCastToANonNumericStringWhenInfiniteOrNotANumber
namespace PsalmTest_cast_5 {
    /** @param numeric $numeric */
    function f(float $float, $numeric): void {
        $cast = (string) $float;
        $strval = strval($float);
        $interpolated = "$float";
        $numeric_strval = strval($numeric);
        $literal = strval(1.5);




        assertType('\'1.5\'', $literal);
    }

    f(INF, NAN);

}

// Test: castIntRangeToString
namespace PsalmTest_cast_6 {
    /** @var int<-5, 3> */
    $int_range = 2;
    $string = (string) $int_range;

    assertType('\'-1\'|\'-2\'|\'-3\'|\'-4\'|\'-5\'|\'0\'|\'1\'|\'2\'|\'3\'', $string);
}

// Test: castIntRangeKeepsLiteralsUpToTheLiteralLimit
namespace PsalmTest_cast_7 {
    /**
     * @var int<1, 128> $widest
     * @var int<1, 129> $tooWide
     */
    $string = (string) $widest;
    $wideString = (string) $tooWide;
    $float = (float) $widest;
    $wideFloat = (float) $tooWide;

    assertType('float', $wideFloat);
}

// Test: interpolationOfEmptyStringsIsTheEmptyString
namespace PsalmTest_cast_8 {
    $empty1 = "";
    $empty2 = "";
    $both = "$empty1$empty2";
    $one = "{$empty1}";

    assertType('\'\'', $both);
    assertType('\'\'', $one);
}

// Test: interpolationWithANonEmptyPartIsNonEmpty
namespace PsalmTest_cast_9 {
    /**
     * @param non-empty-string $non_empty
     * @param int|null $nullable
     */
    function f(string $non_empty, string $string, int $int, ?int $nullable): void {
        $first = "$non_empty$string";
        $last = "$string$non_empty";
        $int_part = "$string$int";
        $single = "$non_empty";




        $maybe_empty = "$string$string";
        $nullable_part = "$string$nullable";
        assertType('string', $maybe_empty);
        assertType('string', $nullable_part);
    }

}

// Test: interpolationOfAToStringReturningATemplate
// Requires PHP 8.0
namespace PsalmTest_cast_10 {
    /** @template T of string */
    final class Wrapper {
        /** @param T $value */
        public function __construct(private string $value) {}

        /** @return T */
        public function __toString(): string {
            return $this->value;
        }
    }

    /** @param Wrapper<string> $wrapper */
    function f(Wrapper $wrapper): void {
        $wrapped = "[{$wrapper}]";
        $twice = "{$wrapper}{$wrapper}";

        assertType('string', $twice);
    }

}

// Test: arrayOrObjectCastToStringStaysAString
namespace PsalmTest_cast_11 {
    /** @param array<array-key, mixed>|object $value */
    function f($value): void {
        $cast = (string) $value;
        $interpolated = "$value";
        $prefixed = "x$value";
        assertType('string', $cast);
        assertType('string', $interpolated);

    }

}

// Test: objectAmongOtherTypesIsCastToAString
namespace PsalmTest_cast_12 {
    /**
     * @param object|int $object_or_int
     * @param array<array-key, mixed>|object|int $anything
     */
    function f($object_or_int, $anything, string $suffix): void {
        $cast = (string) $object_or_int;
        $anything_cast = (string) $anything;
        $interpolated = "{$object_or_int}{$suffix}";
        $anything_interpolated = "{$anything}{$suffix}";
        $prefixed = "x{$object_or_int}";
        assertType('string', $cast);
        assertType('string', $anything_cast);
        assertType('string', $interpolated);
        assertType('string', $anything_interpolated);

    }

}

// Test: infiniteAndHugeFloatsAreCoercedToStrings
namespace PsalmTest_cast_13 {
    const GLOBAL_BIG = 1.0e30;

    class A {
        public const BIG = 1.0e30;
        public const INFINITE = INF;
    }

    $n = -INF;
    $infinite = (string) INF;
    $negativelyInfinite = (string) -INF;
    $big = (string) 1e30;
    $negativelyBig = (string) -1e30;
    $interpolated = "$n";
    $globalBig = (string) GLOBAL_BIG;
    $constBig = (string) A::BIG;
    $constInfinite = (string) A::INFINITE;
    $strval = strval(1e30);

    assertType('\'INF\'', $infinite); // SKIP: `INF` and `NAN` are not converted to strings
    assertType('\'-INF\'', $negativelyInfinite); // SKIP: `INF` and `NAN` are not converted to strings
    assertType('\'1.0E+30\'', $big);
    assertType('\'-1.0E+30\'', $negativelyBig);
    assertType('\'-INF\'', $interpolated); // SKIP: `INF` and `NAN` are not converted to strings
    assertType('\'1.0E+30\'', $globalBig);
    assertType('\'1.0E+30\'', $constBig);
    assertType('\'INF\'', $constInfinite); // SKIP: `INF` and `NAN` are not converted to strings
    assertType('\'1.0E+30\'', $strval);
}
