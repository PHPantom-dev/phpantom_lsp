<?php
// Source: Psalm Template/ConditionalReturnTypeTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: conditionalReturnTypeSimple
namespace PsalmTest_template_conditional_return_type_1 {
    class A {
        /** @var array<string, string> */
        private array $itemAttr = [];

        /**
         * @template T as ?string
         * @param T $name
         * @return string|string[]
         * @psalm-return (T is string ? string : array<string, string>)
         */
        public function getAttribute(?string $name, string $default = "")
        {
            if (null === $name) {
                return $this->itemAttr;
            }
            return isset($this->itemAttr[$name]) ? $this->itemAttr[$name] : $default;
        }
    }

    $a = (new A)->getAttribute("colour", "red"); // typed as string
    $b = (new A)->getAttribute(null); // typed as array<string, string>
    /** @psalm-suppress MixedArgument */
    $c = (new A)->getAttribute($GLOBALS["foo"]); // typed as string|array<string, string>

    assertType('string', $a);
    assertType('array<string, string>', $b);
    assertType('array<string, string>|string', $c);
}

// Test: userlandAddition
namespace PsalmTest_template_conditional_return_type_2 {
    /**
     * @template T as int|float
     * @param T $a
     * @param T $b
     * @return int|float
     * @psalm-return (T is int ? int : float)
     */
    function add($a, $b) {
        return $a + $b;
    }

    $int = add(3, 5);
    $float1 = add(2.5, 3);
    $float2 = add(2.7, 3.1);
    $float3 = add(3, 3.5);
    /** @psalm-suppress PossiblyNullArgument */
    $int = add(rand(0, 1) ? null : 1, 1);

    assertType('int', $int);
    assertType('float|int', $float1);
    assertType('float', $float2);
    assertType('float|int', $float3);
}

// Test: possiblyNullArgumentStillMatchesType
namespace PsalmTest_template_conditional_return_type_3 {
    /**
     * @template T as int|float
     * @param T $a
     * @param T $b
     * @return int|float
     * @psalm-return (T is int ? int : float)
     */
    function add($a, $b) {
        return $a + $b;
    }

    /** @psalm-suppress PossiblyNullArgument */
    $int = add(rand(0, 1) ? null : 1, 4);

    assertType('int', $int);
}

// Test: nestedClassConstantConditionalComparison
namespace PsalmTest_template_conditional_return_type_4 {
    class A {
        const TYPE_STRING = 0;
        const TYPE_INT = 1;

        /**
         * @template T as int
         * @param T $i
         * @psalm-return (
         *     T is self::TYPE_STRING
         *     ? string
         *     : (T is self::TYPE_INT ? int : bool)
         * )
         */
        public static function getDifferentType(int $i) {
            if ($i === self::TYPE_STRING) {
                return "hello";
            }

            if ($i === self::TYPE_INT) {
                return 5;
            }

            return true;
        }
    }

    $string = A::getDifferentType(0);
    $int = A::getDifferentType(1);
    $bool = A::getDifferentType(4);
    $string2 = (new A)->getDifferentType(0);
    $int2 = (new A)->getDifferentType(1);
    $bool2 = (new A)->getDifferentType(4);

    assertType('string', $string);
    assertType('int', $int);
    assertType('bool', $bool);
    assertType('string', $string2);
    assertType('int', $int2);
    assertType('bool', $bool2);
}

// Test: refineTypeInConditionalWithString
namespace PsalmTest_template_conditional_return_type_5 {
    /**
     * @template TInput
     *
     * @param TInput $input
     *
     * @return (TInput is string ? TInput : 'hello')
     */
    function foobaz($input): string {
        if (is_string($input)) {
            return $input;
        }

        return "hello";
    }

    $a = foobaz("boop");
    $b = foobaz(4);

    // PHPantom keeps the literal values Psalm's assertion widens to their base type.
    assertType('"boop"', $a);
    assertType('\'hello\'', $b);
}

// Test: refineTypeInConditionalWithClassName
namespace PsalmTest_template_conditional_return_type_6 {
    class A {}
    class AChild extends A {}
    class B {}

    /**
     * @template TInput as object
     *
     * @param TInput $input
     *
     * @return (TInput is A ? TInput : A)
     */
    function foobaz(object $input): A {
        if ($input instanceof A) {
            return $input;
        }

        return new A();
    }

    $a = foobaz(new AChild());
    $b = foobaz(new B());

    assertType('AChild', $a);
    assertType('A', $b);
}

// Test: promiseConditional
namespace PsalmTest_template_conditional_return_type_7 {
    /**
     * @template T
     */
    class Promise {
        /** @var T */
        private $t;

        /** @param T $t */
        public function __construct($t) {
            $this->t = $t;
        }
    }

    /**
     * @template T
     * @extends Promise<T>
     */
    class Success extends Promise {}

    /**
     * @template TReturn
     * @template TPromise
     *
     * @template T as Promise<TPromise>|TReturn
     *
     * @param callable(): T $callback
     *
     * @return Promise
     * @psalm-return (T is Promise ? Promise<TPromise> : Promise<TReturn>)
     */
    function call(callable $callback): Promise {
        $result = $callback();

        if ($result instanceof Promise) {
            return $result;
        }

        return new Promise($result);
    }

    $ret_int_promise = function (): Promise {
        return new Success(9);
    };

    $c1 = call($ret_int_promise);

    $c2 = call(function (): int {
        return 42;
    });

    assertType('Promise<int>', $c1);
    assertType('Promise<int>', $c2);
}

// Test: conditionalOnArgCount
namespace PsalmTest_template_conditional_return_type_8 {
    /**
     * @return (func_num_args() is 0 ? false : string)
     */
    function zeroArgsFalseOneArgString(string $s = "") {
        if (func_num_args() === 0) {
            return false;
        }

        return $s;
    }

    $a = zeroArgsFalseOneArgString();
    $b = zeroArgsFalseOneArgString("");
    $c = zeroArgsFalseOneArgString("hello");

