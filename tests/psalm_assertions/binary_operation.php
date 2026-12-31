<?php
// Source: Psalm BinaryOperationTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: regularAddition
namespace PsalmTest_binary_operation_1 {
    $a = 5 + 4;

    // Psalm widens two literal operands to `int`; PHPantom folds them to
    // the value PHP computes, as PHPStan does.
    assertType('9', $a);
}

// Test: differingNumericTypesAdditionInWeakMode
namespace PsalmTest_binary_operation_2 {
    $a = 5 + 4.1;

    // Folded, as in regularAddition above.
    assertType('9.1', $a);
}

// Test: modulo
namespace PsalmTest_binary_operation_3 {
    $a = 25 % 2;
    $b = 25.4 % 2;
    $c = 25 % 2.5;
    $d = 25.5 % 2.5;
    $e = 25 % 1;

    // PHPantom folds `%` over two integer literals to the exact value.
    assertType('1', $a);
    assertType('int', $b);
    assertType('int', $c);
    assertType('int', $d);
    assertType('0', $e);
}

// Test: concatenationWithTwoLiteralInt
namespace PsalmTest_binary_operation_4 {
    $a = 7 . 5;

    // PHPantom folds concatenation of known scalars to the literal.
    assertType("'75'", $a);
}

// Test: bitwiseoperations
namespace PsalmTest_binary_operation_5 {
    $a = 4 & 5;
    $b = 2 | 3;
    $c = 4 ^ 3;
    $d = 1 << 2;
    $e = 15 >> 2;
    $f = "a" & "b";

    // Psalm widens a bitwise operation on literals to `int`; PHPantom folds
    // it to the value PHP computes, as PHPStan does, so a mask assigned to a
    // variable can still be bit-tested at the call it is passed to.
    assertType('4', $a);
    assertType('3', $b);
    assertType('7', $c);
    assertType('4', $d);
    assertType('3', $e);
    assertType('string', $f);
}

// Test: booleanXor
namespace PsalmTest_binary_operation_6 {
    $a = 4 ^ 1;
    $b = 3 ^ 1;
    $c = (true xor false);
    $d = (false xor false);

    // Folded, as in the bitwise block above.
    assertType('5', $a);
    assertType('2', $b);
    assertType('bool', $c);
    assertType('bool', $d);
}

// Test: floatIncrement
namespace PsalmTest_binary_operation_7 {
    $a = 1.1;
    $a++;
    $b = 1.1;
    $b += 1;

    // Folded, as in regularAddition above.
    assertType('2.1', $a);
    assertType('2.1', $b);
}

// Test: exponent
namespace PsalmTest_binary_operation_8 {
    $b = 4 ** 5;

    // Folded, as in regularAddition above.
    assertType('1024', $b);
}

// Test: bitwiseNot
namespace PsalmTest_binary_operation_9 {
    $a = ~4;
    $b = ~4.0;
    $c = ~4.4;
    $d = ~"a";

    // PHPantom folds `~` over an integer literal to the exact value.
    assertType('-5', $a);
    assertType('int', $b);
    assertType('int', $c);
    assertType('string', $d);
}

// Test: stringIncrementSuppressed
namespace PsalmTest_binary_operation_10 {
    $a = "hello";
    /** @psalm-suppress StringIncrement */
    $a++;

    // Psalm widens the increment to `string`; PHPantom folds it like PHP.
    assertType("'hellp'", $a);
}

// Test: numericWithInt
namespace PsalmTest_binary_operation_16 {
    /** @return numeric */
    function getNumeric(){
        return 1;
    }
    $a = getNumeric();
    $a++;
    $b = getNumeric() * 2;
    $c = 1 - getNumeric();
    $d = 2;
    $d -= getNumeric();

    assertType('float|int', $a);
    assertType('float|int', $b);
    assertType('float|int', $c);
    assertType('float|int', $d);
}

// Test: NumericStringIncrementLiteral
namespace PsalmTest_binary_operation_17 {
    $a = "123";
    $b = "123";
    $a++;
    ++$b;

    // PHPantom is more precise than Psalm here: a string holding an integer steps as that integer.
    assertType('124', $a);
    assertType('124', $b);
}

// Test: intArithmeticAssignmentAdditionFromFunction
namespace PsalmTest_binary_operation_18 {
    function intFunc(): int {
        return 5;
    }
    $a = 1;
    $a += intFunc();

