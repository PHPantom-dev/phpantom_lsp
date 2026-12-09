<?php
// Source: Psalm FunctionCallTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: inferGenericListFromTuple
namespace PsalmTest_function_call_1 {
    /**
     * @template A
     * @param list<A> $list
     * @return list<A>
     */
    function testList(array $list): array { return $list; }
    /**
     * @template A
     * @param non-empty-list<A> $list
     * @return non-empty-list<A>
     */
    function testNonEmptyList(array $list): array { return $list; }
    /**
     * @template A of list<mixed>
     * @param A $list
     * @return A
     */
    function testGenericList(array $list): array { return $list; }
    $list = testList([1, 2, 3]);
    $nonEmptyList = testNonEmptyList([1, 2, 3]);
    $genericList = testGenericList([1, 2, 3]);

    assertType('list<1|2|3>', $list);
    assertType('list{1, 2, 3}', $genericList);
}

// Test: inferIterableFromTraversable
namespace PsalmTest_function_call_2 {
    /**
     * @return \SplFixedArray<string>
     */
    function getStrings(): \SplFixedArray
    {
        return \SplFixedArray::fromArray(["fst", "snd", "thr"]);
    }
    /**
     * @return \SplFixedArray<int>
     */
    function getIntegers(): \SplFixedArray
    {
        return \SplFixedArray::fromArray([1, 2, 3]);
    }
    /**
     * @template K
     * @template A
     * @template B
     * @param iterable<K, A> $lhs
     * @param iterable<K, B> $rhs
     * @return iterable<K, A|B>
     */
    function mergeIterable(iterable $lhs, iterable $rhs): iterable
    {
        foreach ($lhs as $k => $v) { yield $k => $v; }
        foreach ($rhs as $k => $v) { yield $k => $v; }
    }
    $iterable = mergeIterable(getStrings(), getIntegers());

    assertType('iterable<int, int|string>', $iterable); // SKIP: a key template is not bound from a generic class's `Iterator` ancestor
}

// Test: inferTypeFromAnonymousObjectWithTemplatedProperty
// Requires PHP 8.1
namespace PsalmTest_function_call_3 {
    /** @template T */
    final class Value
    {
        /** @param T $value */
        public function __construct(public readonly mixed $value) {}
    }
    /**
     * @template T
     * @param object{value: T} $object
     * @return T
     */
    function getValue(object $object): mixed
    {
        return $object->value;
    }
    /**
     * @template T
     * @param object{value: object{value: T}} $object
     * @return T
     */
    function getNestedValue(object $object): mixed
    {
        return $object->value->value;
    }
    $object = new Value(new Value(42));
    $value = getValue($object);
    $nestedValue = getNestedValue($object);

    assertType('Value<42>', $value); // SKIP: a template in an object-shape parameter is not bound from the argument's properties
    assertType('42', $nestedValue); // SKIP: a template in an object-shape parameter is not bound from the argument's properties
}

// Test: inferTypeFromAnonymousObjectWithTemplatedPropertyFromTemplatedAncestor
// Requires PHP 8.1
namespace PsalmTest_function_call_4 {
    /** @template T */
    abstract class AbstractValue
    {
        /** @param T $value */
        public function __construct(public readonly mixed $value) {}
    }
    /**
     * @template TValue
     * @extends AbstractValue<TValue>
     */
    final class ConcreteValue extends AbstractValue
    {
        /**
         * @param TValue $value
         */
        public function __construct(mixed $value)
        {
            parent::__construct($value);
        }
    }
    /**
     * @template T
     * @param object{value: T} $object
     * @return T
     */
    function getValue(object $object): mixed
    {
        return $object->value;
    }
    /**
     * @template T
     * @param object{value: object{value: T}} $object
     * @return T
     */
    function getNestedValue(object $object): mixed
    {
        return $object->value->value;
    }
    $object = new ConcreteValue(new ConcreteValue(42));
    $value = getValue($object);
    $nestedValue = getNestedValue($object);

    assertType('ConcreteValue<42>', $value); // SKIP: a template in an object-shape parameter is not bound from the argument's properties
    assertType('42', $nestedValue); // SKIP: a template in an object-shape parameter is not bound from the argument's properties
}

// Test: inferTypeFromAnonymousObjectWithTemplatedPropertyFromConcreteAncestor
// Requires PHP 8.1
namespace PsalmTest_function_call_5 {
    /** @template T */
    abstract class AbstractValue
    {
        /** @param T $value */
        public function __construct(public readonly mixed $value) {}
    }
    /** @extends AbstractValue<int> */
    final class IntValue extends AbstractValue {}
    final class Nested
    {
        public function __construct(public readonly IntValue $value) {}
    }
    /**
     * @template T
     * @param object{value: T} $object
     * @return T
     */
    function getValue(object $object): mixed
    {
        return $object->value;
    }
    /**
     * @template T
     * @param object{value: object{value: T}} $object
     * @return T
     */
    function getNestedValue(object $object): mixed
    {
        return $object->value->value;
    }
    $object = new Nested(new IntValue(42));
    $value = getValue($object);
    $nestedValue = getNestedValue($object);

    assertType('IntValue', $value); // SKIP: a template in an object-shape parameter is not bound from the argument's properties
    assertType('int', $nestedValue); // SKIP: a template in an object-shape parameter is not bound from the argument's properties
}

