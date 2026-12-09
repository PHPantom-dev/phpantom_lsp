<?php
// Source: Psalm ClosureTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: byRefUseVar
namespace PsalmTest_closure_1 {
    $doNotContaminate = 123;

    $test = 123;

    $testBefore = $test;

    $testInsideBefore = null;
    $testInsideAfter = null;

    $v = function () use (&$test, &$testInsideBefore, &$testInsideAfter, $doNotContaminate): void {
        $testInsideBefore = $test;
        $test = "test";
        $testInsideAfter = $test;

        $doNotContaminate = "test";
    };

    assertType('123', $testBefore);
    assertType('\'test\'|123|null', $testInsideBefore);
    assertType('\'test\'|null', $testInsideAfter);
    assertType('\'test\'|123', $test);
    assertType('123', $doNotContaminate);
}

// Test: varReturnType
namespace PsalmTest_closure_2 {
    $add_one = function(int $a) : int {
        return $a + 1;
    };

    $a = $add_one(1);

    assertType('int', $a);
}

// Test: varReturnTypeArray
// Requires PHP 7.4
namespace PsalmTest_closure_3 {
    $add_one = fn(int $a) : int => $a + 1;

    $a = $add_one(1);

    assertType('int', $a);
}

// Test: arrayMapClosureVar
namespace PsalmTest_closure_4 {
    $mirror = function(int $i) : int { return $i; };
    $a = array_map($mirror, [1, 2, 3]);

    assertType('list{int, int, int}', $a);
}

// Test: returnsTypedClosureWithClasses
namespace PsalmTest_closure_5 {
    class A {}
    class B {}
    class C {}

    /**
     * @param \Closure(B):A $f
     * @param \Closure(C):B $g
     *
     * @return \Closure(C):A
     */
    function foo(\Closure $f, \Closure $g) : \Closure {
        return function (C $x) use ($f, $g) : A {
            return $f($g($x));
        };
    }

    $a = foo(
        function(B $b) : A { return new A;},
        function(C $c) : B { return new B;}
    )(new C);

    assertType('A', $a);
}

// Test: returnsTypedClosureWithSubclassParam
namespace PsalmTest_closure_6 {
    class A {}
    class B {}
    class C {}
    class C2 extends C {}

    /**
     * @param \Closure(B):A $f
     * @param \Closure(C):B $g
     *
     * @return \Closure(C2):A
     */
    function foo(\Closure $f, \Closure $g) : \Closure {
        return function (C $x) use ($f, $g) : A {
            return $f($g($x));
        };
    }

    $a = foo(
        function(B $b) : A { return new A;},
        function(C $c) : B { return new B;}
    )(new C2);

    assertType('A', $a);
}

// Test: returnsTypedClosureWithParentReturn
namespace PsalmTest_closure_7 {
    class A {}
    class B {}
    class C {}
    class A2 extends A {}

    /**
     * @param \Closure(B):A2 $f
     * @param \Closure(C):B $g
     *
     * @return \Closure(C):A
     */
    function foo(\Closure $f, \Closure $g) : \Closure {
        return function (C $x) use ($f, $g) : A2 {
            return $f($g($x));
        };
    }

    $a = foo(
        function(B $b) : A2 { return new A2;},
        function(C $c) : B { return new B;}
    )(new C);

    assertType('A', $a);
}

// Test: singleLineClosures
namespace PsalmTest_closure_8 {
    $a = function() : \Closure { return function() : string { return "hello"; }; };
    $b = $a()();

    // PHPantom is more precise than Psalm here: the inner closure's body
    // returns the literal 'hello', narrower than its declared `: string`.
    assertType('"hello"', $b);
}

// Test: CallableWithArrayMap
namespace PsalmTest_closure_9 {
    /**
     * @psalm-template T
     * @param class-string<T> $className
     * @return callable(...mixed):T
     */
    function maker(string $className) {
       return function(...$args) use ($className) {
          /** @psalm-suppress MixedMethodCall */
          return new $className(...$args);
       };
    }
    $maker = maker(\stdClass::class);
    $result = array_map($maker, ["abc"]);

    assertType('list{stdClass}', $result);
}

// Test: templateShenanigans
// Requires PHP 8.1
namespace PsalmTest_closure_10 {
    class inner {}
    class b {
        public inner $key;

        public function __construct() {
            $this->key = new inner;
        }
    }