    assertType('int', $a);
}

// Test: intArithmeticAssignmentAddition
namespace PsalmTest_binary_operation_19 {
    $a = 1;
    $a += 5;

    assertType('6', $a);
}

// Test: intArithmeticAssignmentSubtractionFromFunction
namespace PsalmTest_binary_operation_20 {
    function intFunc(): int {
        return 5;
    }
    $a = 8;
    $a -= intFunc();

    assertType('int', $a);
}

// Test: intArithmeticAssignmentSubtraction
namespace PsalmTest_binary_operation_21 {
    $a = 8;
    $a -= 5;

    assertType('3', $a);
}

// Test: encapsedStringIsInferredAsLiteral
namespace PsalmTest_binary_operation_27 {
    $int = 1;
    $float = 2.3;
    $string = "foobar";
    $interpolated = "{$int}{$float}{$string}";

    assertType('\'12.3foobar\'', $interpolated);
}

// Test: concatenatedStringIsInferredAsLiteral
namespace PsalmTest_binary_operation_28 {
    $int = 1;
    $float = 2.3;
    $string = "foobar";
    $concatenated = $int . $float . $string;

    assertType('\'12.3foobar\'', $concatenated);
}

// Test: calculateLiteralResultForFloats
namespace PsalmTest_binary_operation_29 {
    $foo = 1.0 + 2.0;

    // Psalm spells the float literal `float(3)`.
    assertType('3.0', $foo);
}

// Test: unionOfAShapeAndAnArrayKeepsTheKeysOfTheShape
namespace PsalmTest_binary_operation_30 {
    /** @return array<string, int> */
    function extra(): array {
        return [];
    }

    $row = ["id" => "a", "name" => "b"] + extra();
    $id = $row["id"];
    /** @var array{id?: string} $partial */
    $merged = $partial + extra();
    /** @var list<int> $ints */
    $list = $ints + extra();
    $byClass = [\Exception::class => 1] + extra();
    $fromClass = extra() + [\Exception::class => 1];

    assertType('array{id: \'a\', name: \'b\', ...<string, int>}', $row);
    assertType('\'a\'', $id);
    assertType('array{id?: int|string, ...<string, int>}', $merged);
    assertType('array{Exception::class: 1, ...<string, int>}', $byClass);
    assertType('array{Exception::class: int, ...<string, int>}', $fromClass); // SKIP: PHPantom gives `array<string, int>`
}

// Test: powOfIntsWithAnExponentThatMayBeNegativeIsAFloatOrInt
namespace PsalmTest_binary_operation_31 {
    /** @var int $base */
    $base = 2;
    /** @var int $exponent */
    $exponent = 3;

    $variable = $base ** $exponent;
    $literalBase = 2 ** $exponent;
    $literalExponent = $base ** 2;
    $negativeExponent = $base ** -1;

    assertType('float|int', $variable);
    assertType('float|int', $literalBase);
    assertType('int', $literalExponent); // SKIP: PHPantom gives `int|float`
    assertType('float', $negativeExponent); // SKIP: PHPantom gives `int|float`
}

// Test: shiftOfAnIntRangeInALoopIsNotBounded
// Requires PHP 8.1
namespace PsalmTest_binary_operation_32 {
    /**
     * @param int<1, 2> $x
     * @param int<0, 3> $shift
     */
    function f(int $x, int $shift): void {
        $outside = $x << $shift;

        for ($i = 0; $i < 70; $i++) {
            $x <<= 1;
        }


        assertType('int', $x);
    }

}

// Test: assignmentInTheRightOperandOfAndMayNotHaveRun
namespace PsalmTest_binary_operation_33 {
    function fetch(): ?float {
        return rand(0, 1) ? 1.5 : null;
    }

    function check(bool $enabled): ?float {
        $value = 0.0;
        $matched = $enabled && null !== ($value = fetch());

        return $value;
    }

    $result = check(true);

    assertType('float|null', $result);
}

// Test: assignmentInTheRightOperandOfAndKeepsTheTypeBeforeIt
namespace PsalmTest_binary_operation_34 {
    function fetch(): ?float {
        return rand(0, 1) ? 1.5 : null;
    }

    function check(bool $enabled): void {
        $value = 0;
        $matched = $enabled && null !== ($value = fetch());
        assertType('0|float|null', $value);
    }

}

