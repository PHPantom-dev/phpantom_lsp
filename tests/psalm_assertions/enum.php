<?php
// Source: Psalm EnumTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: classStringOfAnEnumCaseIsTheClassStringOfTheEnum
// Requires PHP 8.1
namespace PsalmTest_enum_1 {
    enum Suit {
        case Hearts;
        case Spades;
    }

    /** @param class-string<Suit> $class */
    function takes(string $class): void {}

    $from_function = get_class(Suit::Hearts);
    $case = Suit::Hearts;
    $from_keyword = $case::class;
    $either = rand(0, 1) ? Suit::Hearts : Suit::Spades;
    $of_either = get_class($either);

    takes($from_function);
    takes($from_keyword);
    takes($of_either);

    assertType('class-string<Suit>', $from_function);
    assertType('class-string<Suit>', $from_keyword);
    assertType('class-string<Suit>', $of_either);
}

// Test: getClassOfAnEnumCaseVariableBindsTheEnumToAClassStringTemplate
// Requires PHP 8.1
namespace PsalmTest_enum_2 {
    enum Suit {
        case Hearts;
    }

    enum Zone {
        case One;
    }

    enum Area {
        case One;
    }

    /**
     * @template T of object
     * @param class-string<T> $c
     * @return T|null
     */
    function find(string $c): ?object {
        return null;
    }

    $case = Suit::Hearts;
    $from_variable = find(get_class($case));
    $from_case = find(get_class(Suit::Hearts));
    $zone_first = rand(0, 1) ? Zone::One : Area::One;
    $of_zone_first = get_class($zone_first);
    $area_first = rand(0, 1) ? Area::One : Zone::One;
    $of_area_first = get_class($area_first);

    assertType('Suit|null', $from_variable);
    assertType('Suit|null', $from_case);
    assertType('class-string<Area|Zone>', $of_zone_first);
    assertType('class-string<Area|Zone>', $of_area_first);
}

// Test: enumCaseWithInvokeIsCallable
// Requires PHP 8.1
namespace PsalmTest_enum_3 {
    /**
     * @param callable(int): int $operation
     */
    function apply(callable $operation, int $value): int {
        return $operation($value);
    }

    enum Operation {
        case Increment;

        public function __invoke(int $value): int {
            return $value + 1;
        }
    }

    $applied = apply(Operation::Increment, 1);
    $called = (Operation::Increment)(1);

    assertType('int', $called);
}

// Test: casesOfAnEnumString
// Requires PHP 8.1
namespace PsalmTest_enum_4 {
    /** @param enum-string $string */
    function listCases(string $string): void {
        $cases = $string::cases();
        assertType('list<UnitEnum>', $cases);
    }

}

// Test: enumPropertiesOfNullableAndUnionedEnums
// Requires PHP 8.1
namespace PsalmTest_enum_5 {
    enum Letter: string {
        case A = 'a';
        case B = 'b';
    }

    enum Digit: string {
        case One = '1';
    }

    function nullable(?Letter $letter): void {
        $value = $letter->value ?? 'none';
        $name = $letter->name ?? 'none';
        if (isset($letter->value)) {
            echo $letter->value;
        }
        echo $value, $name;
    }

    function viaInterface(?\BackedEnum $enum): void {
        echo $enum->value ?? 'none';
        echo $enum->name ?? 'none';
    }

    /** @var Letter|Digit $either */
    $either = Digit::One;
    $value = $either->value;
    $name = $either->name;

    /** @var Letter|Digit|null $maybe */
    $maybe = null;
    $maybeValue = $maybe->value ?? 'none';

    assertType('\'1\'|\'a\'|\'b\'', $value);
    assertType('\'A\'|\'B\'|\'One\'', $name);
    assertType('\'1\'|\'a\'|\'b\'|\'none\'', $maybeValue);
}

// Test: enumInterfaceMethodRetainsDocumentaryReturn
// Requires PHP 8.1
namespace PsalmTest_enum_6 {
    enum Status: string implements \JsonSerializable {
        case Open = "o";
        /** @return array{status: string} */
        public function jsonSerialize(): array {
            return ["status" => $this->value];
        }
    }
    $serialized = Status::Open->jsonSerialize();

    assertType('array{status: string}', $serialized);
}

// Test: namePropertyFromOutside
// Requires PHP 8.1
namespace PsalmTest_enum_7 {
    enum Status
    {
        case DRAFT;
        case PUBLISHED;
        case ARCHIVED;
    }
    $a = Status::DRAFT->name;