    /**
     * @template-covariant TKey as array-key
     * @template TValue as b
     */
    class a {
        /**
         * @template TMappedValue
         *
         * @param (\Closure(TValue): TMappedValue)|true $callback Callback or null
         *
         * @return list<$callback is true ? array : TMappedValue>
         */
        public function toArray1(\Closure|true $callback): array {
            return [];
        }
        /**
         * @template TMappedValue
         * @template T as (\Closure(TValue): TMappedValue)
         *
         * @param T $callback Callback or null
         *
         * @return list<TMappedValue>
         */
        public function toArray2(\Closure $callback): array {
            return [];
        }
        /**
         * @template TMappedValue
         *
         * @param (\Closure(TValue): TMappedValue) $callback Callback or null
         *
         * @return list<TMappedValue>
         */
        public function toArray3(\Closure $callback): array {
            return [];
        }
    }

    $a = (new a)->toArray1(static fn ($obj) => $obj->key);

    $b = (new a)->toArray2(static fn ($obj) => $obj->key);

    $c = (new a)->toArray3(static fn ($obj) => $obj->key);

    assertType('list<inner>', $a);
    assertType('list<inner>', $b);
    assertType('list<inner>', $c);
}

// Test: CallableWithArrayReduce
namespace PsalmTest_closure_11 {
    /**
     * @return callable(int, int): int
     */
    function maker() {
       return function(int $sum, int $e) {
          return $sum + $e;
       };
    }
    $maker = maker();
    $result = array_reduce([1, 2, 3], $maker, 0);

    assertType('int', $result);
}

// Test: FirstClassCallable:NamedFunction:is_int
// Requires PHP 8.1
namespace PsalmTest_closure_12 {
    $closure = is_int(...);
    $result = $closure(1);

    // PHPantom is more precise than Psalm here, as PHPStan is: `1` is an
    // `int`, so the check passes.
    assertType('true', $result);
}

// Test: FirstClassCallable:InstanceMethod:UserDefined
// Requires PHP 8.1
namespace PsalmTest_closure_13 {
    class Test {
        public function __construct(private readonly string $string) {
        }

        public function length(): int {
            return strlen($this->string);
        }
    }
    $test = new Test("test");
    $closure = $test->length(...);
    $length = $closure();

    assertType('int', $length);
}

// Test: FirstClassCallable:InstanceMethod:Expr
// Requires PHP 8.1
namespace PsalmTest_closure_14 {
    class Test {
        public function __construct(private readonly string $string) {
        }

        public function length(): int {
            return strlen($this->string);
        }
    }
    $test = new Test("test");
    $method_name = "length";
    $closure = $test->$method_name(...);
    $length = $closure();

    assertType('int', $length);
}

// Test: FirstClassCallable:InstanceMethod:BuiltIn
// Requires PHP 8.1
namespace PsalmTest_closure_15 {
    $queue = new \SplQueue;
    $closure = $queue->count(...);
    $count = $closure();

    // The stubs declare `SplQueue::count()` as `int<0, max>`.
    assertType('int<0, max>', $count);
}

// Test: FirstClassCallable:StaticMethod
// Requires PHP 8.1
namespace PsalmTest_closure_16 {
    class Test {
        public static function length(string $param): int {
            return strlen($param);
        }
    }
    $closure = Test::length(...);
    $length = $closure("test");

    assertType('int', $length);
}

// Test: FirstClassCallable:StaticMethod:Expr
// Requires PHP 8.1
namespace PsalmTest_closure_17 {
    class Test {
        public static function length(string $param): int {
            return strlen($param);
        }
    }
    $method_name = "length";
    $closure = Test::$method_name(...);
    $length = $closure("test");

    assertType('int', $length);
}

// Test: FirstClassCallable:InvokableObject
// Requires PHP 8.1
namespace PsalmTest_closure_18 {
    class Test {
        public function __invoke(string $param): int {
            return strlen($param);
        }
    }
    $test = new Test();
    $closure = $test(...);
    $length = $closure("test");

    assertType('int', $length);
}

// Test: FirstClassCallable:MagicInstanceMethod
// Requires PHP 8.1
namespace PsalmTest_closure_19 {
    /**
     * @method int length()
     */
    class Test {
        public function __construct(private readonly string $string) {
        }

        public function __call(string $name, array $args): mixed {
            return match ($name) {
                "length" => strlen($this->string),
                default => throw new \Error("Undefined method"),
            };
        }
    }
    $test = new Test("test");
    $closure = $test->length(...);
    $length = $closure();

    assertType('int', $length);
}

// Test: FirstClassCallable:MagicStaticMethod
// Requires PHP 8.1
namespace PsalmTest_closure_20 {
    /**
     * @method static int length(string $length)
     */
    class Test {
        public static function __callStatic(string $name, array $args): mixed {
            return match ($name) {
                "length" => strlen((string) $args[0]),
                default => throw new \Error("Undefined method"),
            };
        }
    }
    $closure = Test::length(...);
    $length = $closure("test");

    assertType('int', $length);
}