    assertType('string', $b);
    assertType('string', $c);
}

// Test: stringOrClassStringT
namespace PsalmTest_template_conditional_return_type_9 {
    class A {}

    /**
     * @template T
     * @param literal-string|class-string<T> $name
     * @return ($name is class-string ? T : mixed)
     */
    function get(string $name) {
        return;
    }

    $lowercase_a = "a";

    /** @var class-string $class_string */
    $class_string = "b";

    /** @psalm-suppress MixedAssignment */
    $expect_mixed = get($lowercase_a);
    $expect_object = get($class_string);

    $expect_a_object = get(A::class);

    /** @psalm-suppress MixedAssignment */
    $expect_mixed_from_literal = get("LiteralDirect");

    assertType('mixed', $expect_mixed);
    assertType('object', $expect_object);
    assertType('A', $expect_a_object);
    assertType('mixed', $expect_mixed_from_literal);
}

// Test: returnTypeBasedOnPhpVersionId
// Requires PHP 7.2
namespace PsalmTest_template_conditional_return_type_10 {
    /**
     * @psalm-return (PHP_VERSION_ID is int<70300, max> ? string : int)
     */
    function getSomething()
    {
        return mt_rand(1, 10) > 5 ? "a value" : 42;
    }

    /**
     * @psalm-return (PHP_VERSION_ID is int<70100, max> ? string : int)
     */
    function getSomethingElse()
    {
        return mt_rand(1, 10) > 5 ? "a value" : 42;
    }

    $something = getSomething();
    $somethingElse = getSomethingElse();

    // Psalm runs this case as PHP 7.2; at PHP 8.5 `PHP_VERSION_ID` is above 70300.
    assertType('string', $something);
    assertType('string', $somethingElse);
}

// Test: ineritedreturnTypeBasedOnPhpVersionId
// Requires PHP 7.2
namespace PsalmTest_template_conditional_return_type_11 {
    class A {
    /**
     * @psalm-return (PHP_VERSION_ID is int<70300, max> ? string : int)
     */
    function getSomething()
    {
        return mt_rand(1, 10) > 5 ? "a value" : 42;
    }

    /**
     * @psalm-return (PHP_VERSION_ID is int<70100, max> ? string : int)
     */
    function getSomethingElse()
    {
        return mt_rand(1, 10) > 5 ? "a value" : 42;
    }
    }

    class B extends A {}

    $class = new B();
    $something = $class->getSomething();
    $somethingElse = $class->getSomethingElse();

    // Psalm runs this case as PHP 7.2; at PHP 8.5 `PHP_VERSION_ID` is above 70300.
    assertType('string', $something);
    assertType('string', $somethingElse);
}

// Test: nonEmptyLiteralString
namespace PsalmTest_template_conditional_return_type_12 {
    /**
     * @param literal-string $string
     * @psalm-return ($string is non-empty-literal-string ? string : int)
     */
    function getSomething(string $string)
    {
        if (!$string) {
            return 1;
        }

        return "";
    }

    /** @var literal-string $literalString */
    $literalString;
    $something = getSomething($literalString);
    /** @var non-empty-literal-string $nonEmptyliteralString */
    $nonEmptyliteralString;
    $something2 = getSomething($nonEmptyliteralString);

    assertType('int|string', $something);
    assertType('string', $something2);
}

// Test: lowercaseStringIsNotNonEmptyWithUnion
namespace PsalmTest_template_conditional_return_type_13 {
    /**
     * @param string|int $stringOrInt
     * @psalm-return ($stringOrInt is (non-empty-string)|int ? string : int)
     */
    function getSomething($stringOrInt)
    {
        if (!$stringOrInt) {
            return 1;
        }
        return "";
    }
    /** @var string $string */
    $string;
    $something = getSomething($string);
    /** @var non-empty-string $nonEmptyString */
    $nonEmptyString;
    $something2 = getSomething($nonEmptyString);

    assertType('int|string', $something);
    assertType('string', $something2);
}

// Test: literalStringIsNotNonEmpty
namespace PsalmTest_template_conditional_return_type_14 {
    /**
     * @param literal-string $literalString
     * @psalm-return ($literalString is non-empty-string ? string : int)
     */
    function getSomething(string $literalString)
    {
        if (!$literalString) {
            return 1;
        }
        return "";
    }
    /** @var literal-string $literalString */
    $literalString;
    $something = getSomething($literalString);
    /** @var non-empty-literal-string $nonEmptyliteralString */
    $nonEmptyliteralString;
    $something2 = getSomething($nonEmptyliteralString);

    assertType('int|string', $something);
    assertType('string', $something2);
}

// Test: literalStringIsNotNonEmptyWithUnion
namespace PsalmTest_template_conditional_return_type_15 {
    /**
     * @param literal-string|int $literalStringOrInt
     * @psalm-return ($literalStringOrInt is non-empty-string|int ? string : int)
     */
    function getSomething($literalStringOrInt)
    {
        if (!$literalStringOrInt) {
            return 1;
        }
        return "";
    }
    /** @var literal-string $literalString */
    $literalString;
    $something = getSomething($literalString);
    /** @var non-empty-literal-string $nonEmptyliteralString */
    $nonEmptyliteralString;
    $something2 = getSomething($nonEmptyliteralString);

    assertType('int|string', $something);
    assertType('string', $something2);
}

// Test: lowercaseStringAndNotEmpty
namespace PsalmTest_template_conditional_return_type_16 {
    /**
     * @param lowercase-string $string
     * @psalm-return ($string is non-empty-string ? string : int)
     */
    function lowercaseIsNonEmpty($string)
    {
        if (!$string) {
            return 1;
        }
        return "";
    }
    /**
     * @param lowercase-string $string
     * @psalm-return ($string is non-empty-lowercase-string ? string : int)
     */
    function lowercaseIsNonEmptyLowercase($string)
    {
        if (!$string) {
            return 1;
        }
        return "";
    }

