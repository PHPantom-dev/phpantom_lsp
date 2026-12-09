<?php
// Source: Psalm Php85Test.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: pipeIntoFirstClassCallable
// Requires PHP 8.5
namespace PsalmTest_php85_1 {
    final class A {
        public function m(int $x): string { return (string) $x; }
        public static function s(string $x): int { return strlen($x); }
    }

    /**
     * @template T
     * @param T $x
     * @return list<T>
     */
    function wrap(mixed $x): array { return [$x]; }

    /** @return array<string, int> */
    function counts(): array { return []; }

    $o = new A();
    $arr = counts();

    $keys = $arr |> array_keys(...);
    $wrapped = 1 |> wrap(...);
    $method = 3 |> $o->m(...);
    $static = "x" |> A::s(...);
    $chain = "a" |> strtoupper(...) |> strlen(...);

    assertType('list<string>', $keys);
    assertType('list<1>', $wrapped);
    assertType('string', $method);
    assertType('int', $static);
}

// Test: pipeIntoCallableValue
// Requires PHP 8.5
namespace PsalmTest_php85_2 {
    final class Inv {
        public function __invoke(int $x): float { return $x * 1.5; }
    }

    $f = strtoupper(...);

    $invokable = 3 |> new Inv();
    $closure = 3 |> function (int $x): string { return (string) $x; };
    $arrow = 3 |> (fn(int $x): int => $x * 2);
    $closureVar = "a" |> $f;
    $string = "x" |> "strlen";

    assertType('float', $invokable);
    assertType('int', $arrow); // SKIP: PHPantom gives `6`
}

// Test: pipeIntoPartialApplication
// Requires PHP 8.6
namespace PsalmTest_php85_3 {
    final class A {
        public function two(int $a, string $b): string { return $b . $a; }
        public static function s(string $x): int { return strlen($x); }
    }

    function add(int $a, int $b): int { return $a + $b; }

    $o = new A();

    $first = 3 |> add(?, 1);
    $second = 3 |> add(1, ?);
    $variadic = 3 |> add(1, ...);
    $named = "z" |> $o->two(b: ?, a: 1);
    $static = "x" |> A::s(?);
    $builtin = [1, 2] |> array_map(fn(int $x): string => (string) $x, ?);

    assertType('int', $first);
    assertType('int', $second);
    assertType('int', $variadic);
    assertType('string', $named);
    assertType('int', $static);
    assertType('list{\'1\'|\'2\', \'1\'|\'2\'}', $builtin); // SKIP: PHPantom gives `array`
}

// Test: pipeEvaluatesLeftHandSideFirst
// Requires PHP 8.6
namespace PsalmTest_php85_4 {
    function add(int $a, int $b): int { return $a + $b; }

    $r = ($x = 5) |> add(?, $x);

    assertType('int', $r);
}

// Test: pipeIntoPartialApplicationInLoop
// Requires PHP 8.6
namespace PsalmTest_php85_5 {
    function add(int $a, int $b): int { return $a + $b; }
    function takesInt(int $i): void {}

    $r = 0;
    foreach ([1, 2] as $i) {
        $r = $i |> add(?, 1);
        takesInt($i |> add(?, 1));
    }

    assertType('int', $r);
}

// Test: pipeIntoPartialApplicationWithANamedArgumentBeforeTheVariadicPlaceholder
// Requires PHP 8.6
namespace PsalmTest_php85_6 {
    final class A {
        public function two(int $a, string $b): string { return $b . $a; }
    }

    $o = new A();

    $namedBeforeVariadic = "z" |> $o->two(a: 1, ...);

    assertType('string', $namedBeforeVariadic);
}

// Test: pipeCreatesThePartialApplicationAfterTheLeftHandSide
// Requires PHP 8.6
namespace PsalmTest_php85_7 {
    function add(int $a, int $b): int { return $a + $b; }

    $r = ($i = 5) |> add(b: $i, ...);

    assertType('int', $r);
}

// Test: pipeIntoDirectPartialApplicationsPhpCompiles
// Requires PHP 8.6
namespace PsalmTest_php85_8 {
    final class Q {
        public function m(int $x): int { return $x; }
    }

    final class O {
        public function __construct(public Q $p) {}
    }

    function two(int $a, int $b = 0): int { return $a + $b; }

    function f(?O $o): void {
        $unpacking = 3 |> two(?, ...[1]);
        $nullsafe = 3 |> $o?->p->m(?);
        assertType('int', $unpacking);
        assertType('int|null', $nullsafe); // SKIP: PHPantom gives `int`
    }

}

// Test: pipeIntoPartialApplicationWithTheVariadicPlaceholderFirst
// Requires PHP 8.6
namespace PsalmTest_php85_9 {
    function two(int $a, int $b = 0): int { return $a + $b; }

    $positional = 3 |> two(..., 1);
    $named = 3 |> two(..., b: 1);
    $unpacking = 3 |> two(..., ...[1]);

    assertType('int', $positional);
    assertType('int', $named);
    assertType('int', $unpacking);
}

// Test: pipeOnTheLeftOfCoalesce
// Requires PHP 8.5
namespace PsalmTest_php85_10 {
    function findName(string $id): ?string { return $id === "" ? null : $id; }

    /** @return array<string, string> */
    function ids(): array { return []; }

    $id = "a";

    $r = $id |> findName(...) ?? "default";
    $s = ids()["k"] |> findName(...) ?? "default";

    assertType('string', $r);
    assertType('string', $s);
}

// Test: pipeIntoAByRefParameterKeepsTheCallType
// Requires PHP 8.5
namespace PsalmTest_php85_11 {
    /**
     * @template T
     * @param list<T> $a
     * @return T|null
     */
    function first(array &$a): mixed { return $a[0] ?? null; }

    $r = [1, 2] |> first(...);

    assertType('1|2|null', $r);
}