// Test: FirstClassCallable:WithArrayMap
// Requires PHP 8.1
namespace PsalmTest_closure_21 {
    $array = [1, 2, 3];
    $closure = fn (int $value): int => $value * $value;
    $result1 = array_map((new \SplQueue())->enqueue(...), $array);
    $result2 = array_map(strval(...), $array);
    $result3 = array_map($closure(...), $array);

    assertType('list{null, null, null}', $result1);
    // PHPantom is more precise than Psalm here, as PHPStan is: `strval`
    // folds each literal entry it is handed.
    assertType("list{'1', '2', '3'}", $result2);
    assertType('list{int, int, int}', $result3);
}

// Test: FirstClassCallable:AssignmentVisitorMap
// Requires PHP 8.1
namespace PsalmTest_closure_22 {
    class Test {
        /** @var list<\Closure():void> */
        public array $handlers = [];

        public function register(): void {
            foreach ([1, 2, 3] as $index) {
                $this->push($this->handler(...));
            }
        }

        /**
         * @param \Closure():void $closure
         * @return void
         */
        private function push(\Closure $closure): void {
            $this->handlers[] = $closure;
        }

        private function handler(): void {
        }
    }

    $test = new Test();
    $test->register();
    $handlers = $test->handlers;

    assertType('list<Closure():void>', $handlers);
}

// Test: FirstClassCallable:Method:Asserted
// Requires PHP 8.1
namespace PsalmTest_closure_23 {
    $r = false;
    /** @var object $o */;
    /** @var string $m */;
    if (method_exists($o, $m)) {
        $r = $o->$m(...);
    }

    assertType('Closure|false', $r);
}

// Test: closureParamDefaultingToNullStaysMixedWhereTheExpectedCallablePassesMixed
namespace PsalmTest_closure_24 {
    /** @param callable(mixed): void $c */
    function takeMixed(callable $c): void {}

    takeMixed(static function ($s = null): void {
        assertType('mixed', $s);
        echo $s->foo();
        echo strlen($s);
    });

}

// Test: byRefClosureCapturedVariableDoesNotGetWhatAPreviousCallLeftInAParam
namespace PsalmTest_closure_25 {
    function takesInt(int $i): void {}

    $o = 0;
    $c = function (int $x) use (&$o): void {
        takesInt($o);
        $o = $x;
        $x = "s";
    };
    $c(1);

    assertType('int', $o);
}

// Test: instanceofAnInterfaceExcludesTheFinalClosure
namespace PsalmTest_closure_26 {
    interface K {}
    /** @return K|\Closure */
    function getC() {
        return function (): void {};
    }
    $c = getC();
    if ($c instanceof K) {
        $d = $c;
    } else {
        $d = null;
    }

    assertType('K|null', $d);
}

// Test: closureGetCurrentSinceEightFive
// Requires PHP 8.5
namespace PsalmTest_closure_27 {
    $fib = static function (int $n): int {
        $self = \Closure::getCurrent();
        return $n < 2 ? $n : $self($n - 1) + $self($n - 2);
    };
    $result = $fib(10);

    assertType('int', $result);
}

// Test: closureFallingOffItsEndReturnsNull
namespace PsalmTest_closure_28 {
    $f = function(int $x) {
        if ($x > 0) {
            return "a";
        }
    };
    $r = $f(1);
    $m = array_map($f, [1, 2]);

    assertType('\'a\'|null', $r);
    assertType('list{\'a\'|null, \'a\'|null}', $m);
}

// Test: closureFallingOffALoopReturnsNull
namespace PsalmTest_closure_29 {
    /** @var list<int> */
    $a = [];
    $f = function() use ($a) {
        foreach ($a as $x) {
            return $x;
        }
    };
    $r = $f();

    assertType('int|null', $r);
}

// Test: closureFallingOffASwitchWithoutDefaultReturnsNull
namespace PsalmTest_closure_30 {
    $f = function(int $x) {
        switch ($x) {
            case 1:
                return "a";
            case 2:
                return "b";
        }
    };
    $r = $f(1);

    assertType('\'a\'|\'b\'|null', $r);
}

// Test: closureReturningOnEveryPathDoesNotReturnNull
namespace PsalmTest_closure_31 {
    $f = function(int $x) {
        if ($x > 0) {
            return "a";
        } else {
            return "b";
        }
    };
    $r = $f(1);

    assertType('\'a\'|\'b\'', $r);
}

// Test: closureEndingWithAThrowDoesNotReturnNull
namespace PsalmTest_closure_32 {
    $f = function(int $x) {
        if ($x > 0) {
            return "a";
        }
        throw new \RuntimeException();
    };
    $r = $f(1);

    assertType('\'a\'', $r);
}

// Test: closureEndingWithAnExitDoesNotReturnNull
namespace PsalmTest_closure_33 {
    $f = function(int $x) {
        if ($x > 0) {
            return "a";
        }
        exit(1);
    };
    $r = $f(1);