    /** @var lowercase-string $lowercaseString */
    $lowercaseString;
    /** @var non-empty-lowercase-string $nonEmptyLowercaseString */
    $nonEmptyLowercaseString;

    $lowercaseString1 = lowercaseIsNonEmpty($lowercaseString);
    $lowercaseString2 = lowercaseIsNonEmptyLowercase($lowercaseString);

    $nonEmptyLowercaseString1 = lowercaseIsNonEmpty($nonEmptyLowercaseString);
    $nonEmptyLowercaseString2 = lowercaseIsNonEmptyLowercase($nonEmptyLowercaseString);

    assertType('int|string', $lowercaseString1);
    assertType('int|string', $lowercaseString2);
    assertType('string', $nonEmptyLowercaseString1);
    assertType('string', $nonEmptyLowercaseString2);
}

// Test: conditionalOnAnArrayOfOtherKeysTakesTheElseBranch
namespace PsalmTest_template_conditional_return_type_17 {
    /**
     * @template T
     * @param T $t
     * @return (T is list<int> ? "list" : "other")
     */
    function kind($t) {
        throw new \Exception();
    }

    /** @return array<string, int> */
    function map(): array {
        return [];
    }

    $k = kind(map());

    assertType('\'other\'', $k);
}

// Test: unionOfConditionalsOnTheSameTemplateKeepsBoth
namespace PsalmTest_template_conditional_return_type_18 {
    /**
     * @template T
     * @param T $value
     * @return (T is int ? string : bool)|(T is string ? int : float)
     */
    function f($value) {
        throw new \Exception();
    }

    $a = f("a");

    assertType('bool|int', $a);
}

// Test: conditionalReturnOnAnArgumentWithoutTypeTakesBothBranches
// Requires PHP 8.0
namespace PsalmTest_template_conditional_return_type_19 {
    /** @return ($value is object ? true : false) */
    function isObjectValue(mixed $value): bool {
        return is_object($value);
    }

    /**
     * @template T
     * @param T $v
     * @return list<T>
     */
    function wrap($v): array {
        return [$v];
    }

    function getCountable(): \Countable {
        throw new \Exception();
    }

    /**
     * @template T
     * @param list<T> $list
     * @return list<T>
     */
    function same(array $list): array {
        return $list;
    }

    /**
     * @template T
     * @param T ...$values
     * @return list<T>
     */
    function variadic(...$values): array {
        return array_values($values);
    }

    $c = getCountable();
    $inline = isObjectValue($c->missing());
    $wrapped = wrap($c->missing());
    $nested = same($c->missing());
    $unpacked = variadic($c->missing());

    assertType('bool', $inline);
    assertType('list<mixed>', $wrapped);
    assertType('list<mixed>', $nested);
    assertType('list<mixed>', $unpacked);
}

// Test: argumentWithoutTypeKeepsTheClassTemplateOfTheObject
// Requires PHP 8.0
namespace PsalmTest_template_conditional_return_type_20 {
    /** @template T */
    final class Box {
        /** @param T $v */
        public function __construct(public mixed $v) {}

        /**
         * @param T $v
         * @return Box<T>
         */
        public function with(mixed $v): Box {
            return new Box($v);
        }

        /**
         * @param list<T> $v
         * @return Box<T>
         */
        public function withList(array $v): Box {
            return $this;
        }
    }

    function getCountable(): \Countable {
        throw new \Exception();
    }

    /** @var Box<int> $bi */
    $bi = new Box(1);
    $b = $bi->with(getCountable()->missing());
    $l = $bi->withList(getCountable()->missing());

    assertType('Box<int>', $b);
    assertType('Box<int>', $l);
}

// Test: conditionalReturnTypeOnNonEmptyMixedTakesTheElseBranchOfAFalsyCondition
namespace PsalmTest_template_conditional_return_type_21 {
    /**
     * @param mixed $arg
     * @return ($arg is false ? string|false : int)
     */
    function bar($arg) {
        /** @var string|false|int $result */
        $result = $arg;

        return $result;
    }

    /** @var mixed $foo */
    if (empty($foo)) {
        exit;
    }

    $result = bar($foo);

    assertType('int', $result);
}

// Test: conditionalReturnTypeOnNonEmptyMixedKeepsBothBranchesOfATruthyCondition
namespace PsalmTest_template_conditional_return_type_22 {
    /**
     * @param mixed $arg
     * @return ($arg is string ? string : int)
     */
    function bar($arg) { throw new \Exception(); }

    /** @var mixed $foo */
    if (empty($foo)) {
        exit;
    }

    $result = bar($foo);

    assertType('int|string', $result);
}

// Test: conditionalReturnTypeWithNullableBranches
namespace PsalmTest_template_conditional_return_type_23 {
    /**
     * @return ($format is "U" ? ?int : ?string)
     */
    function formatDate(string $format) {
        if ($format === "") {
            return null;
        }
        return $format === "U" ? time() : date($format);
    }

    $a = formatDate("U");
    $b = formatDate("Y-m-d");

    assertType('int|null', $a);
    assertType('null|string', $b);
}

// Test: conditionalReturnTypeOnValueOfTemplate
namespace PsalmTest_template_conditional_return_type_24 {
    /**
     * @template T of array
     * @param T $input
     * @return array<key-of<T>, (value-of<T> is string ? non-empty-string : value-of<T>)>
     */
    function quote(array $input): array {
        throw new \RuntimeException();
    }

    /** @param array{a: "x", b: int} $x */
    function f(array $x): array {
        return quote($x);
    }

    $a = quote(["a" => "x", "b" => 1]);
    $b = quote(["a" => 1, "b" => 2]);

    assertType('array<\'a\'|\'b\', 1|2>', $b);
}

// Test: conditionalReturnTypeOnCandidateOverlappingTheCondition
namespace PsalmTest_template_conditional_return_type_25 {
    /**
     * @template T
     * @param T $value
     * @return (T is non-empty-string ? "A" : "B")
     */
    function kind($value): string {
        return is_string($value) && $value !== "" ? "A" : "B";
    }