// Test: extractSkipExtr
namespace PsalmTest_function_call_10 {
    $a = 1;

    extract(["a" => "x", "b" => "y"], EXTR_SKIP);

    assertType('1', $a);
    assertType('\'y\'', $b);
}

// Test: explodeWithDynamicDelimiterAndSmallPositiveLimit
namespace PsalmTest_function_call_15 {
    /**
     * @var non-empty-string $delim
     * @var string $string
     */
    $elements = explode($delim, $string, 2);

    assertType('list{0: string, 1?: string}', $elements); // SKIP: `explode()` with a limit of 2 is not a one-or-two-entry list
}

// Test: iteratorToArrayWithGetIterator
namespace PsalmTest_function_call_20 {
    /**
     * @implements \IteratorAggregate<int, string>
     */
    class C implements \IteratorAggregate {
        /**
         * @return \Traversable<int,string>
         */
        public function getIterator() {
            yield 1 => "1";
        }
    }
    $a = iterator_to_array(new C);

    assertType('array<int, string>', $a); // SKIP: `iterator_to_array()` of an `IteratorAggregate` reads its `getIterator()` as plain `array`
}

// Test: iteratorToArrayWithGetIteratorReturningList
namespace PsalmTest_function_call_21 {
    /**
     * @implements \IteratorAggregate<int, string>
     */
    class C implements \IteratorAggregate {
        /**
         * @return \Traversable<int, string>
         */
        public function getIterator() {
            yield 1 => "1";
        }
    }
    $a = iterator_to_array(new C, false);

    assertType('list<string>', $a); // SKIP: `iterator_to_array()` of an `IteratorAggregate` reads its `getIterator()` as plain `array`
}

// Test: getTimeOfDay
namespace PsalmTest_function_call_23 {
    $a = gettimeofday(true) - gettimeofday(true);
    $b = gettimeofday();
    $c = gettimeofday(false);

    assertType('float', $a);
    // Psalm says `array<string, int>`. PHPantom is more precise: the four keys `gettimeofday()` returns.
    assertType('array{sec: int, usec: int, minuteswest: int, dsttime: int}', $b);
    // Psalm says `array<string, int>`. PHPantom is more precise: the four keys `gettimeofday()` returns.
    assertType('array{sec: int, usec: int, minuteswest: int, dsttime: int}', $c);
}

// Test: hashInit80
// Requires PHP 8.0
namespace PsalmTest_function_call_33 {
    $h = hash_init("sha256");

    assertType('HashContext', $h);
}

// Test: mktime
namespace PsalmTest_function_call_34 {
    /** @psalm-suppress InvalidScalarArgument */
    $a = mktime("foo");
    /** @psalm-suppress MixedArgument */
    $b = mktime($GLOBALS["foo"]);
    $c = mktime(1, 2, 3);

    assertType('false|int', $a);
    assertType('false|int', $b);
    // Psalm says `int`. PHP 8's `mktime()` still returns `false` on failure.
    assertType('int|false', $c);
}

// Test: sscanf
namespace PsalmTest_function_call_38 {
    sscanf("10:05:03", "%d:%d:%d", $hours, $minutes, $seconds);

    assertType('int|null', $hours); // SKIP: `sscanf()`'s output variables get no type; Psalm says `float|int|null|string`
    assertType('int|null', $minutes); // SKIP: `sscanf()`'s output variables get no type; Psalm says `float|int|null|string`
    assertType('int|null', $seconds); // SKIP: `sscanf()`'s output variables get no type; Psalm says `float|int|null|string`
}

// Test: sscanfReturnTypeWithMoreThanTwoParameters
namespace PsalmTest_function_call_49 {
    $n = sscanf("42 psalm road", "%s %s", $p1, $p2);

    assertType('int', $n);
    assertType('non-empty-string|null', $p1); // SKIP: `sscanf()`'s output variables get no type; Psalm says `float|int|null|string`
    assertType('non-empty-string|null', $p2); // SKIP: `sscanf()`'s output variables get no type; Psalm says `float|int|null|string`
}

// Test: maxUnpackArrayWithNonInt
namespace PsalmTest_function_call_51 {
    $max = max(1, 2, ...[new \DateTime(), 3, 4]);

    assertType('1|2|3|4|DateTime', $max); // SKIP: `max()` with a spread literal after other arguments reads the spread as one array argument
}

// Test: count_charsProducesArrayOrString
// Requires PHP 8.1
namespace PsalmTest_function_call_54 {
    $a = count_chars("foo");
    $b = count_chars("foo", 1);
    $c = count_chars("foo", 2);
    $d = count_chars("foo", 3);
    $e = count_chars("foo", 4);

    assertType('array<int, int>', $a); // SKIP: `count_chars()` is not decided by its mode
    assertType('array<int, int>', $b); // SKIP: `count_chars()` is not decided by its mode
    assertType('array<int, int>', $c); // SKIP: `count_chars()` is not decided by its mode
    assertType('string', $d); // SKIP: `count_chars()` is not decided by its mode
    assertType('string', $e); // SKIP: `count_chars()` is not decided by its mode
}

// Test: getHeadersAssociativeIn8x
// Requires PHP 8.0
namespace PsalmTest_function_call_56 {
    $a = get_headers("https://psalm.dev", true);

    assertType('array<string, list<string>|string>|false', $a); // SKIP: `get_headers()` with `$associative` is not typed by it
}