    assertType('\'a\'', $r);
}

// Test: closureEndingWithANeverReturningCallDoesNotReturnNull
// Requires PHP 8.1
namespace PsalmTest_closure_34 {
    function fail(): never {
        throw new \RuntimeException();
    }
    $f = function(int $x) {
        if ($x > 0) {
            return "a";
        }
        fail();
    };
    $r = $f(1);

    assertType('\'a\'', $r);
}

// Test: closureEndingWithAnExhaustiveSwitchDoesNotReturnNull
namespace PsalmTest_closure_35 {
    $f = function(int $x) {
        switch ($x) {
            case 1:
                return "a";
            default:
                return "b";
        }
    };
    $r = $f(1);

    assertType('\'a\'|\'b\'', $r);
}

// Test: closureEndingWithATryReturningOnEveryPathDoesNotReturnNull
namespace PsalmTest_closure_36 {
    $f = function(int $x) {
        try {
            if ($x > 0) {
                return "a";
            }
            return "b";
        } catch (\Exception $e) {
            return "c";
        }
    };
    $r = $f(1);

    assertType('\'a\'|\'b\'|\'c\'', $r);
}

// Test: closureWithoutReturnValueStaysVoid
namespace PsalmTest_closure_37 {
    $f = function(int $x) {
        if ($x > 0) {
            echo $x;
            return;
        }
    };

    assertType('Closure(int):void', $f);
}

// Test: arrowFunctionDoesNotReturnImplicitNull
namespace PsalmTest_closure_38 {
    $f = fn(int $x) => $x > 0 ? "a" : "b";
    $r = $f(1);

    assertType('\'a\'|\'b\'', $r);
}

// Test: closureEndingWithADoWhileAlwaysReturningDoesNotReturnNull
namespace PsalmTest_closure_39 {
    $f = function() {
        do {
            return "a";
        } while (false);
    };
    $r = $f();

    assertType('\'a\'', $r);
}

// Test: closureEndingAfterExhaustiveTypeChecksDoesNotReturnNull
// Requires PHP 8.0
namespace PsalmTest_closure_40 {
    $f = function(int|string $x) {
        if (is_int($x)) {
            return 1;
        }
        if (is_string($x)) {
            return 2;
        }
    };
    $r = $f(1);

    assertType('1|2', $r);
}

// Test: closureEndingAfterALoopOfExhaustiveTypeChecksStillReturnsNull
// Requires PHP 8.0
namespace PsalmTest_closure_41 {
    $f = function(int|string $x, array $a) {
        foreach ($a as $_) {
            if (is_int($x)) {
                continue;
            }
            if (is_string($x)) {
                continue;
            }
        }
        if (rand(0, 1)) {
            return 1;
        }
    };
    $r = $f(1, []);

    assertType('1|null', $r);
}

// Test: closureEndingAfterAnImpossibleBranchThatDoesNotLeaveStillReturnsNull
namespace PsalmTest_closure_42 {
    $f = function(int $x) {
        if (is_string($x)) {
            echo "never";
        }
        if (rand(0, 1)) {
            return 1;
        }
    };
    $r = $f(1);

    assertType('1|null', $r);
}

// Test: byRefCapturedIntKeepsItsPrecisionInTheEnclosingScopeWhenTheClosureOnlyReadsIt
namespace PsalmTest_closure_43 {
    $i = 0;
    $cb = function () use (&$i): int {
        return $i;
    };

    assertType('0', $i);
}

// Test: byRefCapturedArrayShapeKeepsItsLiteralsInTheEnclosingScope
namespace PsalmTest_closure_44 {
    $state = ["k" => "idle"];
    $callback = function () use (&$state): void {
        echo $state["k"];
    };

    assertType('array{k: \'idle\'}', $state);
}

// Test: calledClosureWritesAByRefCaptureAssignedAfterItWasCreated
namespace PsalmTest_closure_45 {
    $set = function (int $value) use (&$total): void {
        $total = $value;
    };
    $total = 0;
    $set(5);

    $seen = [0];
    $add = function (int $id) use (&$seen): void {
        $seen[] = $id;
    };
    $seen = [];
    array_map($add, [1, 2]);

    assertType('int', $total);
    assertType('list{0?: int, 1?: int, ...<int>}', $seen); // SKIP: PHPantom gives `array{}`
}

// Test: calledClosureLeavesAByRefCaptureItOnlyReadsAsAssigned
namespace PsalmTest_closure_46 {
    $get = function () use (&$total): int {
        return (int) $total;
    };
    $total = 0;
    $get();

    assertType('0', $total);
}