    /**
     * @template T of array
     * @param T $input
     * @return (value-of<T> is non-empty-string ? "A" : "B")
     */
    function valueKind(array $input): string {
        throw new \RuntimeException();
    }

    /** @var string|int */
    $string_or_int = 1;
    /** @var list<string|int> */
    $list = [];
    $a = kind($string_or_int);
    $b = kind(1);
    $c = kind("x");
    $d = valueKind($list);

    assertType('\'A\'|\'B\'', $a);
    assertType('\'B\'', $b);
    assertType('\'A\'', $c);
    assertType('\'A\'|\'B\'', $d);
}

// Test: conditionalReturnTypeOnArrayThatMayBeEmpty
namespace PsalmTest_template_conditional_return_type_26 {
    /**
     * @template T of array<string, int>
     * @param T $x
     * @return (T is non-empty-array ? "ne" : "e")
     */
    function emptiness(array $x): string {
        return $x ? "ne" : "e";
    }

    /**
     * @param mixed $mixed
     * @param array<string, int> $typed
     */
    function f($mixed, array $untyped, array $typed): void {
        /** @psalm-suppress MixedArgument */
        $a = emptiness($mixed);
        assertType('"e"|"ne"', $a);
        /** @psalm-suppress MixedArgumentTypeCoercion */
        $b = emptiness($untyped);
        assertType('"e"|"ne"', $b);
        $c = emptiness($typed);
        assertType('"e"|"ne"', $c);
        $d = emptiness(["a" => 1]);
        assertType('"ne"', $d);
    }

}

// Test: conditionalReturnTypeOnUnionSubjectWithNonEmptyArray
namespace PsalmTest_template_conditional_return_type_27 {
    /**
     * @param mixed $value
     * @return ($value is (bool|non-empty-array) ? false : ($value is array<never, never> ? true : bool))
     */
    function isBlank($value): bool {
        return $value === [];
    }

    /** @param array<string, int> $array */
    function f(array $array): void {
        $empty = isBlank([]);

        $nonEmpty = isBlank([1]);

        $bool = isBlank(true);

        $any = isBlank($array);
        assertType('bool', $any);
    }

}

// Test: conditionalReturnTypeOnIterableThatMayBeAnArray
namespace PsalmTest_template_conditional_return_type_28 {
    /**
     * @template T of iterable<mixed>
     * @param T $x
     * @return (T is array<array-key, mixed> ? "Y" : "N")
     */
    function isArray(iterable $x): string {
        return is_array($x) ? "Y" : "N";
    }

    /** @param mixed $mixed */
    function f($mixed, iterable $iterable): void {
        /** @psalm-suppress MixedArgument */
        $a = isArray($mixed);
        assertType('"N"|"Y"', $a); // SKIP: PHPantom gives `"Y"`
        $b = isArray($iterable);
        assertType('"N"|"Y"', $b); // SKIP: PHPantom gives `"Y"`
        $c = isArray([1]);
        assertType('"Y"', $c);
    }

}

// Test: nestedConditionalReturnResolution
namespace PsalmTest_template_conditional_return_type_29 {
    /**
     * @template T as int
     * @param T $i
     * @return (T is 1 ? string : (T is 2 ? int : (T is 3 ? float : bool)))
     */
    function h(int $i) {
        if ($i === 1) { return "x"; }
        if ($i === 2) { return 5; }
        if ($i === 3) { return 1.5; }
        return true;
    }

    /** @return float */
    function t3() { return h(3); }
    /** @return int */
    function t2() { return h(2); }
    /** @return string */
    function t1() { return h(1); }

    $one = t1();
    $two = t2();
    $three = t3();

    assertType('string', $one);
    assertType('int', $two);
    assertType('float', $three);
}

// Test: emptyConditionalSubjectMatchesFalsyValues
// Requires PHP 8.2
namespace PsalmTest_template_conditional_return_type_30 {
    /**
     * @template T
     * @param T $value
     * @return (T is empty ? "falsy" : "truthy")
     */
    function check(mixed $value): string {
        return $value ? "truthy" : "falsy";
    }

    /**
     * @template T
     * @param T $value
     * @return (T is empty ? T : never)
     */
    function onlyFalsy(mixed $value): mixed {
        return $value;
    }

    function getBool(): bool { return (bool) rand(0, 1); }
    function getString(): string { return (string) rand(0, 1); }
    function getInt(): int { return rand(0, 1); }
    function getFloat(): float { return rand(0, 1) / 2; }
    function getMixed(): mixed { return rand(0, 1); }
    function getNullableObject(): ?object { return null; }
    function getObject(): object { return new \stdClass(); }
    function getArray(): array { return []; }
    /** @return non-falsy-string */
    function getNonFalsyString(): string { return "a"; }

    $bool = check(getBool());
    $false = check(false);
    $true = check(true);
    $null = check(null);
    $zero = check(0);
    $one = check(1);
    $emptyString = check("");
    $zeroString = check("0");
    $string = check(getString());
    $int = check(getInt());
    $float = check(getFloat());
    $mixed = check(getMixed());
    $nullableObject = check(getNullableObject());
    $object = check(getObject());
    $emptyArray = check([]);
    $array = check(getArray());
    $nonFalsyString = check(getNonFalsyString());

    // the else branch is never, so the code after the call is reachable only for falsy arguments
    $onlyFalsyBool = onlyFalsy(getBool());
    $onlyFalsyNull = onlyFalsy(null);
    $onlyFalsyNullableObject = onlyFalsy(getNullableObject());

    assertType('\'falsy\'|\'truthy\'', $bool);
    assertType('\'falsy\'', $false);
    assertType('\'truthy\'', $true);
    assertType('\'falsy\'', $null);
    assertType('\'falsy\'', $zero);
    assertType('\'truthy\'', $one);
    assertType('\'falsy\'', $emptyString);
    assertType('\'falsy\'', $zeroString);
    assertType('\'falsy\'|\'truthy\'', $string);
    assertType('\'falsy\'|\'truthy\'', $int);
    assertType('\'falsy\'|\'truthy\'', $float);
    assertType('\'falsy\'|\'truthy\'', $mixed);
    assertType('\'falsy\'|\'truthy\'', $nullableObject);
    assertType('\'truthy\'', $object);
    assertType('\'falsy\'', $emptyArray);
    assertType('\'falsy\'|\'truthy\'', $array);
    assertType('\'truthy\'', $nonFalsyString);
    assertType('null', $onlyFalsyNull);
    assertType('null', $onlyFalsyNullableObject);
}