// Test: variableExtractedInTheRightOperandOfAndMayHaveChanged
namespace PsalmTest_binary_operation_35 {
    function f(bool $c): bool {
        $x = 1;
        $ok = $c && extract(["x" => null]);
        assertType('1|null', $x);
        return $ok;
    }

}

// Test: propertyNotWrittenInTheRightOperandOfAndKeepsItsNarrowedType
namespace PsalmTest_binary_operation_36 {
    final class A {
        /** @var int|null */
        public $foo = 1;
        /** @var int|null */
        public $bar = 1;

        public function load(): bool {
            $this->bar = null;
            return true;
        }

        public function andRight(bool $c): void {
            if ($this->foo === null) {
                return;
            }
            if ($c && !$this->load()) {
                return;
            }
            assertType('int', $this->foo);
            $loaded = $c && $this->load();
            assertType('int', $this->foo);
        }
    }

}

// Test: offsetsOfAStaticPropertyAreKeptWhenAnotherOffsetOfItIsAssigned
// Requires PHP 7.4
namespace PsalmTest_binary_operation_37 {
    final class Registry
    {
        /** @var array<string, array<string, int>> */
        private static array $cache = [];

        public static function get(string $class): int
        {
            self::$cache[$class] = ["x" => 1];
            self::$cache[$class]["y"] = 2;
            $entry = self::$cache[$class];
            assertType('array{x: 1, y: 2}', $entry);
            $value = self::$cache[$class]["x"];
            assertType('1', $value); // SKIP: PHPantom gives `int`

            return $value;
        }
    }

}

// Test: interpolatedStringWithALiteralInt
namespace PsalmTest_binary_operation_38 {
    /** @var "a"|"b" $lit */
    $lit = "a";
    $g = "x$lit" . 5;

    assertType('\'xa5\'|\'xb5\'', $g);
}

// Test: interpolatedStringWithSeveralUnions
namespace PsalmTest_binary_operation_39 {
    /** @var "a"|"b" $lit */
    $lit = "a";
    $g = "x{$lit}y$lit";

    assertType('\'xaya\'|\'xayb\'|\'xbya\'|\'xbyb\'', $g);
}

// Test: interpolatedStringKeepsTheLiteralsOfAUnion
namespace PsalmTest_binary_operation_40 {
    /** @var "a"|"b" $lit */
    $lit = "a";
    $g = "x$lit";
    $h = "x" . $lit;

    assertType('\'xa\'|\'xb\'', $g);
    assertType('\'xa\'|\'xb\'', $h);
}

// Test: zeroToANegativePowerIsAFloat
namespace PsalmTest_binary_operation_41 {
    $a = 0 ** -1;
    $b = 0.0 ** -2;
    $c = 0 ** -INF;
    echo $a, $b, $c;

    assertType('float', $a);
    assertType('float', $b);
    assertType('float', $c);
}

// Test: floatOperandsOutsideTheRangeOfAnIntAreNotFolded
namespace PsalmTest_binary_operation_42 {
    $notANumberModulo = NAN % 3;
    $infiniteModulo = 3 % INF;
    $modulo = 7.0 % 4;
    $bigOr = 1e30 | 1;
    $infiniteAnd = INF & 1;
    $notANumberXor = 1 ^ NAN;
    $bigShiftLeft = 1 << 1e30;
    $bigShiftRight = -1e30 >> 1;
    $or = 6.0 | 1;
    $notANumberNot = ~NAN;
    $bigNot = ~1e30;
    $infiniteNot = ~-INF;
    $not = ~5.0;

    assertType('int', $notANumberModulo);
    assertType('int', $infiniteModulo);
    assertType('3', $modulo); // SKIP: PHPantom gives `int`
    assertType('int', $bigOr);
    // PHPantom is more precise than Psalm here: a non-negative mask bounds the result.
    assertType('int<0, 1>', $infiniteAnd);
    assertType('int', $notANumberXor);
    assertType('int', $bigShiftLeft);
    assertType('int', $bigShiftRight);
    assertType('7', $or);
    assertType('int', $notANumberNot);
    assertType('int', $bigNot);
    assertType('int', $infiniteNot);
    assertType('-6', $not); // SKIP: PHPantom gives `int`
}

// Test: integerOperatorsGiveIntsWhateverTheOperandsAre
namespace PsalmTest_binary_operation_43 {
    /** @var int $int */
    $int = 1;
    /** @var float $float */
    $float = 1.5;
    /** @var int|float $number */
    $number = 1;