    assertType('\'DRAFT\'', $a);
}

// Test: constantOfAVariableEnumClassString
// Requires PHP 8.1
namespace PsalmTest_enum_8 {
    enum A { const C = 3; }
    $e = A::class;
    $_z = $e::C;

    assertType('3', $_z);
}

// Test: constantOfAVariableEnumInstance
// Requires PHP 8.1
namespace PsalmTest_enum_9 {
    enum A {
        const C = 3;
        case AA;
    }
    $e = A::AA;
    $_z = $e::C;

    assertType('3', $_z);
}

// Test: casesOnEnumWithNoCasesReturnEmptyArray
// Requires PHP 8.1
namespace PsalmTest_enum_10 {
    enum Status: int {}
    $_z = Status::cases();

    assertType('array<never, never>', $_z);
}

// Test: EnumCollapsing
// Requires PHP 8.1
namespace PsalmTest_enum_11 {
    enum Code: int
    {
        case Ok = 0;
        case Fatal = 1;
    }

    function foo(): int|Code|null
    {
        return null;
    }

    $code = foo();
    if(!isset($code)){
        $code = Code::Ok;
    }

    assertType('Code|int', $code);
}

// Test: EnumCaseReconciliation
// Requires PHP 8.1
namespace PsalmTest_enum_12 {
    enum Code: int
    {
        case Ok = 0;
        case Fatal = 1;
    }

    function foo(): Code|null
    {
        return null;
    }

    $code = foo();
    $code1 = null;
    $code2 = null;
    if($code instanceof Code){
        $code1 = $code;
    }
    if(!$code instanceof Code){
        $code2 = $code;
    }

    assertType('Code|null', $code1);
    assertType('null', $code2);
}

// Test: methodInheritanceByInterfaces
// Requires PHP 8.1
namespace PsalmTest_enum_13 {
    interface I extends \BackedEnum {}
    /** @var I $i */
    $a = $i::cases();
    $b = $i::from(1);
    $c = $i::tryFrom(2);

    assertType('list<I>', $a);
    assertType('I', $b);
    assertType('I|null', $c);
}

// Test: valueOfBackedEnum
// Requires PHP 8.1
namespace PsalmTest_enum_14 {
    enum StringEnum: string {
        case FOO = 'foo';
        case BAR = 'bar';
    }

    enum IntEnum: int {
        case FOO = 1;
        case BAR = 2;
    }

    /** @var value-of<StringEnum::FOO> $string */
    $string = '';
    /** @var value-of<StringEnum::*> $anyString */
    $anyString = '';

    /** @var value-of<IntEnum::FOO> $int */
    $int = 0;
    /** @var value-of<IntEnum::*> $anyInt */
    $anyInt = 0;

    assertType('\'foo\'', $string);
    assertType('\'bar\'|\'foo\'', $anyString); // SKIP: PHPantom gives `value-of<PsalmTest_enum_14\StringEnum::*>`
    assertType('1', $int);
    assertType('1|2', $anyInt); // SKIP: PHPantom gives `value-of<PsalmTest_enum_14\IntEnum::*>`
}

// Test: nameTypeOnKnownCases
// Requires PHP 8.1
namespace PsalmTest_enum_15 {
    enum Transport: string {
        case CAR = 'car';
        case BIKE = 'bike';
        case BOAT = 'boat';
    }

    $val = Transport::from(uniqid());
    $_name = $val->name;

    assertType('\'BIKE\'|\'BOAT\'|\'CAR\'', $_name);
}

// Test: nameTypeOnUnknownCases
// Requires PHP 8.1
namespace PsalmTest_enum_16 {
    enum Transport: string {
        case CAR = 'car';
        case BIKE = 'bike';
        case BOAT = 'boat';
    }

    function f(Transport $e): void {
        $_name = $e->name;
        assertType('\'BIKE\'|\'BOAT\'|\'CAR\'', $_name);
    }

}

// Test: enumCaseValueFromAnnotatedIntConstant
// Requires PHP 8.1
namespace PsalmTest_enum_17 {
    enum EnumValue: int
    {
        /** @var int */
        public const V_1 = 1;
        public const V_2 = 2;

        case FIRST_VALUE = self::V_1;
        case SECOND_VALUE = self::V_2;
    }

    $a = EnumValue::FIRST_VALUE->value;

    assertType('int', $a);
}