// Test: falsyConditionalInNamespaceAndNegated
// Requires PHP 8.2
namespace App {
    /**
     * @template T
     * @param T $value
     * @return (T is falsy ? "falsy" : "truthy")
     */
    function check(mixed $value): string {
        return $value ? "truthy" : "falsy";
    }

    /**
     * @template T
     * @param T $value
     * @return (T is not empty ? "truthy" : "falsy")
     */
    function checkNegated(mixed $value): string {
        return $value ? "truthy" : "falsy";
    }

    $zero = check(0);
    $one = check(1);
    $zeroNegated = checkNegated(0);
    $oneNegated = checkNegated(1);

    assertType('\'falsy\'', $zero); // SKIP: PHPantom gives `"truthy"`
    assertType('\'truthy\'', $one);
    assertType('\'falsy\'', $zeroNegated);
    assertType('\'truthy\'', $oneNegated);
}

// Test: conditionalOnAClassNamedFalsyIsNotTheFalsyKeyword
// Requires PHP 8.2
namespace PsalmTest_template_conditional_return_type_31 {
    final class falsy {}

    /**
     * @template T
     * @param T $value
     * @return (T is \falsy ? "class" : "other")
     */
    function check(mixed $value): string {
        return $value instanceof falsy ? "class" : "other";
    }

    $object = check(new falsy());
    $zero = check(0);

    assertType('\'class\'', $object); // SKIP: PHPantom gives `"class"|"other"`
    assertType('\'other\'', $zero);
}

// Test: conditionalOnAConstantOfAClassNamedFalsy
// Requires PHP 8.2
namespace PsalmTest_template_conditional_return_type_32 {
    final class falsy {
        public const VALUE = 1;
    }

    /**
     * @template T
     * @param T $value
     * @return (T is falsy::VALUE ? "match" : "other")
     */
    function check(mixed $value): string {
        return $value === falsy::VALUE ? "match" : "other";
    }

    $one = check(1);
    $zero = check(0);

    assertType('\'match\'', $one);
    assertType('\'other\'', $zero);
}

// Test: paramConditionalOnTypedCallableOfThisOrStatic
namespace PsalmTest_template_conditional_return_type_33 {
    final class Box {
        /**
         * @param (callable($this): mixed)|null $callback
         * @return ($callback is null ? int : $this)
         */
        public function tapThis(?callable $callback = null) {
            throw new \RuntimeException();
        }

        /**
         * @param (callable(static): mixed)|null $callback
         * @return ($callback is null ? int : static)
         */
        public static function tapStatic(?callable $callback = null) {
            throw new \RuntimeException();
        }
    }

    $box = new Box();
    $this_ = $box->tapThis(fn (Box $_b): int => 1);
    $null = $box->tapThis(null);
    $none = $box->tapThis();
    $instance = $box->tapStatic(fn (Box $_b): int => 1);
    $static = Box::tapStatic(fn (Box $_b): int => 1);
    $staticNone = Box::tapStatic();

    assertType('int', $null);
    assertType('int', $none);
    assertType('Box', $instance);
    assertType('Box', $static);
    assertType('int', $staticNone);
}

// Test: paramConditionalOnTypedCallableOfStaticOnSubclassReceiver
namespace PsalmTest_template_conditional_return_type_34 {
    class Base {
        /**
         * @param (callable($this): mixed)|null $callback
         * @return ($callback is null ? int : $this)
         */
        public function tap(?callable $callback = null) {
            throw new \RuntimeException();
        }

        /**
         * @param (callable(static): mixed)|null $callback
         * @return ($callback is null ? int : static)
         */
        public static function stap(?callable $callback = null) {
            throw new \RuntimeException();
        }
    }

    final class FinalChild extends Base {}

    class OpenChild extends Base {}

    function openChild(): OpenChild {
        return new OpenChild();
    }

    $final = (new FinalChild())->tap(fn (FinalChild $_x): int => 1);
    $finalByBase = (new FinalChild())->tap(fn (Base $_x): int => 1);
    $open = openChild()->tap(fn (OpenChild $_x): int => 1);
    $finalStatic = FinalChild::stap(fn (FinalChild $_x): int => 1);
    $openStatic = OpenChild::stap(fn (OpenChild $_x): int => 1);

    assertType('FinalChild', $final);
    assertType('FinalChild', $finalByBase);
    assertType('OpenChild', $open);
    assertType('FinalChild', $finalStatic);
    assertType('OpenChild', $openStatic);
}

// Test: paramConditionalOnTypedCallableOfThisKeepsTheTypeArgumentsOfTheReceiver
namespace PsalmTest_template_conditional_return_type_35 {
    /** @template T */
    class Coll {
        /**
         * @param (callable($this): mixed)|null $callback
         * @return ($callback is null ? int : $this)
         */
        public function tap(?callable $callback = null) {
            throw new \RuntimeException();
        }
    }

    /** @var Coll<int> */
    $coll = new Coll();
    $tapped = $coll->tap(fn (Coll $_c): int => 1);

    assertType('Coll<int>', $tapped);
}

// Test: paramConditionalOnStaticParam
namespace PsalmTest_template_conditional_return_type_36 {
    class Node {
        /**
         * @param static|null $other
         * @return ($other is null ? int : string)
         */
        public function cmp(?self $other = null) {
            throw new \RuntimeException();
        }

        /**
         * @param array<static>|null $others
         * @return ($others is null ? int : string)
         */
        public function cmpAll(?array $others = null) {
            throw new \RuntimeException();
        }
    }