    $shiftedByFloat = $int << 1.0;
    $orWithFloat = $int | 1.0;
    $andOfFloatAndInt = $float & $int;
    $xorOfFloats = $float ^ $float;
    $shiftedFloat = $float >> $float;
    $orWithNumber = $number | 1;
    $shiftedNumber = $number << $int;
    $moduloOfFloat = $int % 1.0;
    $shiftedBig = (int) 1e30 << 1.0;
    $orOfBig = (1e30 | 1) | 1.0;

    assertType('int', $shiftedByFloat);
    assertType('int', $orWithFloat);
    assertType('int', $andOfFloatAndInt);
    assertType('int', $xorOfFloats);
    assertType('int', $shiftedFloat);
    assertType('int', $orWithNumber);
    assertType('int', $shiftedNumber);
    assertType('int', $moduloOfFloat);
    assertType('int', $shiftedBig);
    assertType('int', $orOfBig);
}

// Test: concatenateStringableUsesDeclaredStringReturn
// Requires PHP 8.1
namespace PsalmTest_binary_operation_44 {
    final class Text {
        public function __toString(): string {
            return "text";
        }
    }

    /** @var lowercase-string $lowercase */
    $lowercase = "lowercase";
    $prefixed = "abc" . new Text();
    $lowercasePrefixed = $lowercase . new Text();

    assertType('string', $lowercasePrefixed);
}

// Test: bitwiseOrOfMoreFlagsThanTheLiteralsKeptGivesAnInt
// Requires PHP 8.0
namespace PsalmTest_binary_operation_45 {
    function f(): void {
        $flags = 0;
        while (rand(0, 1)) {
            $flags |= match (rand(0, 9)) {
                0 => 1,
                1 => 2,
                2 => 4,
                3 => 8,
                4 => 16,
                5 => 32,
                6 => 64,
                7 => 128,
                8 => 256,
                default => 512,
            };
        }
        assertType('int', $flags);
    }

}

// Test: xorOfOperandsOfAnyTypeIsABool
namespace PsalmTest_binary_operation_46 {
    function takesBool(bool $b): void {}

    function f(?string $email, ?string $phone, int $a, object $o): void {
        takesBool($email xor $phone);
        takesBool($a % 2 xor $o);
    }

    $s = rand(0, 1) ? "a" : null;
    $i = rand(0, 5);
    $one = ($s xor $i);
    $list = [($i xor 2)];

    assertType('bool', $one);
    assertType('list{bool}', $list);
}

// Test: bitwiseOperationsOfNonNumbersGiveIntsOrStrings
// Requires PHP 8.3
namespace PsalmTest_binary_operation_47 {
    /** @var array<int|string, mixed> $log */
    $log = [];
    /** @var string $numeric */
    $numeric = "12";
    /** @var string $other */
    $other = "ab";
    /** @var bool $flag */
    $flag = true;

    $levels = 0;
    foreach ($log as $type => $_) {
        $levels |= $type;
    }

    $all = true;
    foreach ($log as $item) {
        $all &= empty($item);
    }

    $or = 1 | $numeric;
    $shifted = 5 << $numeric;
    $strings = $numeric ^ $other;
    $bool = $flag | 1;

    assertType('int', $levels);
    assertType('int|true', $all); // SKIP: PHPantom gives `true|0|1`
    assertType('int', $or);
    assertType('int', $shifted);
    assertType('string', $strings);
}

// Test: bitwiseOperationsOfIntegralFloatsAreNotReported
namespace PsalmTest_binary_operation_48 {
    /** @var float $f */
    $f = 1.5;
    /** @var int $i */
    $i = 1;

    $a = 2.0 | 1;
    $b = (int) $f & $i;
    $c = $i ^ (int) round($f);
    $d = ~4.0;
    $e = 8.0 >> 1;
    $g = $i << 2;
    $h = "a" | "b";

    // Psalm says `int`. PHPantom is more precise: it keeps the literal.
    assertType('3', $a);
    assertType('int', $d);
    // Psalm says `int`. PHPantom is more precise: it keeps the literal.
    assertType('4', $e);
    assertType('int', $g);
    assertType('string', $h);
}