// Test: calledClosureKeepsTheFalseOfADeclaredUnionItWritesOnSomePaths
namespace PsalmTest_closure_47 {
    /** @param false|string $x */
    function run($x): void {
        $f = static function () use (&$x): void {
            if (rand(0, 1)) {
                $x = "y";
            }
        };
        $f();
        assertType('false|string', $x);
    }

}

// Test: closureByRefWriteInAFinallyIsKept
namespace PsalmTest_closure_48 {
    $i = 0;

    $f = function () use (&$i): int {
        try {
            if (rand(0, 1)) {
                $i = 5;

                return 0;
            }
        } finally {
            echo "done";
        }

        return 1;
    };

    assertType('0|5', $i);
}

// Test: useOfAMixedDefinedByAPreviousIterationKeepsMixed
namespace PsalmTest_closure_49 {
    function f(array $xs): void {
        foreach ($xs as $x) {
            $f = function () use ($a): void {
                assertType('mixed', $a);
                if (!isset($a)) {
                    echo "first";
                }
            };
            $f();
            $a = $x;
        }
    }

}

// Test: closureByRefWriteBeforeEachReturnIsKept
namespace PsalmTest_closure_50 {
    $count = 0;

    $f = static function (int $x) use (&$count): int {
        if ($x === 1) {
            $count = 5;

            return 0;
        }

        if ($x === 2) {
            $count = 7;

            return 1;
        }

        return $x;
    };

    assertType('0|5|7', $count);
}

// Test: closureByRefVariableNotWrittenBeforeAReturnKeepsItsType
namespace PsalmTest_closure_51 {
    $flag = false;
    $other = 1;

    $f = static function (int $x) use (&$flag, &$other): int {
        if ($x === 1) {
            $other = 2;

            return 0;
        }

        return $x;
    };

    // Psalm says `int`. PHPantom is more precise: it keeps the literal.
    assertType('1|2', $other);
}

// Test: FirstClassCallable:UndefinedStringStaticMethod
// Requires PHP 8.1
namespace PsalmTest_closure_52 {
    class C {}

    $closure = "C::missing"(...);

    assertType('Closure', $closure);
}

// Test: FirstClassCallable:InstanceMethod:InheritedStaticReturnType
// Requires PHP 8.1
namespace PsalmTest_closure_53 {
    class Items {
        /** @return static */
        public function make() {
            return $this;
        }
    }

    final class SubItems extends Items {
        #[\Override]
        public function make() {
            return $this;
        }
    }

    $items = new SubItems();
    $make = $items->make(...);
    $result = $make();

    assertType('Closure():SubItems', $make);
    assertType('SubItems', $result);
}

// Test: FirstClassCallable:InstanceMethod:InheritedTemplate
// Requires PHP 8.1
namespace PsalmTest_closure_54 {
    interface Identity {
        /**
         * @template T
         * @param T $x
         * @return T
         */
        public function id($x);
    }

    final class Same implements Identity {
        #[\Override]
        public function id($x) {
            return $x;
        }
    }

    $same = new Same();
    $id = $same->id(...);
    $result = $id("s");

    assertType('Closure(mixed):mixed', $id); // SKIP: PHPantom gives `Closure(T): mixed`
    // Psalm says `string`. PHPantom is more precise: it keeps the literal.
    assertType('\'s\'', $result);
}

// Test: FirstClassCallable:ParentMagicInstanceMethod
// Requires PHP 8.1
namespace PsalmTest_closure_55 {
    /** @method string has(string $s) */
    class Base {
        public function __call(string $name, array $args): string { return "x"; }
    }
    final class Child extends Base {
        public function test(): void {
            $fcc = parent::has(...);
            assertType('Closure(string):string', $fcc);
        }
    }

}

// Test: FirstClassCallable:InheritedStaticMethod:LiteralExpr
// Requires PHP 8.1
namespace PsalmTest_closure_56 {
    class ParentClass {
        public static function inherited(string $s): int { return strlen($s); }
    }
    final class Child extends ParentClass {}
    $c = Child::{"inherited"}(...);

    assertType('Closure(string):int', $c);
}

// Test: FirstClassCallable:InheritedInstanceMethod:LiteralExpr
// Requires PHP 8.1
namespace PsalmTest_closure_57 {
    class ParentClass {
        public function inherited(string $s): int { return strlen($s); }
    }
    final class Child extends ParentClass {}
    $c = (new Child)->{"inherited"}(...);

    assertType('Closure(string):int', $c);
}

// Test: FirstClassCallable:InstanceMethod:ClassTemplatesAndStatic
// Requires PHP 8.1
namespace PsalmTest_closure_58 {
    class Model {}

    /** @template TModel of Model */
    final class Builder {
        /** @return Builder<TModel> */
        public function has(string $relation): self { return $this; }

        /** @param TModel $model */
        public function save(Model $model): void {}
    }