    final class Leaf extends Node {}

    $leaf = new Leaf();
    $one = $leaf->cmp($leaf);
    $all = $leaf->cmpAll([$leaf]);
    $none = $leaf->cmp();
    $allNone = $leaf->cmpAll(null);

    assertType('string', $one);
    assertType('string', $all);
    assertType('int', $none);
    assertType('int', $allNone);
}

// Test: untypedClosureParamOfCallableOfStaticIsTheCalledClass
namespace PsalmTest_template_conditional_return_type_37 {
    class Base {
        /**
         * @param (callable($this): mixed)|null $callback
         * @return ($callback is null ? int : $this)
         */
        public function tap(?callable $callback = null) {
            throw new \RuntimeException();
        }

        /** @param callable(static): mixed $callback */
        public function each(callable $callback): void {}
    }

    final class Items extends Base {}

    final class Consumer {
        public function run(Items $items): void {
            $items->each(function ($item): void {
                assertType('Items', $item);
            });
        }
    }

    function run(Items $items): void {
        $items->each(function ($item): void {
            assertType('Items', $item);
        });
    }

    $tapped = (new Items())->tap(fn ($_i): int => 1);

    assertType('Items', $tapped);
}

// Test: typedClosureParamOfCallableOfListOfStaticIsTheCalledClass
namespace PsalmTest_template_conditional_return_type_38 {
    class Source {
        /** @param callable(list<static>): mixed $callback */
        public function visit(callable $callback): void {}

        public function sourceOnly(): void {}
    }

    class Child extends Source {
        public function childOnly(): void {}
    }

    final class Caller {
        public function run(Source $source, Child $child): void {
            $source->visit(function (array $items): void {
                foreach ($items as $item) {
                    assertType('Source', $item);
                    $item->sourceOnly();
                }
            });

            $child->visit(function (iterable $items): void {
                foreach ($items as $item) {
                    assertType('Child', $item);
                    $item->childOnly();
                }
            });
        }
    }

}

// Test: typedClosureParamOfCallableOfShapeOfStaticIsTheCalledClass
namespace PsalmTest_template_conditional_return_type_39 {
    class Source {
        /** @param callable(array{item: static}): mixed $callback */
        public function visit(callable $callback): void {}
    }

    final class Caller {
        public function run(Source $source): void {
            $source->visit(function (array $shape): void {
                assertType('array{item: Source}', $shape);
            });
        }
    }

}

// Test: typedClosureParamOfCallableOfCallableOfStaticIsTheCalledClass
namespace PsalmTest_template_conditional_return_type_40 {
    class Source {
        /** @param callable(callable(static): void): mixed $callback */
        public function visit(callable $callback): void {}
    }

    final class Leaf extends Source {}

    final class Caller {
        public function run(Leaf $leaf): void {
            $leaf->visit(function (callable $visit) use ($leaf): void {
                assertType('callable(Leaf):void', $visit);
                $visit($leaf);
            });
        }
    }

}

// Test: typedClosureParamOfCallableOfListOfStaticOnGenericReceiverIsTheCalledClass
namespace PsalmTest_template_conditional_return_type_41 {
    /** @template T */
    class Coll {
        /** @param callable(list<static>): mixed $callback */
        public function visit(callable $callback): void {}

        public function collOnly(): void {}
    }

    /** @param Coll<int> $coll */
    function run(Coll $coll): void {
        $coll->visit(function (array $items): void {
            foreach ($items as $item) {
                assertType('Coll', $item);
                $item->collOnly();
            }
        });
    }

}

// Test: paramConditionalKeepsTheStaticOfTheCallerInTheBound
namespace PsalmTest_template_conditional_return_type_42 {
    class Base {
        public function run(Child $child): void {
            $templated = $child->choose($this);
            assertType('int|string', $templated);
        }
    }

    class Child extends Base {
        /**
         * @template T
         * @param T $value
         * @return ($value is Child ? int : string)
         */
        public function choose($value) {
            throw new \RuntimeException();
        }
    }

}

// Test: paramConditionalOnStaticParamWithNonFinalReceiver
namespace PsalmTest_template_conditional_return_type_43 {
    class Node {
        /**
         * @param static|null $other
         * @return ($other is null ? int : string)
         */
        public function cmp(?self $other = null) {
            throw new \RuntimeException();
        }
    }

    $node = new Node();
    $result = $node->cmp($node);

    assertType('string', $result);
}

// Test: untypedClosureParamOfCallableOfStaticKeepsTheTypeArgumentsOfTheReceiver
namespace PsalmTest_template_conditional_return_type_44 {
    /** @template TValue */
    final class FinalColl {
        /**
         * @template U
         * @param callable(static): U $callback
         * @return U
         */
        public function pipe(callable $callback) {
            throw new \RuntimeException();
        }
    }

    /** @template TValue */
    class Coll {
        /**
         * @template U
         * @param callable(static): U $callback
         * @return U
         */
        public function pipe(callable $callback) {
            throw new \RuntimeException();
        }
    }

    /** @var FinalColl<int> */
    $final = new FinalColl();
    /** @var Coll<int> */
    $open = new Coll();
    $finalResult = $final->pipe(fn ($x) => $x);
    $openResult = $open->pipe(fn ($x) => $x);

    assertType('FinalColl<int>', $finalResult);
    assertType('Coll<int>&static', $openResult); // SKIP: PHPantom gives `Coll<int>`
}

// Test: untypedClosureParamOfCallableOfStaticOnTemplateReceiverKeepsTheTemplate
namespace PsalmTest_template_conditional_return_type_45 {
    class Box {
        /**
         * @template U
         * @param callable(static): U $callback
         * @return U
         */
        public function pipe(callable $callback) {
            throw new \RuntimeException();
        }

        /**
         * @param (callable(static): mixed)|null $callback
         * @return ($callback is null ? int : static)
         */
        public function tap(?callable $callback = null) {
            throw new \RuntimeException();
        }
    }