// Test: decrementedStrings
namespace PsalmTest_binary_operation_49 {
    $empty = "";
    $empty--;
    $word = "abc";
    $word--;
    $number = "7";
    $number--;

    assertType('-1', $empty);
    assertType('\'abc\'', $word);
    // Psalm says `int`. PHPantom is more precise: it keeps the literal.
    assertType('6', $number);
}

// Test: stringIncrementWithCheck
namespace PsalmTest_binary_operation_50 {
    /** @psalm-suppress StringIncrement */
    for($a = "a"; $a != "z"; $a++){
        if($a === "b"){
            echo "b reached";
        }
    }

    assertType('\'z\'', $a);
}

// Test: IntOverflowPow
namespace PsalmTest_binary_operation_51 {
    $a = 2 ** 80;

    // Psalm says `float`. PHPantom is more precise: it keeps the literal.
    assertType('1.2089258196146292e24', $a);
}

// Test: IntOverflowPlus
namespace PsalmTest_binary_operation_52 {
    $a = 2**62 - 1 + 2**62;
    $b = 2**62 + 2**62 - 1; // plus results in a float

    // Psalm says `int`. PHPantom is more precise: it keeps the literal.
    assertType('9223372036854775807', $a);
    // Psalm says `float`. PHPantom is more precise: it keeps the literal.
    assertType('9.223372036854776e18', $b);
}

// Test: IntOverflowPowSub
namespace PsalmTest_binary_operation_53 {
    $a = 2 ** 63;

    // Psalm says `float`. PHPantom is more precise: it keeps the literal.
    assertType('9.223372036854776e18', $a);
}

// Test: encapsedPossiblyEmptyLiteralString
namespace PsalmTest_binary_operation_54 {
    /** @var "foo"|"" */
    $foo = "";
    /** @var "bar"|"" */
    $bar = "";
    $interpolated = "{$foo}{$bar}";

    assertType('\'\'|\'bar\'|\'foo\'|\'foobar\'', $interpolated);
}

// Test: coalesceStatementWithThrowOrExitNarrowsTheLeftOperand
// Requires PHP 8.0
namespace PsalmTest_binary_operation_55 {
    /** @var ?string $a */
    $a = null;
    $a ?? throw new \RuntimeException();
    $afterThrow = $a;

    /** @var ?string $b */
    $b = null;
    $b ?? exit(1);
    $afterExit = $b;

    assertType('string', $afterThrow);
    assertType('string', $afterExit);
}

// Test: ternaryWithAThrowingBranchNarrowsByTheOtherBranch
// Requires PHP 8.0
namespace PsalmTest_binary_operation_56 {
    /** @var ?string $a */
    $a = null;
    $a !== null ? 1 : throw new \RuntimeException();
    $afterElseThrows = $a;

    /** @var ?string $b */
    $b = null;
    isset($b) ? 1 : throw new \RuntimeException();
    $afterIsset = $b;

    /** @var ?string $c */
    $c = null;
    $c === null ? throw new \RuntimeException() : 1;
    $afterIfThrows = $c;

    assertType('string', $afterElseThrows);
    assertType('string', $afterIsset);
    assertType('string', $afterIfThrows);
}

// Test: coalesceWithThrowNarrowsAnArrayOffsetAndACallArgument
// Requires PHP 8.0
namespace PsalmTest_binary_operation_57 {
    /** @var array{k?: string} $arr */
    $arr = [];
    $arr["k"] ?? throw new \RuntimeException();
    $offset = $arr["k"];

    /** @var ?int $n */
    $n = null;
    $length = abs($n ?? throw new \RuntimeException());
    $afterCall = $n;

    assertType('string', $offset);
    assertType('int', $afterCall);
}

// Test: ternaryWithAThrowingBranchKeepsTheAssignmentOfTheOtherBranch
// Requires PHP 8.0
namespace PsalmTest_binary_operation_58 {
    /** @var bool $flag */
    $flag = true;
    $flag ? ($made = 5) : throw new \RuntimeException();
    $afterAssignment = $made;

    assertType('5', $afterAssignment);
}

// Test: elvisWithThrowNarrowsByTheTypeCheck
// Requires PHP 8.0
namespace PsalmTest_binary_operation_59 {
    /** @var mixed $n */
    $n = 1;
    is_numeric($n) ?: throw new \RuntimeException();
    $afterElvis = $n;

    assertType('numeric', $afterElvis);
}