    /** @template T */
    class Collection {
        public function filter(): static { return $this; }
    }

    /** @extends Collection<int> */
    final class FinalCollection extends Collection {}

    /** @var Builder<Model> $builder */;
    /** @var Collection<int> $collection */;
    /** @var FinalCollection $final_collection */;
    $has = $builder->has(...);
    $save = $builder->save(...);
    $filter = $collection->filter(...);
    $final_filter = $final_collection->filter(...);

    assertType('Closure(string):Builder<Model>', $has);
    assertType('Closure(Model):void', $save);
    assertType('Closure():Collection<int>', $filter);
    assertType('Closure():FinalCollection', $final_filter);
}

// Test: FirstClassCallable:StaticMethod:PassedToTemplatedCallableParam
// Requires PHP 8.1
namespace PsalmTest_closure_59 {
    final class Util {
        /**
         * @template V
         * @param V $v
         * @return list<V>
         */
        public static function listOf(mixed $v): array { return [$v]; }
    }

    /**
     * @template A
     * @template B
     * @param list<A> $list
     * @param callable(A):B $f
     * @return list<B>
     */
    function mapList(array $list, callable $f): array { return array_map($f, $list); }

    /** @var list<int> $ints */;
    $mapped = mapList($ints, Util::listOf(...));

    assertType('list<list<int>>', $mapped);
}

// Test: FirstClassCallable:MethodTemplatesBoundByArrayMap
// Requires PHP 8.1
namespace PsalmTest_closure_60 {
    final class Util {
        /**
         * @template V
         * @param V $v
         * @return list<V>
         */
        public static function listOf(mixed $v): array { return [$v]; }

        /**
         * @template V
         * @param V $v
         * @return list<V>
         */
        public function instanceListOf(mixed $v): array { return [$v]; }
    }

    /** @var list<int> $ints */;
    $util = new Util();
    $static_mapped = array_map(Util::listOf(...), $ints);
    $instance_mapped = array_map($util->instanceListOf(...), $ints);

    assertType('list<list<int>>', $static_mapped);
    assertType('list<list<int>>', $instance_mapped); // SKIP: PHPantom gives `list<list<mixed>>`
}

// Test: FirstClassCallable:InstanceMethod:UnresolvedClassTemplates
// Requires PHP 8.1
namespace PsalmTest_closure_61 {
    /** @template T of scalar */
    final class Box {
        /** @param T $v */
        public function __construct(private mixed $v) {}

        /** @return T */
        public function get(): mixed { return $this->v; }

        /** @return \Closure():T */
        public function getter(): \Closure { return $this->get(...); }
    }

    /**
     * @template T of scalar
     * @param Box<T> $box
     * @return \Closure():T
     */
    function getter(Box $box): \Closure {
        return $box->get(...);
    }

    /** @var Box $raw */;
    $raw_get = $raw->get(...);

    assertType('Closure():scalar', $raw_get);
}

// Test: FirstClassCallable:InstanceMethod:InheritedTemplatesAndInterface
// Requires PHP 8.1
namespace PsalmTest_closure_62 {
    /** @template T */
    class Collection {
        /** @return T */
        public function first(): mixed { throw new \Exception(); }
    }

    /** @extends Collection<string> */
    final class Strings extends Collection {}

    /** @template T */
    interface Repository {
        /** @return T */
        public function find(int $id): mixed;

        public function fresh(): static;
    }

    /** @var Strings $strings */;
    /** @var Repository<int> $repository */;
    $first = $strings->first(...);
    $find = $repository->find(...);
    $fresh = $repository->fresh(...);

    assertType('Closure():string', $first);
    assertType('Closure(int):int', $find);
    assertType('Closure():Repository<int>', $fresh);
}

// Test: FirstClassCallable:InstanceMethod:PassedToTemplatedCallableParam
// Requires PHP 8.1
namespace PsalmTest_closure_63 {
    /** @template T */
    final class Box {
        /** @return T */
        public function get(): mixed { throw new \Exception(); }

        /**
         * @template U
         * @param U $u
         * @return list<U>
         */
        public function wrap(mixed $u): array { return [$u]; }
    }

    /**
     * @template R
     * @param callable():R $f
     * @return R
     */
    function call(callable $f): mixed { return $f(); }

    /**
     * @template A
     * @template B
     * @param list<A> $list
     * @param callable(A):B $f
     * @return list<B>
     */
    function mapList(array $list, callable $f): array { return array_map($f, $list); }

    /** @var Box<int> $box */;
    /** @var list<int> $ints */;
    $result = call($box->get(...));
    $lists = mapList($ints, $box->wrap(...));

    assertType('int', $result);
    assertType('list<list<int>>', $lists); // SKIP: PHPantom gives `list<list<mixed>>`
}