    /**
     * @template T of Box
     * @param T $box
     * @return T
     */
    function identity(Box $box): Box {
        $result = $box->pipe(fn ($value) => $value);
        assertType('T', $result);

        return $box->tap(fn ($_value): int => 1);
    }

}

// Test: paramConditionalOnStaticParamOfNamedStaticCallFromAnotherClass
namespace PsalmTest_template_conditional_return_type_46 {
    class Node {
        /**
         * @param static|null $other
         * @return ($other is null ? int : string)
         */
        public static function cmp(?self $other = null) {
            throw new \RuntimeException();
        }
    }

    class Leaf extends Node {}

    final class Other {
        public static function run(Leaf $leaf): void {
            $result = Leaf::cmp($leaf);
            assertType('string', $result);
        }
    }

}

// Test: paramConditionalOnUntypedCallableOfStaticOnIntersectionReceiver
namespace PsalmTest_template_conditional_return_type_47 {
    interface HasName {}

    class IBox {
        /**
         * @param (callable(static): mixed)|null $callback
         * @return ($callback is null ? int : static)
         */
        public function tap(?callable $callback = null) {
            throw new \RuntimeException();
        }
    }

    /** @return IBox&HasName */
    function named(): IBox {
        throw new \RuntimeException();
    }

    $tapped = named()->tap(fn ($_x): int => 1);

    assertType('IBox&HasName', $tapped);
}

// Test: paramConditionalOnUntypedCallableOfStaticThroughMixinKeepsMastersResult
namespace PsalmTest_template_conditional_return_type_48 {
    class MixTarget {
        /**
         * @param (callable(static): mixed)|null $callback
         * @return ($callback is null ? int : static)
         */
        public function tap(?callable $callback = null) {
            throw new \RuntimeException();
        }
    }

    /** @mixin MixTarget */
    class MixUser {
        /**
         * @param list<mixed> $args
         * @return mixed
         */
        public function __call(string $name, array $args) {
            throw new \RuntimeException();
        }
    }

    $tapped = (new MixUser())->tap(fn ($_t): int => 1);

    assertType('MixUser', $tapped);
}

// Test: paramConditionalOnClosureOfSupertypeParamKeepsMastersResult
// Requires PHP 8.0
namespace PsalmTest_template_conditional_return_type_49 {
    final class Box {
        /**
         * @param (callable(static): mixed)|null $callback
         * @return ($callback is null ? int : static)
         */
        public function tap(?callable $callback = null) {
            throw new \RuntimeException();
        }
    }

    $box = new Box();
    $object = $box->tap(fn (object $_x): int => 1);
    $mixed = $box->tap(fn (mixed $_x): int => 1);

    assertType('Box', $object);
    assertType('Box', $mixed);
}

// Test: paramConditionalOnClosureOfSupertypeParamInLoopKeepsMastersResult
namespace PsalmTest_template_conditional_return_type_50 {
    final class Box {
        /**
         * @param (callable(static): mixed)|null $callback
         * @return ($callback is null ? int : static)
         */
        public function tap(?callable $callback = null) {
            throw new \RuntimeException();
        }
    }

    /** @param list<Box> $boxes */
    function tapAll(array $boxes): void {
        foreach ($boxes as $box) {
            $tapped = $box->tap(fn (object $x): object => $x);
            assertType('Box', $tapped);
        }
    }

}

// Test: paramConditionalOnStringKeepsStringableObjectInElseBranch
// Requires PHP 8.0
namespace PsalmTest_template_conditional_return_type_51 {
    final class H {
        public function __toString(): string {
            return "";
        }
    }

    /**
     * @param string|H $str
     * @psalm-return ($str is string ? string : H)
     */
    function strip($str) {
        return $str;
    }

    /** @param string|H $x */
    function f($x): ?string {
        $y = strip($x);
        if (!($y instanceof H)) {
            return $y;
        }

        return null;
    }

    $obj = strip(new H());
    $str = strip("a");

    assertType('H', $obj);
    assertType('string', $str);
}

// Test: templateConditionalOnStringTreatsStringableObjectAsNotString
// Requires PHP 8.0
namespace PsalmTest_template_conditional_return_type_52 {
    class Model implements \Stringable {
        public function __toString(): string {
            return "";
        }
    }

    /**
     * @template T
     * @param T $v
     * @return (T is string ? string : int)
     */
    function isString(mixed $v): string|int {
        throw new \RuntimeException();
    }

    /**
     * @template T
     * @param T $v
     * @return (T is ''|'0' ? never : T)
     */
    function unlessFalsyString(mixed $v): mixed {
        return $v;
    }

    /**
     * @template T
     * @param T $v
     * @return (T is scalar ? "scalar" : "other")
     */
    function isScalar(mixed $v): string {
        throw new \RuntimeException();
    }

    $model = new Model();
    $a = isString($model);
    $b = isString("x");
    $c = unlessFalsyString($model);
    $d = isScalar($model);
    $e = isScalar("x");

    assertType('int', $a);
    assertType('string', $b);
    assertType('Model', $c);
    assertType('\'other\'', $d);
    assertType('\'scalar\'', $e);
}

// Test: templateConditionalOnStringableStillMatchesObjects
// Requires PHP 8.0
namespace PsalmTest_template_conditional_return_type_53 {
    class Model implements \Stringable {
        public function __toString(): string {
            return "";
        }
    }

    /**
     * @template T
     * @param T $v
     * @return (T is \Stringable ? "yes" : "no")
     */
    function isStringable(mixed $v): string {
        throw new \RuntimeException();
    }

    $a = isStringable(new Model());
    $b = isStringable("x");

    assertType('\'yes\'', $a);
    assertType('\'no\'', $b);
}

// Test: conditionalReturnTypeMakesATemplateArrayNonEmpty
namespace PsalmTest_template_conditional_return_type_54 {
    /**
     * @template A
     * @param A $a
     * @return (A is array ? non-empty-array<key-of<A>, value-of<A>> : (A is string ? non-empty-string : A))
     */
    function notEmpty($a) {
        if ($a === [] || $a === "") {
            throw new \InvalidArgumentException("empty");
        }

        return $a;
    }