// Test: ternaryWithoutAThrowingBranchKeepsTheOriginalType
// Requires PHP 8.0
namespace PsalmTest_binary_operation_60 {
    /** @var ?string $a */
    $a = null;
    $a !== null ? 1 : 2;
    $unchanged = $a;

    assertType('null|string', $unchanged);
}

// Test: coalesceOnSeveralCallsOfOneExpressionKeepsTheirOwnTypes
namespace PsalmTest_binary_operation_61 {
    function getInt(): ?int {
        return null;
    }

    function getString(): ?string {
        return null;
    }

    $a = getInt() ?? getString() ?? 1.5;
    $b = [getInt() ?? "x", getString() ?? 2];

    assertType('float(1.5)|int|string', $a); // SKIP: PHPantom gives `int|string|1.5`
    assertType('list{\'x\'|int, 2|string}', $b);
}

// Test: concatMixedWithPossiblyEmptyStringReturnsString
namespace PsalmTest_binary_operation_62 {
    /** @var mixed $m */
    $m = 1;
    /** @var string $s */
    $s = "";

    $a = $s . $m;
    $b = "" . $m;
    $c = $m . $m;

    assertType('string', $a);
    assertType('string', $b);
    assertType('string', $c);
}

// Test: bitwiseOperationsOfIntRanges
namespace PsalmTest_binary_operation_63 {
    $flags = rand(0, 1) | (rand(0, 1) << 1);
    $or = rand(0, 5) | rand(2, 9);
    $xor = rand(0, 5) ^ rand(2, 9);
    $and = rand(0, 5) & rand(2, 9);
    $shift = rand(0, 5) << rand(2, 9);
    $bit = rand(0, 1) | rand(0, 1);
    $negativeOr = rand(-3, 5) | rand(2, 9);
    $negativeShift = rand(-3, 5) << rand(0, 2);
    $negativeShiftBy = rand(0, 5) << rand(-3, 2);

    assertType('int', $negativeOr); // SKIP: PHPantom gives `-3|-2|-1|2|3|4|5|6|7|8|9|10|11|12|13`
    assertType('int', $negativeShift); // SKIP: PHPantom gives `-12|-8|-6|-4|-3|-2|-1|0|1|2|3|4|5|6|8|10|12|16|20`
    assertType('int', $negativeShiftBy);
}

// Test: bitwiseAndWithANonNegativeOperandIsBoundedByIt
namespace PsalmTest_binary_operation_64 {
    function getInt(): int {
        return 1;
    }
    $i = getInt();
    $low = $i & 0x0F;
    $lowLeft = 0x0F & $i;
    $zero = $i & 0;
    $negativeRange = rand(-5, 3) & 6;
    /** @var int<0, max> $u */
    $u = 5;
    $unbounded = $i & $u;
    $negative = $i & -1;
    $mixedSigns = $i & rand(-5, 3);
    $byRange = $i & rand(0, 7);

    assertType('0', $zero); // SKIP: PHPantom gives `int`
    assertType('int', $negative);
    assertType('int', $mixedSigns);
}

// Test: bitwiseAndMaskedOperandsMultiplicationOverflow
namespace PsalmTest_binary_operation_65 {
    function getInt(): int {
        return 1;
    }
    $i = getInt();
    $j = getInt();
    $r = ($i & 0xFFFFFFFF) * ($j & 0xFFFFFFFF);
    $byLiteral = ($i & 0xFFFFFFFFFFFF) * 1000000;
    $fits = ($i & 0xFF) * ($j & 0xFF);
    /** @var int<-4294967295, 4294967295> $s */
    $s = 1;
    $bothSigns = $s * ($j & 0xFFFFFFFF);
    /** @var int<-4294967295, 1> $n */
    $n = 1;
    $onlyMinOverflows = $n * ($j & 0xFFFFFFFF);

    assertType('int', $bothSigns);
}

// Test: bitwiseOperationsOfUnboundedIntRanges
namespace PsalmTest_binary_operation_66 {
    /** @var int<0, max> $u */
    $u = 5;
    $andRight = $u & rand(0, 5);
    $andLeft = rand(0, 5) & $u;
    $andBoth = $u & $u;
    $orLeft = $u | rand(0, 5);
    $orRight = rand(0, 5) | $u;
    $xor = $u ^ rand(0, 5);
    $shiftLeft = $u << rand(0, 2);
    $shiftBy = rand(0, 2) << $u;

