<?php
// Source: Psalm Template/CallableTemplateTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: genericCallbackInfersTheTemplatesOfTheCall
// Requires PHP 8.0
namespace PsalmTest_template_callable_template_1 {
    /**
     * @template R
     * @param \Closure<T>(T): R $cb
     * @return R
     */
    function materialize(\Closure $cb): mixed { return $cb(1); }
    /**
     * @template R
     * @param \Closure<T>(T, R): T $f
     * @return R
     */
    function onlyGen(\Closure $f): mixed { throw new \RuntimeException(); }
    /** @var \Closure<U>(U): int */
    $int = null;
    /** @var \Closure<U>(U): list<U> */
    $own = null;
    /** @var \Closure<U, V = int>(U): string */
    $more = null;
    /** @var \Closure<T>(T, string): T */
    $g = null;
    $fromInt = materialize($int);
    $fromOwn = materialize($own);
    $fromMore = materialize($more);
    $r = onlyGen($g);

    assertType('int', $fromInt);
    assertType('mixed', $fromOwn); // SKIP: PHPantom gives `list<U>`
    assertType('string', $fromMore);
    assertType('string', $r); // SKIP: PHPantom gives `mixed`
}

// Test: unionOfGenericCallables
namespace PsalmTest_template_callable_template_2 {
    /** @var \Closure<T>(T): list<T>|\Closure<T>(T): list<string> */
    $f = null;
    $g = $f;
    $out = $f(42);
    /** @var \Closure<T>(T): T|\Closure<U of int>(U): list<U> */
    $h = null;
    $r = $h(1);
    /** @var \Closure<T of int>(T): T|null */
    $i = null;
    $s = $i ? $i(5) : null;
    /** @var \Closure<T>(T): T|\Closure<U>(U): mixed */
    $j = null;
    $m = $j(1);
    /**
     * @param (\Closure<T = 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa1'>(): T)|(\Closure<U = 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa2'>(): U) $f
     */
    function longDefaults(\Closure $f): bool { return $f() === 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa2'; }

    assertType('Closure<T>(T):list<T>|Closure<T>(T):list<string>', $g);
    assertType('list<mixed|string>', $out); // SKIP: PHPantom gives `list<42|string>`
    assertType('mixed', $r); // SKIP: PHPantom gives `1|list<1>`
    assertType('5|null', $s);
    assertType('mixed', $m);
}

// Test: callableTemplateHidesTemplatesOfTheScope
// Requires PHP 8.0
namespace PsalmTest_template_callable_template_3 {
    /** @template T */
    final class Box {
        /**
         * @param \Closure<T>(T): T $f
         * @param \Closure<U of T>(U): U $i
         */
        public function apply(\Closure $f, \Closure $i): void {
            $a = $f(true);

        }
    }

    /**
     * @template T
     * @param T $x
     * @param \Closure<T>(T): T $f
     */
    function functionTemplate(mixed $x, \Closure $f): void {
        $r = $f("s");
        assertType('"s"', $r);
    }

}

// Test: arrayMapCallsAGenericCallbackOfAUnionOrOfSpreadArraysAtItsBounds
// Requires PHP 8.0
namespace PsalmTest_template_callable_template_4 {
    /**
     * @template T
     * @param T $x
     * @return T
     */
    function keep(mixed $x): mixed { return $x; }
    final class Label { public function __invoke(int $x): string { return "s"; } }
    /** @param non-empty-list<non-empty-list<int>> $arrays */
    function map(bool $flag, array $arrays): void {
        $cb = $flag ? keep(...) : new Label();
        $union = array_map($cb, [1]);
        $spread = array_map(keep(...), ...$arrays);
        assertType('list{mixed}', $union);
        assertType('list<mixed>', $spread);
    }

}

// Test: untypedClosureLiteralForAGenericCallableIsGeneric
// Requires PHP 8.0
namespace PsalmTest_template_callable_template_5 {
    final class Value {}
    /** @param \Closure<T>(T): T $f */
    function takes(\Closure $f): void {}
    /** @param \Closure<T>(T, T): list<T> $f */
    function takesPair(\Closure $f): void {}
    /** @param \Closure<Value>(Value): Value $cb */
    function takesValue(\Closure $cb): void {}
    final class IntHost {
        /** @param \Closure<T of int>(T): T $cb */
        public function take(\Closure $cb): void {}
    }
    final class StringHost {
        /** @param \Closure<T of string>(T): T $cb */
        public function take(\Closure $cb): void {}
    }
    takes(fn($x) => $x);
    takes(function ($x) { return $x; });
    takesPair(fn($a, $b) => [$a, $b]);
    takesValue(fn($x) => $x);
    /**
     * @template T
     * @param T $t
     */
    function outer(mixed $t): void {
        takes(function ($x) use ($t) {
            assertType('T', $t);
            return $x;
        });
    }
    $host = new IntHost();
    for ($i = 0; $i < 2; $i++) {
        $host->take(static fn($x) => $x);
        $host = new StringHost();
    }

}

// Test: classNamedClosureOfANamespaceAndAnImportedClassNamedLikeATemplate
// Requires PHP 8.0
namespace NS {
    use stdClass as T;
    /** @template TValue */
    final class Closure {}
    /** @param Closure<int> $f */
    function takes(Closure $f): void {}
    /** @param \Closure<T>(T): T $f */
    function takesGeneric(\Closure $f): void {}
    /** @psalm-type ImportedT = T */
    final class AliasOwner {
        /** @var \Closure<T>(T): ImportedT */
        public \Closure $f;
        public function __construct() { $this->f = fn(mixed $_x): T => new T(); }
    }
    $actual = ((new AliasOwner())->f)(1);