    /** @var array<string, bool> $map */
    $map = [];
    /** @var array{a: int, b?: string} $shape */
    $shape = ["a" => 1];
    /** @var string $string */
    $string = "";
    /** @var int $int */
    $int = 0;

    $fromMap = notEmpty($map);
    $fromShape = notEmpty($shape);
    $fromString = notEmpty($string);
    $fromInt = notEmpty($int);

    assertType('int', $fromInt);
}

// Test: conditionalReturnTypeOnClosureNeverTakesInterfacesIterablesOrBoundedTemplates
// Requires PHP 8.1
namespace PsalmTest_template_conditional_return_type_55 {
    interface Factory {
        /** @psalm-impure */
        public function __invoke(): int;
    }

    /**
     * @template A
     * @template B
     * @param A|(\Closure(): B) $v
     * @return ($v is \Closure ? B : A)
     * @psalm-pure
     */
    function pick($v) {
        return $v;
    }

    /**
     * @template T of string
     * @param T $t
     * @return T
     */
    function bounded(string $t): string {
        return pick($t);
    }

    /**
     * @template T of \Countable
     * @param T $t
     * @return T
     */
    function boundedObject(\Countable $t): \Countable {
        return pick($t);
    }

    /** @param iterable<int, int> $iterable */
    function f(Factory $factory, iterable $iterable): void {
        $a = pick($factory);
        assertType('Factory', $a);
        $b = pick($iterable);
        assertType('iterable<int, int>', $b);
        $d = pick(static fn(): int => 1);
        assertType('1', $d); // SKIP: PHPantom gives `int`
    }

}

// Test: conditionOnAParamIsAboutAnArgumentThatDoesNotFitIt
namespace PsalmTest_template_conditional_return_type_56 {
    final class Name {
        public function __toString(): string {
            return "n";
        }
    }

    /** @var list<Name> $names */
    $names = [new Name()];

    $r = preg_replace("/a/", "b", $names);
    $s = str_replace("a", "b", $names);
    $t = str_replace("a", "b", "abc");

    assertType('\'bbc\'', $t);
}

// Test: conditionalReturnOfAMixedTemplateArgumentKeepsBothBranches
// Requires PHP 8.1
namespace PsalmTest_template_conditional_return_type_57 {
    /**
     * @param mixed $arg
     * @return ($arg is (\Countable|array<mixed>) ? string : int)
     */
    function inner($arg) {
        return 1;
    }

    /**
     * @param mixed $arg
     * @return ($arg is (\Countable|array<mixed>) ? string : int)
     */
    function outer($arg) {
        $r = inner($arg);
        assertType('int|string', $r);

        return $r;
    }

}

// Test: partiallyMatchingTemplateKeepsBothBranches
namespace PsalmTest_template_conditional_return_type_58 {
    /**
     * @param string|array<string> $value
     * @return ($value is array ? array<string> : string)
     */
    function conditional($value) { return $value; }
    /**
     * @template T of string|array<string>
     * @param T $value
     */
    function test($value): void {
        $result = conditional($value);
        assertType('array<array-key, string>|string', $result);
    }

}

// Test: possiblyEmptyArrayConditionKeepsBool
namespace PsalmTest_template_conditional_return_type_59 {
    /**
     * @param array<mixed> $needles
     * @return ($needles is array{} ? false : bool)
     */
    function contains(array $needles): bool { return (bool) $needles; }
    /** @param array<mixed> $needles */
    function test(array $needles): void {
        $result = contains($needles);
        assertType('bool', $result);
    }

}

// Test: incompatibleIterableConditional
namespace PsalmTest_template_conditional_return_type_60 {
    /**
     * @param iterable<string, string> $i
     * @return ($i is list<int>|\Traversable<int, int> ? 'yes' : 'no')
     */
    function describe(iterable $i) { return 'no'; }
    /** @return iterable<string, string> */
    function source(): iterable { return []; }
    $value = describe(source());

    assertType('\'no\'', $value);
}

// Test: overlapAlongsideFalseCandidate
// Requires PHP 8.2
namespace PsalmTest_template_conditional_return_type_61 {
    /**
     * @template T
     * @param T $i
     * @return (T is list ? 'list' : 'iter')
     */
    function describe($i) { return is_array($i) && array_is_list($i) ? 'list' : 'iter'; }
    /** @return string|iterable<mixed, mixed> */
    function source() { return []; }
    $value = describe(source());

    assertType('\'iter\'|\'list\'', $value);
}

// Test: stringableObjectAndArrayKeepBothBranches
// Requires PHP 8.2
namespace PsalmTest_template_conditional_return_type_62 {
    /**
     * @template T of string|array<string>
     * @param T $value
     * @return (T is array ? 'array' : 'string')
     */
    function describe($value) { return is_array($value) ? 'array' : 'string'; }
    /** @param \Throwable|array<\Throwable> $items */
    function test($items): void {
        $r = describe($items);
        assertType('\'array\'|\'string\'', $r);
    }

}

// Test: stringableAcceptedAsObjectKeepsObjectBranch
// Requires PHP 8.2
namespace PsalmTest_template_conditional_return_type_63 {
    /**
     * @template T of string|\Throwable
     * @param T $value
     * @return (T is object ? 'object' : 'string')
     */
    function describe($value) { return is_object($value) ? 'object' : 'string'; }
    $r = describe(new \Exception());
    assertType('\'object\'', $r);

}

// Test: stringableMethodWithConditionalReturn
// Requires PHP 8.2
namespace PsalmTest_template_conditional_return_type_64 {
    final class Converter {
        /**
         * @template T of array|string
         * @param T $value
         * @return (T is array ? array : false|string)
         */
        public function convert(array|string $value): array|false|string {
            return $value;
        }
    }
    function test(Converter $converter, \Throwable $error): void {
        $value = $converter->convert($error);
        assertType('false|string', $value);
    }

}