// Test: FirstClassCallable:InstanceMethod:LiteralName
// Requires PHP 8.1
namespace PsalmTest_closure_64 {
    /** @template T */
    final class Box {
        /** @return T */
        public function get(): mixed { throw new \Exception(); }
    }

    /** @var Box<int> $box */;
    $get = $box->{"get"}(...);

    assertType('Closure():int', $get);
}

// Test: FirstClassCallable:StaticMethod:ClassTemplatesAndStatic
// Requires PHP 8.1
namespace PsalmTest_closure_65 {
    /** @template T */
    abstract class Collection {
        /** @return T */
        public static function one(): mixed { throw new \Exception(); }

        public static function make(): static { throw new \Exception(); }
    }

    /** @extends Collection<int> */
    class Ints extends Collection {
        public function test(): void {
            $static_make = static::make(...);
            assertType('Closure():(Ints&static)', $static_make); // SKIP: PHPantom gives `Closure(): static(Ints)`
            $self_make = self::make(...);
            assertType('Closure():(Ints&static)', $self_make); // SKIP: PHPantom gives `Closure(): static(Ints)`
            $parent_one = parent::one(...);
            assertType('Closure():int', $parent_one);
        }
    }

    final class FinalInts extends Ints {}

    $one = Ints::one(...);
    $literal_one = Ints::{"one"}(...);
    $make = Ints::make(...);
    $final_make = FinalInts::make(...);

    assertType('Closure():int', $one);
    assertType('Closure():int', $literal_one);
    assertType('Closure():Ints', $make);
    assertType('Closure():FinalInts', $final_make);
}

// Test: FirstClassCallable:MixinAndPseudoMethods
// Requires PHP 8.1
namespace PsalmTest_closure_66 {
    /** @template T */
    final class Inner {
        /** @return T */
        public function get(): mixed { throw new \Exception(); }

        /** @param T $t */
        public function put(mixed $t): void {}
    }

    /**
     * @template T
     * @mixin Inner<T>
     */
    final class Outer {
        public function __call(string $name, array $args): mixed { return null; }
    }

    /**
     * @template T
     * @method T pseudoGet()
     * @method static T pseudoOne()
     */
    class Magic {
        public function __call(string $name, array $args): mixed { return null; }
        public static function __callStatic(string $name, array $args): mixed { return null; }
    }

    /** @extends Magic<int> */
    final class IntMagic extends Magic {}

    /** @var Outer<float> $outer */;
    /** @var IntMagic $magic */;
    $mixin_get = $outer->get(...);
    $mixin_put = $outer->put(...);
    $pseudo_get = $magic->pseudoGet(...);
    $pseudo_one = IntMagic::pseudoOne(...);

    assertType('Closure():float', $mixin_get);
    assertType('Closure(float):void', $mixin_put);
    assertType('Closure():int', $pseudo_get);
    assertType('Closure():int', $pseudo_one);
}

// Test: FirstClassCallable:InheritedMethodReturningParent
// Requires PHP 8.1
namespace PsalmTest_closure_67 {
    class Base {}

    class A extends Base {
        public function m(): parent { return new Base; }

        /** @return list<parent> */
        public function l(): array { return [new Base]; }
    }

    final class B extends A {}

    /** @var B $b */;
    $direct = $b->m();
    $fcc = $b->m(...);
    $literal = $b->{"m"}(...);
    $literal_list = $b->{"l"}(...);

    assertType('Base', $direct);
    assertType('Closure():Base', $fcc);
    assertType('Closure():Base', $literal);
    assertType('Closure():list<Base>', $literal_list);
}

// Test: FirstClassCallable:StaticReturnTypeResolved
// Requires PHP 8.1
namespace PsalmTest_closure_68 {
    class P {
        /** @return static */
        public static function make() { return new static(); }
    }
    final class S extends P {}
    $f = S::make(...);
    $c = $f();

    assertType('S', $c);
}

// Test: recursiveClosureCalledThroughItsByReferenceUseHasItsOwnReturnType
namespace PsalmTest_closure_69 {
    $factorial = function (int $x) use (&$factorial): int {
        if ($x === 1) {
            return 1;
        }

        return $x * $factorial($x - 1);
    };

    $result = $factorial(5);

    assertType('int', $result);
}

// Test: fromCallableOfAClassStringMethodReturningStaticIsTheClassItself
// Requires PHP 8.1
namespace PsalmTest_closure_70 {
    class P {
        /** @return static */
        public static function make() {
            return new static();
        }
    }

    $viaArray = \Closure::fromCallable([P::class, "make"]);
    $viaString = \Closure::fromCallable("P::make");
    $direct = P::make(...);