    assertType('stdClass', $actual);
}

// Test: templatesNamedLikeAClassAndItsAliases
// Requires PHP 8.0
namespace PsalmTest_template_callable_template_6 {
    final class T {}
    /**
     * @psalm-type Id = \Closure<T>(T): T
     * @psalm-type GlobalT = T
     */
    final class AliasOwner {
        /** @var \Closure<T>(T): GlobalT */
        public \Closure $f;
        public function __construct() { $this->f = fn(mixed $_x): T => new T(); }
        /** @return \Closure<T>(T): Id */
        public static function id(): \Closure { throw new \RuntimeException(); }
        /** @return \Closure<T>(T): list{T, GlobalT} */
        public static function pair(): \Closure { throw new \RuntimeException(); }
    }
    $actual = ((new AliasOwner())->f)(1);
    $id = AliasOwner::id()(1)("s");
    $pair = AliasOwner::pair()(1);
    /** @var \Closure<T>(T): T */
    $a = null;
    $b = $a(1);
    /** @var \Closure<U of T>(U): U */
    $c = null;
    $d = $c(new T);

    assertType('T', $actual);
    assertType('\'s\'', $id); // SKIP: PHPantom gives `mixed`
    assertType('list{1, T}', $pair);
    assertType('1', $b);
    assertType('T', $d);
}

// Test: genericCallableIsInstantiatedAtEachCall
namespace PsalmTest_template_callable_template_7 {
    /** @param non-empty-list<\Closure<T>(T): T> $fs */
    function first(array $fs): \Closure { return $fs[0]; }
    /**
     * @psalm-type Wrap = \Closure<T>(T): list<T>
     */
    final class Holder {
        /** @var pure-Closure<T>(T): T */
        public \Closure $id;
        /** @var Wrap */
        public \Closure $wrap;
        /**
         * @param pure-Closure<T>(T): T $id
         * @param Wrap $wrap
         */
        public function __construct(\Closure $id, \Closure $wrap) { $this->id = $id; $this->wrap = $wrap; }
    }
    /** @var \Closure<T>(T): T */
    $f = null;
    $a = $f(1);
    $b = $f("a");
    /** @var non-empty-list<\Closure<T>(T): T> */
    $fs = [$f];
    $c = $fs[0](true);
    /** @var Holder */
    $holder = null;
    $d = ($holder->id)(5);
    $e = ($holder->wrap)("x");

    assertType('1', $a);
    assertType('\'a\'', $b);
    assertType('5', $d);
    assertType('list<\'x\'>', $e); // SKIP: PHPantom gives `mixed`
}

// Test: nestedGenericCallablesAndTemplatesNamedLikeThoseOfTheScope
namespace PsalmTest_template_callable_template_8 {
    /**
     * @param \Closure<A>(A): \Closure<B>(B): (A|B) $f
     * @return list{\Closure<B>(B): (1|B), 1|"x"}
     */
    function testNestedClosures(\Closure $f): array { $g = $f(1); return [$g, $g("x")]; }
    /**
     * @param \Closure<A>(A): \Closure<B>(B): (A|B) $nested
     * @param callable<T of object>(class-string<T>): list<T> $factory
     */
    function f(\Closure $nested, callable $factory): void {
        $either = $nested("s")(1);
        $objects = $factory(\DateTimeImmutable::class);
        assertType('1|"s"', $either);
        assertType('list<DateTimeImmutable>', $objects); // SKIP: PHPantom gives `list<object>`
    }
    /**
     * @template T
     * @param T $t
     * @return \Closure<A>(A): list{A, T}
     */
    function pairWith($t): \Closure { throw new \RuntimeException(); }
    /**
     * @template A
     * @param A $a
     * @return \Closure<T>(T): array{A, T}
     */
    function wrap($a): \Closure { throw new \RuntimeException(); }
    /**
     * @template T
     * @param T $t
     * @return list{T, 1}
     */
    function h($t): array {
        $w = wrap($t);
        assertType('Closure<T2>(T2): list{T, T2}', $w); // SKIP: PHPantom gives `Closure<T>(T): array{T, T}`
        return $w(1);
    }
    $paired = pairWith(1);
    /** @var \Closure<A>(A): \Closure<B>(B): (A|B) */
    $f = null;
    $g = $f(1);
    $r = $g("x");
    /** @var \Closure<B>(B): B */
    $id = null;
    $captured = $f($id);
    $s = $captured(5);

    assertType('Closure<A>(A):list{A, 1}', $paired);
    assertType('Closure<A>(A):Closure<B>(B):(A|B)', $f); // SKIP: PHPantom gives `Closure<A>(A): (Closure<B>(B): (A|B))`
    assertType('Closure<B>(B):(1|B)', $g);
    assertType('\'x\'|1', $r);
    assertType('Closure<B2>(B2):(B2|Closure<B>(B):B)', $captured); // SKIP: PHPantom gives `Closure<B>(B): ((Closure<B>(B): B)|B)`
    assertType('5|Closure<B>(B):B', $s);
}
