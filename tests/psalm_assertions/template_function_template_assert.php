<?php
// Source: Psalm Template/FunctionTemplateAssertTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: assertTemplatedTypeString
namespace PsalmTest_template_function_template_assert_1 {
    interface Foo {}

    /**
     * @template T as object
     *
     * @param mixed $value
     * @param class-string<T> $type
     *
     * @psalm-assert T $value
     */
    function assertInstanceOf($value, string $type): void {
        // some code
    }

    function getFoo() : Foo {
        return new class implements Foo {};
    }

    $f = getFoo();
    /**
     * @var mixed
     */
    $class = "hello";

    /** @psalm-suppress MixedArgument */
    assertInstanceOf($f, $class);

    assertType('Foo', $f);
}

// Test: assertAllArrayOfClass
namespace PsalmTest_template_function_template_assert_2 {
    /**
     * @template T
     *
     * @psalm-assert iterable<mixed,T> $i
     *
     * @param iterable<mixed,mixed> $i
     * @param class-string<T> $type
     */
    function assertAllInstanceOf(iterable $i, string $type): void {
        /** @psalm-suppress MixedAssignment */
        foreach ($i as $elt) {
            if (!$elt instanceof $type) {
                throw new \UnexpectedValueException("");
            }
        }
    }

    class A {}

    function getArray(): array {
        return [];
    }

    $array = getArray();
    assertAllInstanceOf($array, A::class);

    assertType('array<array-key, A>', $array);
}

// Test: assertAllIterableOfClass
namespace PsalmTest_template_function_template_assert_3 {
    /**
     * @template T
     *
     * @psalm-assert iterable<mixed,T> $i
     *
     * @param iterable<mixed,mixed> $i
     * @param class-string<T> $type
     */
    function assertAllInstanceOf(iterable $i, string $type): void {
        /** @psalm-suppress MixedAssignment */
        foreach ($i as $elt) {
            if (!$elt instanceof $type) {
                throw new \UnexpectedValueException("");
            }
        }
    }

    class A {}

    function getIterable(): iterable {
        return [];
    }

    $iterable = getIterable();
    assertAllInstanceOf($iterable, A::class);

    assertType('iterable<mixed, A>', $iterable);
}