    assertType('Closure():P', $viaArray);
    assertType('Closure():P', $viaString); // SKIP: PHPantom gives `Closure`
    assertType('Closure():P', $direct);
}

// Test: firstClassCallableOfMethodWithParamConditionalReturn
// Requires PHP 8.1
namespace PsalmTest_closure_71 {
    final class C {
        /** @return ($x is string ? int : bool) */
        public function m(string|int $x): int|bool {
            return is_string($x) ? 1 : true;
        }

        /** @return ($x is string ? int : bool) */
        public static function s(string|int $x): int|bool {
            return is_string($x) ? 1 : true;
        }
    }

    function check(C $c): void {
        $method = $c->m(...);
        $viaMethod = $method('a');
        assertType('int', $viaMethod);

        $static = C::s(...);
        $viaStatic = $static('a');
        assertType('int', $viaStatic);

        $fromCallable = \Closure::fromCallable([$c, 'm']);
        $viaFromCallable = $fromCallable('a');
        assertType('int', $viaFromCallable);
    }

}

// Test: FirstClassCallable:MethodForwardedToCallResolvesStaticAndClassTemplates
// Requires PHP 8.1
namespace PsalmTest_closure_72 {
    /** @psalm-no-seal-methods */
    abstract class Base {
        public function __call(string $name, array $args): static {
            return $this;
        }
    }

    final class Child extends Base {
        public function hello(): string {
            return "";
        }
    }

    /**
     * @template T
     * @psalm-no-seal-methods
     */
    final class Box {
        /** @param T $v */
        public function __construct(private mixed $v) {}

        /** @return T */
        public function __call(string $name, array $args): mixed {
            return $this->v;
        }
    }

    /** @return Box<int> */
    function intBox(): Box {
        return new Box(1);
    }

    $viaStatic = (new Child())->x(...)();
    $hello = $viaStatic->hello();
    $viaTemplate = intBox()->x(...)();

    assertType('Child', $viaStatic);
    assertType('string', $hello);
    assertType('int', $viaTemplate);
}

// Test: FirstClassCallable:MethodForwardedToCallOfAnUnsealedClass
// Requires PHP 8.1
namespace PsalmTest_closure_73 {
    /** @psalm-no-seal-methods */
    final class Dynamic {
        public function __call(string $name, array $args): int {
            return 1;
        }

        private function hidden(): string {
            return "";
        }
    }

    $d = new Dynamic();
    $missing = $d->missing(...);
    $hidden = $d->hidden(...);
    $direct = $d->missing(1);
    $viaCallable = $missing(1);
    $viaHidden = $hidden();

    assertType('int', $direct);
    assertType('int', $viaCallable);
    assertType('int', $viaHidden); // SKIP: PHPantom gives `string`
}

// Test: closureThatFallsThroughAfterAThrowReturnsVoid
// Requires PHP 8.1
namespace PsalmTest_closure_74 {
    /**
     * @template T
     * @param callable():T $f
     * @return T
     */
    function wrap(callable $f): mixed {
        return $f();
    }

    $ok = (bool) rand(0, 1);
    $f = function () use ($ok): void {
        if (!$ok) {
            throw new \RuntimeException();
        }
    };
    wrap($f);
    $after = 1;

    // Psalm says `int`. PHPantom is more precise: it keeps the literal.
    assertType('1', $after);
}

// Test: closureThatFallsThroughAfterAThrowOrExitIsNotNever
// Requires PHP 8.1
namespace PsalmTest_closure_75 {
    $ok = (bool) rand(0, 1);
    $declared = function () use ($ok): void {
        if (!$ok) {
            throw new \RuntimeException();
        }
    };
    $inferred = function () use ($ok) {
        if (!$ok) {
            throw new \RuntimeException();
        }
    };
    $exits = function () use ($ok): void {
        if (!$ok) {
            exit(1);
        }
    };
    $elseBranch = function () use ($ok): void {
        if (!$ok) {
            throw new \RuntimeException();
        } else {
            echo "x";
        }
    };
    $afterwards = function () use ($ok): void {
        if (!$ok) {
            throw new \RuntimeException();
        }
        echo "x";
    };

    assertType('Closure():void', $declared);
    assertType('Closure():void', $inferred);
    assertType('Closure():void', $exits);
    assertType('Closure():void', $elseBranch);
    assertType('Closure():void', $afterwards);
}

// Test: closureThatAlwaysExitsStaysNever
// Requires PHP 8.1
namespace PsalmTest_closure_76 {
    $ok = (bool) rand(0, 1);
    $throws = function () { throw new \RuntimeException(); };
    $both = function () use ($ok) {
        if ($ok) {
            throw new \RuntimeException();
        } else {
            exit(1);
        }
    };

    assertType('Closure():never', $throws);
    assertType('Closure():never', $both);
}