    assertType('int', $orLeft);
    assertType('int', $orRight);
    assertType('int', $xor);
    assertType('int', $shiftLeft);
    assertType('int', $shiftBy);
}

// Test: bitwiseOperationsOfIntRangesNearTheIntegerLimits
namespace PsalmTest_binary_operation_67 {
    $fits = rand(0, 1) << rand(60, 62);
    $overflows = rand(0, 3) << rand(60, 62);
    $shiftedOut = rand(0, 1) << rand(60, 63);
    $edge = rand(0, 4611686018427387903) << rand(0, 1);
    $overEdge = rand(0, 4611686018427387904) << rand(0, 1);
    $sixtyTwoBits = rand(0, 4611686018427387903) | rand(0, 1);
    $sixtyThreeBits = rand(0, 4611686018427387904) | rand(0, 1);

    assertType('int', $overflows); // SKIP: PHPantom gives `-9223372036854775808|-4611686018427387904|0|1152921504606846976|2305843009213693952|3458764513820540928|4611686018427387904|6917529027641081856`
    assertType('int', $shiftedOut); // SKIP: PHPantom gives `-9223372036854775808|0|1152921504606846976|2305843009213693952|4611686018427387904`
    assertType('int', $overEdge);
}

// Test: stringLengthCallsThatDoNotMeasureTheirFirstArgument
namespace PsalmTest_binary_operation_68 {
    /** @var string $s */
    $s = getenv("X");
    /** @var string $enc */
    $enc = getenv("Y");
    /** @var array{string} $parts */
    $parts = ["a"];

    $a = mb_strlen(encoding: $enc, str: $s) > 0 ? $enc : "x";
    $b = strlen(...$parts) > 0 ? $parts : ["x"];
    $c = strlen(...) > 0;

    assertType('list{string}', $b);
    assertType('bool', $c);
}

// Test: stringLengthComparisonsThatKeepAPossiblyEmptyString
namespace PsalmTest_binary_operation_69 {
    /** @var string $s */
    $s = getenv("X");
    /** @var int $n */
    $n = 1;

    $a = strlen($s) >= 0 ? $s : "x";
    $b = strlen($s) < 2 ? $s : "x";
    $c = strlen($s) !== 1 ? $s : "x";
    $d = strlen($s) <= 3 ? $s : "x";
    $e = strlen($s) > $n ? $s : "x";
    $f = strlen($s) > -1 ? $s : "x";
    $g = strlen(trim($s)) > 0 ? $s : "x";
    $h = count([$s]) > 0 ? $s : "x";
    $j = strlen($s) > 4 ? "x" : $s;
    $l = strlen($s) === 3 ? "x" : $s;
    $m = 3 == strlen($s) ? "x" : $s;
    $o = strlen($s) >= 2 ? "x" : $s;
    $t = strlen($s) == 1 ? "x" : $s;

    assertType('string', $a);
    assertType('string', $b);
    assertType('string', $c);
    assertType('string', $d);
    assertType('string', $e);
    assertType('string', $f);
    assertType('string', $g);
    assertType('string', $h);
    assertType('string', $j);
    assertType('string', $l);
    assertType('string', $m);
    assertType('string', $o);
    assertType('string', $t);
}

// Test: stringLengthOfZeroAssertsAnEmptyString
namespace PsalmTest_binary_operation_70 {
    /** @var string $s */
    $s = getenv("X");

    $a = strlen($s) === 0 ? $s : "x";
    $b = strlen($s) === 0 ? "x" : $s;
    $c = strlen($s) == 0 ? "x" : $s;
    $d = strlen($s) <= 0 ? "x" : $s;
    $e = strlen($s) < 1 ? "x" : $s;
    $f = 0 === strlen($s) ? "x" : $s;
    $g = 1 > strlen($s) ? "x" : $s;
    $h = 0 >= strlen($s) ? "x" : $s;
    $i = mb_strlen($s) === 0 ? "x" : $s;
    $j = strlen($s) !== 0 ? "x" : $s;
    $k = strlen($s) <= 0 ? $s : "x";
    $l = strlen($s) < 1 ? $s : "x";

    assertType('\'\'|\'x\'', $a);
    assertType('\'\'|\'x\'', $j);
    assertType('\'\'|\'x\'', $k);
    assertType('\'\'|\'x\'', $l);
}
