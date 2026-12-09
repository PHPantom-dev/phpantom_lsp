<?php
// Source: Psalm GeneratorTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: generator
namespace PsalmTest_generator_1 {
    /**
     * @param  int  $start
     * @param  int  $limit
     * @param  int  $step
     * @return \Generator<int>
     */
    function xrange($start, $limit, $step = 1) {
        for ($i = $start; $i <= $limit; $i += $step) {
            yield $i;
        }
    }

    $a = null;

    /*
     * Note that an array is never created or returned,
     * which saves memory.
     */
    foreach (xrange(1, 9, 2) as $number) {
        $a = $number;
    }

    assertType('int|null', $a);
}

// Test: generatorReturnType
namespace PsalmTest_generator_2 {
    /** @return \Generator<int, \stdClass> */
    function g():\Generator { yield new \stdClass; }

    $g = g();

    assertType('Generator<int, stdClass, mixed, mixed>', $g);
}

// Test: generatorDelegation
namespace PsalmTest_generator_3 {
    /**
     * @return \Generator<int, int, mixed, int>
     */
    function count_to_ten(): \Generator {
        yield 1;
        yield 2;
        yield from [3, 4];
        yield from new \ArrayIterator([5, 6]);
        yield from seven_eight();
        return yield from nine_ten();
    }

    /**
     * @return \Generator<int, int>
     */
    function seven_eight(): \Generator {
        yield 7;
        yield from eight();
    }

    /**
     * @return \Generator<int,int>
     */
    function eight(): \Generator {
        yield 8;
    }

    /**
     * @return \Generator<int,int, mixed, int>
     */
    function nine_ten(): \Generator {
        yield 9;
        return 10;
    }

    $gen = count_to_ten();
    foreach ($gen as $num) {
        echo "$num ";
    }
    $gen2 = $gen->getReturn();

    assertType('Generator<int, int, mixed, int>', $gen);
    assertType('int', $gen2);
}

// Test: fillTemplatesForIteratorFromGenerator
namespace PsalmTest_generator_4 {
    /**
     * @return \Generator<int, string>
     */
    function generator(): \Generator
    {
        yield "test";
    }

    $iterator = new \NoRewindIterator(generator());

    assertType('NoRewindIterator<int, string, Generator<int, string, mixed, mixed>>', $iterator);
}

// Test: voidTReturnReadThroughATemplateOrAFirstClassCallableIsNull
// Requires PHP 8.1
namespace PsalmTest_generator_5 {
    /** @return \Generator<int, string, mixed, void> */
    function gv(): \Generator { yield "a"; }

    /** @return \Generator<int, string, mixed, int> */
    function gi(): \Generator { yield "a"; return 1; }

    /**
     * @template T
     * @param \Generator<int, string, mixed, T> $g
     * @return T
     */
    function tpl(\Generator $g) { return $g->getReturn(); }

    $t = tpl(gv());
    $i = tpl(gi());

    $c = gv()->getReturn(...);
    $r = $c();

    assertType('null', $t);
    assertType('int', $i);
    assertType('Closure():null', $c); // SKIP: PHPantom gives `Closure(): void`
    assertType('null', $r);
}

// Test: generatorWhoseEndIsUnreachableNeverReturns
namespace PsalmTest_generator_6 {
    /** @return \Generator<int, int, mixed, never> */
    function forever(): \Generator {
        while (true) {
            yield 1;
        }
    }

    $a = function () {
        while (true) {
            yield 1;
        }
    };

    $c = function (bool $x) {
        if ($x) {
            return 1;
        }

        yield 2;
    };

    assertType('Closure():Generator<int, 1, mixed, never>', $a); // SKIP: PHPantom gives `Closure(): Generator<int, 1, mixed, void>`
    assertType('Closure(bool):Generator<int, 2, mixed, 1|null>', $c);
}

// Test: yieldOfANestedClosureDoesNotMakeTheOuterOneAGenerator
namespace PsalmTest_generator_7 {
    $outer = function () {
        $inner = function () {
            yield 1;
        };
        return 5;
    };
    $r = $outer();

    $arrow = fn() => yield 1;
    $g = $arrow();

    assertType('5', $r);
    assertType('Generator<int, 1, mixed, 1>', $g); // SKIP: PHPantom gives `Generator<int, 1, mixed, void>`
}

// Test: generatorGetReturnAfterEndingWithoutValueIsNull
namespace PsalmTest_generator_8 {
    /** @psalm-suppress MissingClosureReturnType */
    $f = function() { yield "a"; };
    $r = $f()->getReturn();

    assertType('null', $r);
}

// Test: generatorDeclaredVoidReturnTypeReadsAsNull
namespace PsalmTest_generator_9 {
    /** @return \Generator<int, string, mixed, void> */
    function inner(): \Generator { yield "a"; }

    /** @return \Generator<int, string, mixed, null> */
    function outer(): \Generator {
        $x = yield from inner();
        assertType('null', $x); // SKIP: PHPantom gives no type
        return $x;
    }

    $r = inner()->getReturn();

    assertType('null', $r);
}
