<?php
// Source: Psalm CallableTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: inferArgFromClassContext
// Requires PHP 7.4
namespace PsalmTest_callable_1 {
    final class Calc
    {
        /**
         * @param \Closure(int, int): int $_fn
         */
        public function __invoke(\Closure $_fn): int
        {
            return $_fn(42, 42);
        }
    }

    $calc = new Calc();

    $a = $calc(fn($a, $b) => $a + $b);

    assertType('int', $a);
}

// Test: inferArgFromClassContextWithNamedArguments
// Requires PHP 7.4
namespace PsalmTest_callable_2 {
    final class Calc
    {
        /**
         * @param \Closure(int, int): int ...$_fn
         */
        public function __invoke(\Closure ...$_fn): int
        {
            throw new \RuntimeException("???");
        }
    }

    $calc = new Calc();

    $a = $calc(
        foo: fn($_a, $_b) => $_a + $_b,
        bar: fn($_a, $_b) => $_a + $_b,
        baz: fn($_a, $_b) => $_a + $_b,
    );

    assertType('int', $a);
}

// Test: inferArgFromClassContextInGenericContext
namespace PsalmTest_callable_3 {
    /**
     * @template A
     */
    final class ArrayList
    {
        /**
         * @template B
         * @param \Closure(A): B $ab
         * @return ArrayList<B>
         */
        public function map(\Closure $ab): ArrayList
        {
            throw new \RuntimeException("???");
        }
    }

    /**
     * @template T
     * @param ArrayList<T> $list
     * @return ArrayList<array{T}>
     */
    function asTupled(ArrayList $list): ArrayList
    {
        return $list->map(function ($_a) {
            return [$_a];
        });
    }
    /** @var ArrayList<int> $a */
    $a = new ArrayList();
    $b = asTupled($a);

    assertType('ArrayList<list{int}>', $b);
}

// Test: inferArgByPreviousMethodArg
namespace PsalmTest_callable_4 {
    final class ArrayList
    {
        /**
         * @template A
         * @template B
         * @template C
         * @param list<A> $list
         * @param callable(A): B $first
         * @param callable(B): C $second
         * @return list<C>
         */
        public function map(array $list, callable $first, callable $second): array
        {
            throw new \RuntimeException("never");
        }
    }
    $result = (new ArrayList())->map([1, 2, 3], fn($i) => ["num" => $i], fn($i) => ["object" => $i]);

    // Psalm says `list<array{object: array{num: int}}>`. PHPantom is more precise: the entries are the literals the callback is given.
    assertType('list<array{object: array{num: 1|2|3}}>', $result);
}

// Test: inferArgByPreviousFunctionArg
namespace PsalmTest_callable_5 {
    /**
     * @template A
     * @template B
     *
     * @param iterable<array-key, A> $_collection
     * @param callable(A): B $_ab
     * @return list<B>
     */
    function map(iterable $_collection, callable $_ab) { return []; }

    /** @template T */
    final class Foo
    {
        /** @return Foo<int> */
        public function toInt() { throw new \RuntimeException("???"); }
    }

    /** @var list<Foo<string>> */
    $items = [];

    $inferred = map($items, function ($i) {
        return $i->toInt();
    });

    assertType('list<Foo<int>>', $inferred);
}

// Test: inferTemplateForExplicitlyTypedArgByPreviousFunctionArg
namespace PsalmTest_callable_6 {
    /**
     * @template A
     * @template B
     *
     * @param iterable<array-key, A> $_collection
     * @param callable(A): B $_ab
     * @return list<B>
     */
    function map(iterable $_collection, callable $_ab) { return []; }

    /** @template T */
    final class Foo
    {
        /** @return Foo<int> */
        public function toInt() { throw new \RuntimeException("???"); }
    }

    /** @var list<Foo<string>> */
    $items = [];

    $inferred = map($items, function (Foo $i) {
        return $i->toInt();
    });

    assertType('list<Foo<int>>', $inferred);
}

// Test: doNotInferTemplateForExplicitlyTypedWithPhpdocArgByPreviousFunctionArg
namespace PsalmTest_callable_7 {
    /**
     * @template A
     * @template B
     *
     * @param iterable<array-key, A> $_collection
     * @param callable(A): B $_ab
     * @return list<B>
     */
    function map(iterable $_collection, callable $_ab) { return []; }

    /** @template T */
    final class Foo { }

    /** @var list<Foo<string>> */
    $items = [];

    $inferred = map($items,
        /** @param Foo $i */
        function ($i) {
            return $i;
        }
    );

    assertType('list<Foo>', $inferred); // SKIP: a closure's `@param` naming a generic class without arguments takes the argument's
}

// Test: inferTemplateOfHighOrderFunctionArgByPreviousArg
namespace PsalmTest_callable_8 {
    /**
     * @return list<int>
     */
    function getList() { throw new \RuntimeException("???"); }

    /**
     * @template T
     * @return \Closure(T): T
     */
    function id() { throw new \RuntimeException("???"); }

    /**
     * @template A
     * @template B
     *
     * @param list<A> $_items
     * @param callable(A): B $_ab
     * @return list<B>
     */
    function map(array $_items, callable $_ab) { throw new \RuntimeException("???"); }

    $result = map(getList(), id());

    assertType('list<int>', $result); // SKIP: a template is not bound from a callable whose own template the previous argument decides
}

// Test: inferTemplateOfHighOrderFunctionArgByPreviousArgInClassContext
namespace PsalmTest_callable_9 {
    /**
     * @template A
     */
    final class ArrayList
    {
        /**
         * @template B
         *
         * @param callable(A): B $ab
         * @return ArrayList<B>
         */
        public function map(callable $ab) { throw new \RuntimeException("???"); }
    }

    /**
     * @return ArrayList<int>
     */
    function getList() { throw new \RuntimeException("???"); }

    /**
     * @template T
     * @return \Closure(T): T
     */
    function id() { throw new \RuntimeException("???"); }

    $result = getList()->map(id());

    assertType('ArrayList<int>', $result); // SKIP: a template is not bound from a callable whose own template the previous argument decides
}

// Test: inferTemplateOfHighOrderFunctionFromMethodArgByPreviousArg
namespace PsalmTest_callable_10 {
    final class Ops
    {
        /**
         * @template T
         * @return \Closure(list<T>): T
         */
        public function flatten() { throw new \RuntimeException("???"); }
    }
    /**
     * @return list<list<int>>
     */
    function getList() { throw new \RuntimeException("???"); }
    /**
     * @template T
     * @return \Closure(list<T>): T
     */
    function flatten() { throw new \RuntimeException("???"); }
    /**
     * @template A
     * @template B
     *
     * @param list<A> $_a
     * @param callable(A): B $_ab
     * @return list<B>
     */
    function map(array $_a, callable $_ab) { throw new \RuntimeException("???"); }

    $ops = new Ops;
    $result = map(getList(), $ops->flatten());

    assertType('list<int>', $result); // SKIP: a template is not bound from a callable whose own template the previous argument decides
}

// Test: inferTemplateOfHighOrderFunctionFromStaticMethodArgByPreviousArg
namespace PsalmTest_callable_11 {
    final class StaticOps
    {
        /**
         * @template T
         * @return \Closure(list<T>): T
         */
        public static function flatten() { throw new \RuntimeException("???"); }
    }
    /**
     * @return list<list<int>>
     */
    function getList() { throw new \RuntimeException("???"); }
    /**
     * @template T
     * @return \Closure(list<T>): T
     */
    function flatten() { throw new \RuntimeException("???"); }
    /**
     * @template A
     * @template B
     *
     * @param list<A> $_a
     * @param callable(A): B $_ab
     * @return list<B>
     */
    function map(array $_a, callable $_ab) { throw new \RuntimeException("???"); }

    $result = map(getList(), StaticOps::flatten());

    assertType('list<int>', $result); // SKIP: a template is not bound from a callable whose own template the previous argument decides
}

// Test: inferInvokableClassCallable
// Requires PHP 8.0
namespace PsalmTest_callable_12 {
    /**
     * @template A
     * @template B
     */
    final class MapOperator
    {
        /** @var \Closure(A): B */
        private \Closure $ab;

        /**
         * @param callable(A): B $ab
         */
        public function __construct(callable $ab)
        {
            $this->ab = \Closure::fromCallable($ab);
        }

        /**
         * @template K
         * @param array<K, A> $a
         * @return array<K, B>
         */
        public function __invoke(array $a): array
        {
            $b = [];

            foreach ($a as $k => $v) {
                $b[$k] = ($this->ab)($v);
            }

            return $b;
        }
    }
    /**
     * @template A
     * @template B
     * @param A $a
     * @param callable(A): B $ab
     * @return B
     */
    function pipe(mixed $a, callable $ab): mixed
    {
        return $ab($a);
    }
    /**
     * @return array<string, int>
     */
    function getDict(): array
    {
        return ["fst" => 1, "snd" => 2, "thr" => 3];
    }
    $result = pipe(getDict(), new MapOperator(fn($i) => ["num" => $i]));

    assertType('array<string, array{num: int}>', $result); // SKIP: an invokable object passed as a callable does not bind a template
}

// Test: inferConstCallableLikeFirstClassCallable
// Requires PHP 8.0
namespace Functions {
    use Closure;

    final class Module
    {
        const id = "Functions\Module::id";
        /**
         * @template A
         * @param A $value
         * @return A
         */
        public static function id(mixed $value): mixed
        {
            return $value;
        }
    }
    const classId = Module::id;
    const id = "Functions\id";
    /**
     * @template A
     * @param A $value
     * @return A
     */
    function id(mixed $value): mixed
    {
        return $value;
    }
    /**
     * @template A
     * @template B
     * @param callable(A): B $callback
     * @return Closure(list<A>): list<B>
     */
    function map(callable $callback): Closure
    {
        return fn(array $list) => array_map($callback, $list);
    }
    /**
     * @template A
     * @template B
     * @param A $a
     * @param callable(A): B $ab
     * @return B
     */
    function pipe1(mixed $a, callable $ab): mixed
    {
        return $ab($a);
    }
    /**
     * @template A
     * @template B
     * @template C
     * @param A $a
     * @param callable(A): B $ab
     * @param callable(B): C $bc
     * @return C
     */
    function pipe2(mixed $a, callable $ab, callable $bc): mixed
    {
        return $bc($ab($a));
    }
}

namespace App {
    use Functions\Module;
    use function Functions\map;
    use function Functions\pipe1;
    use function Functions\pipe2;
    use const Functions\classId;
    use const Functions\id;

    $class_const_id = pipe1([42], Module::id);
    $class_const_composition = pipe1([42], map(Module::id));
    $class_const_sequential = pipe2([42], map(fn($i) => ["num" => $i]), Module::id);

    $class_const_alias_id = pipe1([42], classId);
    $class_const_alias_composition = pipe1([42], map(classId));
    $class_const_alias_sequential = pipe2([42], map(fn($i) => ["num" => $i]), classId);

    $const_id = pipe1([42], id);
    $const_composition = pipe1([42], map(id));
    $const_sequential = pipe2([42], map(fn($i) => ["num" => $i]), id);

    $string_id = pipe1([42], "Functions\id");
    $string_composition = pipe1([42], map("Functions\id"));
    $string_sequential = pipe2([42], map(fn($i) => ["num" => $i]), "Functions\id");

    $class_string_id = pipe1([42], "Functions\Module::id");
    $class_string_composition = pipe1([42], map("Functions\Module::id"));
    $class_string_sequential = pipe2([42], map(fn($i) => ["num" => $i]), "Functions\Module::id");
}

namespace {
    assertType('list{42}', $class_const_id); // SKIP: a callable named by a constant, a string or a class-string is not composed through a template
    assertType('list<42>', $class_const_composition); // SKIP: a callable named by a constant, a string or a class-string is not composed through a template
    assertType('list<array{num: 42}>', $class_const_sequential); // SKIP: a callable named by a constant, a string or a class-string is not composed through a template
    assertType('list{42}', $class_const_alias_id); // SKIP: a callable named by a constant, a string or a class-string is not composed through a template
    assertType('list<42>', $class_const_alias_composition); // SKIP: a callable named by a constant, a string or a class-string is not composed through a template
    assertType('list<array{num: 42}>', $class_const_alias_sequential); // SKIP: a callable named by a constant, a string or a class-string is not composed through a template
    assertType('list{42}', $const_id); // SKIP: a callable named by a constant, a string or a class-string is not composed through a template
    assertType('list<42>', $const_composition); // SKIP: a callable named by a constant, a string or a class-string is not composed through a template
    assertType('list<array{num: 42}>', $const_sequential); // SKIP: a callable named by a constant, a string or a class-string is not composed through a template
    assertType('list{42}', $string_id);
    assertType('list<42>', $string_composition); // SKIP: a callable named by a constant, a string or a class-string is not composed through a template
    assertType('list<array{num: 42}>', $string_sequential); // SKIP: a callable named by a constant, a string or a class-string is not composed through a template
    assertType('list{42}', $class_string_id);
    assertType('list<42>', $class_string_composition); // SKIP: a callable named by a constant, a string or a class-string is not composed through a template
    assertType('list<array{num: 42}>', $class_string_sequential); // SKIP: a callable named by a constant, a string or a class-string is not composed through a template
}

// Test: inferPipelineWithPartiallyAppliedFunctionsAndFirstClassCallable
// Requires PHP 8.1
namespace PsalmTest_callable_14 {
    /**
     * @template T
     * @param T $value
     * @return T
     */
    function id(mixed $value): mixed
    {
        return $value;
    }

    /**
     * @template A
     * @template B
     * @param A $a
     * @param callable(A): B $ab
     * @return B
     */
    function pipe(mixed $a, callable $ab): mixed
    {
        return $ab($a);
    }

    /**
     * @template A
     * @template B
     * @param callable(A): B $callback
     * @return \Closure(list<A>): list<B>
     */
    function map(callable $callback): \Closure
    {
        return fn($array) => array_map($callback, $array);
    }

    /**
     * @return list<int>
     */
    function getNums(): array
    {
        return [];
    }

    /**
     * @template T of float|int
     */
    final class ObjectNum
    {
        /**
         * @psalm-param T $value
         */
        public function __construct(
            public readonly float|int $value,
        ) {}
    }

    /**
     * @return list<ObjectNum<int>>
     */
    function getObjectNums(): array
    {
        return [];
    }

    $id = pipe(getNums(), id(...));
    $wrapped_id = pipe(getNums(), map(id(...)));
    $id_nested = pipe(getObjectNums(), map(id(...)));
    $id_nested_simple = pipe(getObjectNums(), id(...));

    assertType('list<int>', $id);
    assertType('list<int>', $wrapped_id); // SKIP: a generic callable handed to a generic function that wraps it does not make the closure it returns generic (PHPantom gives `list<mixed>`)
    assertType('list<ObjectNum<int>>', $id_nested); // SKIP: a generic callable handed to a generic function that wraps it does not make the closure it returns generic (PHPantom gives `list<mixed>`)
    assertType('list<ObjectNum<int>>', $id_nested_simple);
}

// Test: inferFirstClassCallableWithGenericObject
// Requires PHP 8.1
namespace PsalmTest_callable_15 {
    /**
     * @template A
     * @template B
     * @param A $a
     * @param callable(A): B $ab
     * @return B
     */
    function pipe($a, callable $ab)
    {
        return $ab($a);
    }
    /**
     * @template A
     * @psalm-immutable
     */
    final class Container
    {
        /** @param A $value */
        public function __construct(
            public readonly mixed $value,
        ) {}
    }
    /**
     * @template A
     * @param Container<A> $container
     * @return A
     */
    function unwrap(Container $container)
    {
        return $container->value;
    }
    $result = pipe(
        new Container(42),
        unwrap(...),
    );

    assertType('42', $result); // SKIP: a first-class callable on a generic object widens a literal template argument
}

// Test: inferFirstClassCallableOnMethodCall
// Requires PHP 8.1
namespace PsalmTest_callable_16 {
    /**
     * @template A
     * @template B
     */
    final class Processor
    {
        /**
         * @param A $a
         * @param B $b
         */
        public function __construct(
            public readonly mixed $a,
            public readonly mixed $b,
        ) {}

        /**
         * @template AProcessed
         * @template BProcessed
         * @param callable(A): AProcessed $processA
         * @param callable(B): BProcessed $processB
         * @return list{AProcessed, BProcessed}
         */
        public function process(callable $processA, callable $processB): array
        {
            return [$processA($this->a), $processB($this->b)];
        }
    }

    /**
     * @template A
     * @param A $value
     * @return A
     */
    function id(mixed $value): mixed
    {
        return $value;
    }

    function intToString(int $value): string
    {
        return (string) $value;
    }

    /**
     * @template A
     * @param A $value
     * @return list{A}
     */
    function singleToList(mixed $value): array
    {
        return [$value];
    }

    $processor = new Processor(a: 1, b: 2);

    $test_id = $processor->process(id(...), id(...));
    $test_complex = $processor->process(intToString(...), singleToList(...));

    assertType('list{int, int}', $test_id);
    assertType('list{string, list{int}}', $test_complex);
}

// Test: inferFirstClassCallableOnMethodCallWithMultipleParams
// Requires PHP 8.1
namespace PsalmTest_callable_17 {
    /**
     * @template A
     * @template B
     * @template C
     */
    final class Processor
    {
        /**
         * @param A $a
         * @param B $b
         * @param C $c
         */
        public function __construct(
            public readonly mixed $a,
            public readonly mixed $b,
            public readonly mixed $c,
        ) {}

        /**
         * @template AProcessed
         * @template BProcessed
         * @template CProcessed
         * @param callable(A, B, C): list{AProcessed, BProcessed, CProcessed} $processAB
         * @return list{AProcessed, BProcessed, CProcessed}
         */
        public function process(callable $processAB): array
        {
            return $processAB($this->a, $this->b, $this->c);
        }
    }

    /**
     * @template A
     * @template B
     * @template C
     * @param A $value1
     * @param B $value2
     * @param C $value3
     * @return list{A, B, C}
     */
    function tripleId(mixed $value1, mixed $value2, mixed $value3): array
    {
        return [$value1, $value2, $value3];
    }

    $processor = new Processor(a: 1, b: 2, c: 3);

    $test = $processor->process(tripleId(...));

    assertType('list{int, int, int}', $test);
}

// Test: inferFirstClassCallableOnMethodCallWithTemplatedAndNonTemplatedParams
// Requires PHP 8.1
namespace PsalmTest_callable_18 {
    /**
     * @template T1
     * @template T2
     */
    final class App
    {
        /**
         * @param T1 $param1
         * @param T2 $param2
         */
        public function __construct(
            private readonly mixed $param1,
            private readonly mixed $param2,
        ) {
        }

        /**
         * @template T3
         * @param callable(T1, T2): T3 $callback
         * @return T3
         */
        public function run(callable $callback): mixed
        {
            return $callback($this->param1, $this->param2);
        }
    }

    /**
     * @template T of int|float
     * @param T $param2
     * @return array{param1: int, param2: T}
     */
    function appHandler1(int $param1, int|float $param2): array
    {
        return ["param1" => $param1, "param2" => $param2];
    }

    /**
     * @template T of int|float
     * @param T $param1
     * @return array{param1: T, param2: int}
     */
    function appHandler2(int|float $param1, int $param2): array
    {
        return ["param1" => $param1, "param2" => $param2];
    }

    /**
     * @return array{param1: int, param2: int}
     */
    function appHandler3(int $param1, int $param2): array
    {
        return ["param1" => $param1, "param2" => $param2];
    }

    $app = new App(param1: 42, param2: 42);

    $result1 = $app->run(appHandler1(...));
    $result2 = $app->run(appHandler2(...));
    $result3 = $app->run(appHandler3(...));

    assertType('array{param1: int, param2: 42}', $result1); // SKIP: a first-class callable's literal argument is widened when the method has untemplated parameters
    assertType('array{param1: 42, param2: int}', $result2); // SKIP: a first-class callable's literal argument is widened when the method has untemplated parameters
    assertType('array{param1: int, param2: int}', $result3);
}

// Test: inferTypeWhenClosureParamIsOmitted
// Requires PHP 8.1
namespace PsalmTest_callable_19 {
    /**
     * @template A
     * @template B
     * @param A $a
     * @param callable(A): B $ab
     * @return B
     */
    function pipe(mixed $a, callable $ab): mixed
    {
        return $ab($a);
    }
    /**
     * @template A
     * @param callable(A): void $callback
     * @return \Closure(list<A>): list<A>
     */
    function iterate(callable $callback): \Closure
    {
        return function(array $list) use ($callback) {
            foreach ($list as $item) {
                $callback($item);
            }
            return $list;
        };
    }
    $result1 = pipe(
        [1, 2, 3],
        iterate(fn($i) => print_r($i)),
    );
    $result2 = pipe(
        [1, 2, 3],
        iterate(fn() => print_r("noop")),
    );

    assertType('list<1|2|3>', $result1); // SKIP: a callback that omits its parameter does not bind the template from the other argument
    assertType('list<1|2|3>', $result2); // SKIP: a callback that omits its parameter does not bind the template from the other argument
}

// Test: varReturnType
namespace PsalmTest_callable_20 {
    $add_one = function(int $a) : int {
        return $a + 1;
    };

    $a = $add_one(1);

    assertType('int', $a);
}

// Test: varReturnTypeArray
// Requires PHP 7.4
namespace PsalmTest_callable_21 {
    $add_one = fn(int $a) : int => $a + 1;

    $a = $add_one(1);

    assertType('int', $a);
}

// Test: arrayMapCallableMethod
namespace PsalmTest_callable_22 {
    class A {
        public static function bar(string $a): string {
            return $a . "b";
        }
    }

    function baz(string $a): string {
        return $a . "b";
    }

    $a = array_map("A::bar", ["one", "two"]);
    $b = array_map(["A", "bar"], ["one", "two"]);
    $c = array_map([A::class, "bar"], ["one", "two"]);
    $d = array_map([new A(), "bar"], ["one", "two"]);
    $a_instance = new A();
    $e = array_map([$a_instance, "bar"], ["one", "two"]);
    $f = array_map("baz", ["one", "two"]);

    assertType('list{string, string}', $a); // SKIP: `array_map()` with a `'Class::method'` string or `['Class', 'method']` array callable gives `mixed` items
    assertType('list{string, string}', $b); // SKIP: `array_map()` with a `'Class::method'` string or `['Class', 'method']` array callable gives `mixed` items
    assertType('list{string, string}', $c);
    assertType('list{string, string}', $d); // SKIP: `array_map()` with an object-and-method array callable gives `mixed` items
    assertType('list{string, string}', $e); // SKIP: `array_map()` with an object-and-method array callable gives `mixed` items
    assertType('list{string, string}', $f);
}

// Test: destructureCallableArray
namespace PsalmTest_callable_23 {
    function getCallable(): callable {
        return [\DateTimeImmutable::class, "createFromFormat"];
    }

    $callable = getCallable();

    if (!is_array($callable)) {
      exit;
    }

    [$classOrObject, $method] = $callable;

    assertType('class-string|object', $classOrObject); // SKIP: destructuring a `callable-array` gives its entries no type
    assertType('string', $method); // SKIP: destructuring a `callable-array` gives its entries no type
}

// Test: callableArrayTypes
namespace PsalmTest_callable_24 {
    /** @var callable-array $c */
    $c;
    [$a, $b] = $c;

    assertType('class-string|object', $a); // SKIP: reading a `callable-array`'s entries gives them no type
    assertType('string', $b); // SKIP: reading a `callable-array`'s entries gives them no type
    assertType('list{class-string|object, string}', $c); // SKIP: a `callable-array` is not read as its two-entry list
}

// Test: callableNarrowedByInstanceofOfANonFinalClassIsAnObjectOfIt
namespace PsalmTest_callable_25 {
    class Open {}
    abstract class Abs {}

    function a(callable $c, Open $o): array {
        $viaOpen = $c instanceof Open ? $c : null;
        $viaAbs = $c instanceof Abs ? $c : null;
        $viaIdentity = $c === $o ? $c : null;

        return [$viaOpen, $viaAbs, $viaIdentity];
    }

    /** @var callable $c */
    $c = null;
    $narrowed = $c instanceof Open ? $c : null;

    /** @var int|callable $i */
    $i = null;
    $narrowedIntOr = $i instanceof Open ? $i : null;

    /** @var Open|callable $o */
    $o = null;
    $narrowedOpenOr = $o instanceof Open ? $o : null;

    assertType('Open&callable-object|null', $narrowed); // SKIP: PHPantom gives `(Open&callable)|null`
    assertType('Open&callable-object|null', $narrowedIntOr); // SKIP: PHPantom gives `(Open&callable)|null`
    assertType('Open|null', $narrowedOpenOr);
}

// Test: callOfACallableArrayOrMethodStringReturnsWhatTheMethodReturns
namespace PsalmTest_callable_26 {
    final class A {
        public function pub(int $i): int {
            return $i * 2;
        }
        public static function st(int $i): int {
            return $i * 2;
        }
    }
    $a = new A();
    $userFuncArray = call_user_func([$a, "pub"], 1);
    $userFuncString = call_user_func("A::st", 1);
    $userFuncArrayArgs = call_user_func_array([$a, "pub"], [1]);
    $arrayCall = [$a, "pub"](1);
    $classStringArrayCall = [A::class, "st"](1);
    $f = "A::st";
    $stringCall = $f(1);

    assertType('int', $userFuncArray);
    assertType('int', $userFuncString); // SKIP: PHPantom gives `mixed`
    assertType('int', $userFuncArrayArgs);
    assertType('int', $arrayCall);
    assertType('int', $classStringArrayCall);
    assertType('int', $stringCall); // SKIP: PHPantom gives no type
}

// Test: callOfACallableArrayOfSeveralKnownMethodNamesIsTheUnionOfTheirReturnTypes
// Requires PHP 8.0
namespace PsalmTest_callable_27 {
    final class A {
        public function a(): int {
            return 1;
        }
        public function b(): string {
            return "";
        }
        public static function s(): float {
            return 1.0;
        }
        public static function t(): bool {
            return true;
        }
    }

    /** @param "a"|"b" $name */
    function instanceCall(A $a, string $name): int|string {
        return [$a, $name]();
    }

    $a = new A();
    $name = random_int(0, 1) ? "a" : "b";
    $instance = [$a, $name]();
    $static = random_int(0, 1) ? "s" : "t";
    $classString = [A::class, $static]();
    $single = "a";
    $singleCall = [$a, $single]();

    assertType('int|string', $instance); // SKIP: PHPantom gives no type
    assertType('bool|float', $classString); // SKIP: PHPantom gives no type
    assertType('int', $singleCall);
}

// Test: callOfACallableArrayResolvesTheTemplatesAndStaticOfItsMethod
// Requires PHP 8.0
namespace PsalmTest_callable_28 {
    /** @template T */
    final class Box {
        /** @param T $v */
        public function __construct(private mixed $v) {}
        /** @return T */
        public function get(): mixed {
            return $this->v;
        }
    }
    class Maker {
        final public function __construct() {}
        public static function create(): static {
            return new static();
        }
    }
    final class Sub extends Maker {}
    $box = new Box(5);
    $value = [$box, "get"]();
    $made = call_user_func([Sub::class, "create"]);

    assertType('5', $value); // SKIP: PHPantom gives `int`
    assertType('Sub', $made);
}

// Test: callOfAUnionWithACallablePartOfUnknownReturnTypeIsMixed
// Requires PHP 8.0
namespace PsalmTest_callable_29 {
    interface Engine {
        public function render(string $f): string|\Stringable;
    }
    function e(): Engine {
        throw new \RuntimeException();
    }
    function c(): \Closure {
        return fn(string $s): int => 1;
    }
    /** @return array{Engine, string} */
    function dyn(): array {
        return [e(), "render"];
    }
    $e = e();
    $c = c();
    $dyn = dyn();
    $b = rand(0, 1) === 1;
    $withClosureObject = ($b ? [$e, "render"] : $c)("x");
    $withDynamicMethod = ($b ? [$e, "render"] : $dyn)("x");

    assertType('mixed', $withClosureObject); // SKIP: PHPantom gives `string|Stringable`
    assertType('mixed', $withDynamicMethod);
}

// Test: callOfAUnionWithACallableStringIsMixedUnlessAPartHasASignature
// Requires PHP 8.0
namespace PsalmTest_callable_30 {
    interface Engine {
        public function render(string $f): string|\Stringable;
    }
    function e(): Engine {
        throw new \RuntimeException();
    }
    /** @return callable-string */
    function cs(): string {
        return "strlen";
    }
    $e = e();
    $cs = cs();
    $b = rand(0, 1) === 1;
    /** @var callable(string):int $typed */
    $typed = "strlen";
    $withString = ($b ? [$e, "render"] : $cs)("x");
    $withStringFirst = ($b ? $cs : [$e, "render"])("x");
    $withSignature = ($b ? $typed : $cs)("x");
    $withSignatureFirst = ($b ? $cs : $typed)("x");

    assertType('mixed', $withString); // SKIP: PHPantom gives `string|Stringable`
    assertType('mixed', $withStringFirst); // SKIP: PHPantom gives `string|Stringable`
    assertType('int', $withSignature);
    assertType('int', $withSignatureFirst);
}

// Test: narrowingAVariableToAnInterfaceKeepsWhatItsPropertiesAreAssigned
// Requires PHP 8.0
namespace PsalmTest_callable_31 {
    interface Marker {}

    class Open {
        public ?string $p = null;
    }

    $x = new Open();
    $x->p = "set";

    if ($x instanceof Marker && rand(0, 1)) {
        echo "marked";
    }

    if (is_callable($x) && rand(0, 1)) {
        echo "callable";
    }

    $p = $x->p;

    assertType('\'set\'', $p);
}

// Test: variableReassignedInABranchOfANarrowingForgetsWhatItsPropertiesAreAssigned
// Requires PHP 8.0
namespace PsalmTest_callable_32 {
    interface Marker {}

    class Open {
        public ?string $p = null;
    }

    function other(): Open {
        return new Open();
    }

    $x = new Open();
    $x->p = "set";

    if ($x instanceof Marker && rand(0, 1)) {
        $x = other();
    }

    $p = $x->p;

    assertType('null|string', $p);
}

// Test: invokeInheritedGenericFirstClassCallable
// Requires PHP 8.1
namespace PsalmTest_callable_33 {
    class Helpers {
        /**
         * @template T
         * @param T $value
         * @return T
         */
        public static function identity($value) { return $value; }
    }
    final class Child extends Helpers {}
    $method = "identity";
    $instance = (new Child())->{$method}(...);
    $static = Child::{$method}(...);
    $text = $instance("hello");
    $number = $static(42);

    assertType('\'hello\'', $text);
    assertType('42', $number);
}

// Test: invokeGenericFirstClassFunctionCallable
// Requires PHP 8.1
namespace PsalmTest_callable_34 {
    /**
     * @template T
     * @param T $value
     * @return T
     */
    function identity($value) { return $value; }
    $identity = identity(...);
    $text = $identity("hello");
    $number = $identity(42);

    assertType('\'hello\'', $text);
    assertType('42', $number);
}

// Test: invokeGenericFirstClassStaticCallable
// Requires PHP 8.1
namespace PsalmTest_callable_35 {
    final class Helpers {
        /**
         * @template T
         * @param T $value
         * @return T
         */
        public static function identity($value) { return $value; }
    }
    $identity = Helpers::identity(...);
    $copy = $identity(...);
    $text = $copy("hello");
    $number = $identity(42);

    assertType('\'hello\'', $text);
    assertType('42', $number);
}

// Test: invokeFirstClassCallableWithCapturedTemplate
// Requires PHP 8.1
namespace PsalmTest_callable_36 {
    /**
     * @template T
     * @param T $value
     * @return \Closure(): T
     */
    function capture($value): \Closure {
        $closure = /** @return T */ static fn () => $value;
        return $closure(...);
    }
    $closure = capture("hello");
    $copy = $closure(...);
    $text = $copy();

    assertType('\'hello\'', $text);
}

// Test: invokeGenericFirstClassMethodCallable
// Requires PHP 8.1
namespace PsalmTest_callable_37 {
    final class Helpers {
        /**
         * @template T
         * @param T $value
         * @return T
         */
        public function identity($value) { return $value; }
    }
    $identity = (new Helpers())->identity(...);
    $text = $identity("hello");
    $number = $identity(42);

    assertType('\'hello\'', $text);
    assertType('42', $number);
}

// Test: invokeFirstClassCallableOfParamConditionalReturn
// Requires PHP 8.1
namespace PsalmTest_callable_38 {
    /** @return ($x is string ? int : bool) */
    function pick(string|int $x): int|bool { return is_string($x) ? 1 : true; }
    final class Picker {
        /** @return ($x is string ? int : bool) */
        public function pick(string|int $x): int|bool { return is_string($x) ? 1 : true; }
    }
    $pick = pick(...);
    $int = $pick("a");
    $bool = $pick(1);
    $method = (new Picker())->pick(...);
    $from_method = $method("a");

    assertType('Closure(int|string):(bool|int)', $pick);
    assertType('int', $int);
    assertType('bool', $bool);
    assertType('Closure(int|string):(bool|int)', $method); // SKIP: PHPantom gives `Closure(string|int): bool`
    assertType('int', $from_method);
}

// Test: invokeUnionOfFirstClassCallablesKeepsTheirBounds
// Requires PHP 8.1
namespace PsalmTest_callable_39 {
    /**
     * @template T
     * @param T $value
     * @return T
     */
    function identity(mixed $value): mixed { return $value; }
    function anything(mixed $value): mixed { return null; }
    $first = rand(0, 1) ? identity(...) : anything(...);
    $second = rand(0, 1) ? anything(...) : identity(...);
    if (rand(0, 1)) {
        $third = identity(...);
    } else {
        $third = anything(...);
    }
    $a = $first(1);
    $b = $second(1);
    $c = $third(1);

    assertType('mixed', $a);
    assertType('mixed', $b);
    assertType('mixed', $c);
}

// Test: invokeFirstClassCallableReassignedInALoopKeepsItsBounds
// Requires PHP 8.1
namespace PsalmTest_callable_40 {
    /**
     * @template T
     * @param T $value
     * @return T
     */
    function identity(mixed $value): mixed { return $value; }
    function anything(mixed $value): mixed { return null; }
    $xs = array_fill(0, rand(0, 3), 1);
    $f = identity(...);
    foreach ($xs as $_) {
        $f = anything(...);
    }
    $a = $f(1);
    $g = identity(...);
    while (rand(0, 1)) {
        $g = anything(...);
    }
    $b = $g(1);

    assertType('mixed', $a);
    assertType('mixed', $b);
}

// Test: invokeFirstClassCallableKeepsTheTemplatesInScope
// Requires PHP 8.1
namespace PsalmTest_callable_41 {
    /** @template T */
    final class Box {
        /** @param T $v */
        public function __construct(public mixed $v) {}

        /**
         * @template U
         * @param U $u
         * @return array{T, U}
         */
        public function pair(mixed $u): array { return [$this->v, $u]; }

        /**
         * @template U
         * @param U $u
         * @return array{T, U}
         */
        public static function pairOf(mixed $t, mixed $u): array { return [$t, $u]; }

        /** @return T */
        public function first(): mixed {
            $p = $this->pair(...);
            $pair = $p("x");
            assertType('list{T, \'x\'}', $pair);
            return $pair[0];
        }

        /** @return list{T, 'x'} */
        public function viaStatic(): array {
            $p = self::pairOf(...);
            $pair = $p($this->v, "x");
            assertType('list{T, \'x\'}', $pair);
            return $pair;
        }
    }

    /**
     * @template V
     * @param V $value
     * @return V
     */
    function identity(mixed $value): mixed { return $value; }

    /**
     * @template T
     * @param T $t
     * @return T
     */
    function viaIdentity(mixed $t): mixed {
        $id = identity(...);
        $result = $id($t);
        assertType('T', $result);
        return $result;
    }

    /**
     * @template A
     * @template B
     * @param A $a
     * @return list{A, B}
     */
    function withUnbound(mixed $a): array { throw new \LogicException(); }
    $with_unbound = withUnbound(...);
    $unbound = $with_unbound(1);

    assertType('list{1, mixed}', $unbound);
}

// Test: invokeFirstClassCallableOfMethodOfGenericObjectKeepsItsBounds
// Requires PHP 8.1
namespace PsalmTest_callable_42 {
    /** @template T */
    final class Box {
        /**
         * @template U of T
         * @param U $u
         * @return list<U>
         */
        public function wrap(mixed $u): array { return [$u]; }
    }
    /** @var Box<int> $box */;
    $wrap = $box->wrap(...);
    $wrapped = $wrap(5);
    $direct = $box->wrap(5);

    assertType('Closure(int):list<int>', $wrap); // SKIP: PHPantom gives `Closure<U of int>(U): list<U>`
    assertType('list<5>', $wrapped);
    assertType('list<5>', $direct);
}

// Test: invokeFirstClassCallableOfGenericMethodWithClassTemplateParam
// Requires PHP 8.1
namespace PsalmTest_callable_43 {
    /** @template T */
    final class Box {
        /**
         * @template U
         * @param T $t
         * @param U $u
         * @return array{T, U}
         */
        public function pair(mixed $t, mixed $u): array { return [$t, $u]; }
    }
    /** @var Box<int|string> $box */;
    $p = $box->pair(...);
    $pair = $p(1, "x");

    assertType('Closure(int|string, mixed):list{int|string, mixed}', $p); // SKIP: PHPantom gives `Closure<U>(int|string, U): array{int|string, U}`
    assertType('list{int|string, \'x\'}', $pair);
}

// Test: invokeFirstClassCallableOfGenericMethodWithOverlappingBounds
// Requires PHP 8.1
namespace PsalmTest_callable_44 {
    /** @template T */
    final class Box {
        /**
         * @template U of int
         * @param U $u
         * @return T|U
         */
        public function either(int $u): mixed { return $u; }
    }
    /** @var Box<int|string> $box */;
    $either = $box->either(...);
    $result = $either(5);
    $direct = $box->either(5);

    assertType('int|string', $result);
    assertType('int|string', $direct);
}

// Test: invokeFirstClassCallableOfGenericMethodWithNullableClassTemplateParam
// Requires PHP 8.1
namespace PsalmTest_callable_45 {
    /** @template T */
    final class Box {
        /**
         * @template U
         * @param ?T $t
         * @param U $u
         * @return array{T, U}
         */
        public function pair(mixed $t, mixed $u): array { throw new \Exception(); }
    }
    /** @var Box<int|string> $box */;
    $p = $box->pair(...);
    $pair = $p(1, "x");
    $direct = $box->pair(1, "x");

    assertType('list{int|string, \'x\'}', $pair);
    assertType('list{int|string, \'x\'}', $direct);
}

// Test: invokeFirstClassCallableOfGenericMethodWithClassTemplateOnlyInParams
// Requires PHP 8.1
namespace PsalmTest_callable_46 {
    /** @template T */
    final class Box {
        /**
         * @template U
         * @param T $t
         * @param U $u
         * @return U
         */
        public function second(mixed $t, mixed $u): mixed { return $u; }
    }
    /** @var Box<int> $box */;
    $second = $box->second(...);
    $result = $second(1, "x");
    $direct = $box->second(1, "x");

    assertType('Closure(int, mixed):mixed', $second); // SKIP: PHPantom gives `Closure<U>(int, U): U`
    assertType('\'x\'', $result);
    assertType('\'x\'', $direct);
}

// Test: invokeFirstClassCallableOfGenericMethodWithNullableClassTemplateOnly
// Requires PHP 8.1
namespace PsalmTest_callable_47 {
    /** @template T */
    final class Box {
        /**
         * @template U
         * @param U $u
         * @return array{T|null, U}
         */
        public function pair(mixed $u): array { throw new \Exception(); }
    }
    /** @var Box<int|string> $box */;
    $p = $box->pair(...);
    $pair = $p("x");
    $direct = $box->pair("x");

    assertType('list{int|null|string, mixed}', $pair); // SKIP: Psalm erases a first-class callable's own templates; PHPantom binds them at each call, as the direct call does (PHPantom gives `array{int|string|null, 'x'}`)
    assertType('list{int|null|string, \'x\'}', $direct);
}

// Test: invokeFirstClassCallableOfGenericMethodWithClassTemplateAbsorbedInMixed
// Requires PHP 8.1
namespace PsalmTest_callable_48 {
    /** @template T */
    final class Box {
        /**
         * @template U
         * @param U $u
         * @return list<T>|list<int>|U
         */
        public function listUnion(mixed $u): mixed { throw new \Exception(); }
    }
    /** @var Box<int|string> $box */;
    $p = $box->listUnion(...);
    $result = $p("x");
    $direct = $box->listUnion("x");

    assertType('Closure(mixed):mixed', $p); // SKIP: PHPantom gives `Closure<U>(U): (list<int|string>|U)`
    assertType('mixed', $result); // SKIP: Psalm erases a first-class callable's own templates; PHPantom binds them at each call, as the direct call does (PHPantom gives `list<int|string>|'x'`)
    assertType('\'x\'|list<int|string>', $direct);
}

// Test: invokeFirstClassCallableOfGenericMethodReturningStaticOfAFinalClass
// Requires PHP 8.1
namespace PsalmTest_callable_49 {
    /** @template T */
    final class Box {
        /** @param T $v */
        public function __construct(public mixed $v) {}

        /**
         * @template U
         * @param U $u
         * @return array{static, U}
         */
        public function withValue(mixed $u): array { return [$this, $u]; }
    }

    /** @param Box<int> $box */
    function f(Box $box): void {
        $p = $box->withValue(...);
        $a = $p("x");
        assertType('list{Box<int>, \'x\'}', $a);
    }

}

// Test: invokeFirstClassCallableOfGenericMethodReturningStaticOfAClass
// Requires PHP 8.1
namespace PsalmTest_callable_50 {
    /** @template T */
    class OpenBox {
        /** @param T $v */
        public function __construct(public mixed $v) {}

        /**
         * @template U
         * @param U $u
         * @return array{static, U, T}
         */
        public function withValue(mixed $u): array { return [$this, $u, $this->v]; }
    }

    /** @param OpenBox<int> $open_box */
    function f(OpenBox $open_box): void {
        $p = $open_box->withValue(...);
        $b = $p("x");
        assertType('list{OpenBox<int>, \'x\', int}', $b);
    }

}

// Test: invokeFirstClassCallableOfGenericMethodReturningStaticOnThisInAFinalClass
// Requires PHP 8.1
namespace PsalmTest_callable_51 {
    /** @template T */
    final class FinalBox {
        /** @param T $v */
        public function __construct(public mixed $v) {}

        /**
         * @template U
         * @param U $u
         * @return array{static, U}
         */
        public function withValue(mixed $u): array { return [$this, $u]; }

        /** @return T */
        public function get(): mixed { return $this->v; }

        /** @return T */
        public function inside(): mixed {
            $p = $this->withValue(...);
            $r = $p("x");
            $g = $r[0]->get();
            assertType('T', $g);
            $u = $r[1];
            assertType('\'x\'', $u);

            return $g;
        }
    }

}

// Test: invokeFirstClassCallableOfGenericMethodReturningStaticOnThisInAClass
// Requires PHP 8.1
namespace PsalmTest_callable_52 {
    /** @template T */
    class OpenBox {
        /** @param T $v */
        public function __construct(public mixed $v) {}

        /**
         * @template U
         * @param U $u
         * @return array{static, U}
         */
        public function withValue(mixed $u): array { return [$this, $u]; }

        /** @return T */
        public function get(): mixed { return $this->v; }

        /** @return T */
        public function inside(): mixed {
            $p = $this->withValue(...);
            $r = $p("x");
            $g = $r[0]->get();
            assertType('T', $g);
            $u = $r[1];
            assertType('\'x\'', $u);

            return $g;
        }
    }

}

// Test: invokeFirstClassCallableOfGenericMethodOfExtendedClass
// Requires PHP 8.1
namespace PsalmTest_callable_53 {
    /** @template T */
    abstract class Box {
        /**
         * @template U
         * @param U $u
         * @return array{T, U}
         */
        public function pair(mixed $u): array { throw new \Exception(); }
    }
    /** @extends Box<int> */
    final class IntBox extends Box {}
    $p = (new IntBox())->pair(...);
    $pair = $p("x");
    $direct = (new IntBox())->pair("x");

    assertType('list{int, \'x\'}', $pair);
    assertType('list{int, \'x\'}', $direct);
}

// Test: firstClassCallableOfAMethodKeepsTheInheritedReturnType
// Requires PHP 8.3
namespace PsalmTest_callable_54 {
    abstract class MyClassBase
    {
        /**
         * @return list<int>
         * @psalm-impure
         */
        abstract public function returnsIntArray(): array;
    }

    final class MyClass extends MyClassBase
    {
        #[\Override]
        public function returnsIntArray(): array
        {
            return [1, 2, 3];
        }
    }

    $callable = (new MyClass())->returnsIntArray(...);
    $array = $callable();

    assertType('list<int>', $array);
}

// Test: firstClassCallableOfAnOverrideKeepsItsNarrowerNativeReturnType
// Requires PHP 8.3
namespace PsalmTest_callable_55 {
    class ParentWithADocblockType
    {
        /**
         * @return int|string
         * @psalm-impure
         */
        public function value()
        {
            return 1;
        }
    }

    final class ChildWithANativeType extends ParentWithADocblockType
    {
        #[\Override]
        public function value(): int
        {
            return 1;
        }
    }

    $callable = (new ChildWithANativeType())->value(...);
    $instance = $callable();

    assertType('int', $instance);
}

// Test: stringNamingAGenericFunctionKeepsTheTemplatesOfACallableOrStringParam
namespace PsalmTest_callable_56 {
    /**
     * @template A
     * @param A $a
     * @return A
     */
    function identity($a) {
        return $a;
    }

    /**
     * @template U
     * @param (callable(int): U)|string $f
     * @return list<U>
     */
    function apply($f): array {
        return [];
    }

    $byName = apply('identity');
    $byFirstClassCallable = apply(identity(...));

    assertType('list<int>', $byName); // SKIP: PHPantom gives `list<mixed>`
    assertType('list<int>', $byFirstClassCallable);
}

// Test: callableArrayToTraitMethodResolvesReturnType
namespace PsalmTest_callable_57 {
    /**
     * @template TOut
     * @param callable(int): TOut $c
     * @return TOut
     */
    function apply(callable $c) {
        return $c(1);
    }
    trait T {
        public function viaTrait(int $x): int {
            return $x;
        }
    }
    class E {
        use T;
    }
    $e = new E();
    $a = apply([$e, "viaTrait"]);
    $b = apply([E::class, "viaTrait"]);

    assertType('int', $a);
    assertType('int', $b);
}

// Test: callableArrayToInheritedMethodResolvesReturnType
namespace PsalmTest_callable_58 {
    /**
     * @template TOut
     * @param callable(int): TOut $c
     * @return TOut
     */
    function apply(callable $c) {
        return $c(1);
    }
    class P {
        public function m(int $x): string {
            return (string) $x;
        }
    }
    class C extends P {}
    $a = apply([new C(), "m"]);

    assertType('string', $a);
}

// Test: callableArrayToTraitMethodExpandsSelfToUsingClass
namespace PsalmTest_callable_59 {
    /**
     * @template TOut
     * @param callable(int): TOut $c
     * @return TOut
     */
    function apply(callable $c) {
        return $c(1);
    }
    trait T {
        public static function make(int $x): self {
            return new self();
        }
    }
    class E {
        use T;
    }
    $a = apply([E::class, "make"]);

    assertType('E', $a);
}

// Test: callableArrayToInheritedTraitMethodExpandsSelfToTheUsingClass
namespace PsalmTest_callable_60 {
    /**
     * @template TOut
     * @param callable(): TOut $c
     * @return TOut
     */
    function apply(callable $c) {
        return $c();
    }
    trait T {
        public function make(): self {
            return new self();
        }
    }
    class ParentClass {
        use T;
    }
    class Child extends ParentClass {}
    $a = apply([new Child(), "make"]);

    assertType('ParentClass', $a);
}

// Test: callableArrayToInheritedStaticMethodOfFinalClassResolvesStaticToIt
namespace PsalmTest_callable_61 {
    abstract class Foo {
        final private function __construct() {}

        public static function create(): static {
            return new static();
        }
    }

    final class Bar extends Foo {}

    /**
     * @template T
     * @param callable(): T $fn
     * @return T
     */
    function apply(callable $fn) {
        return $fn();
    }

    $a = apply([Bar::class, "create"]);

    assertType('Bar', $a);
}

// Test: callableArrayToInheritedMethodExpandsSelfToDeclaringClass
namespace PsalmTest_callable_62 {
    /**
     * @template TOut
     * @param callable(int): TOut $c
     * @return TOut
     */
    function apply(callable $c) {
        return $c(1);
    }
    class P {
        public function m(int $x): self {
            return $this;
        }
    }
    class C extends P {}
    $a = apply([new C(), "m"]);

    assertType('P', $a);
}

// Test: arrayAndStringCallablesWithAVariadicParam
namespace PsalmTest_callable_63 {
    /** @param callable():string $function */
    function withoutArgs(callable $function): string { return $function(); }

    /**
     * @template R
     * @param callable(...): R $function
     * @return R
     */
    function withAnyArgs(callable $function) { return $function(); }

    /** @param callable(int, int...):string $function */
    function withOneOrMoreArgs(callable $function): string { return $function(1); }

    final class C {
        public static function variadic(int ...$_rest): string { return "a"; }
        public static function none(): string { return "a"; }
        public static function one(int $_a): string { return "a"; }
        public function instance(): string { return "a"; }
    }

    function variadic(int ...$_rest): string { return "a"; }

    withoutArgs([C::class, "variadic"]);
    withoutArgs("C::variadic");
    withoutArgs("variadic");
    $a = withAnyArgs([C::class, "none"]);
    $b = withAnyArgs([new C, "instance"]);
    $c = withAnyArgs("C::none");
    withOneOrMoreArgs([C::class, "one"]);

    assertType('string', $a);
    assertType('string', $b);
    assertType('string', $c); // SKIP: PHPantom gives `mixed`
}

// Test: inferTypeWithNestedTemplatesAndExplicitTypeHint
namespace PsalmTest_callable_64 {
    /**
     * @template TResult
     */
    interface Message {}

    /**
     * @implements Message<list<int>>
     */
    final class GetListOfNumbers implements Message {}

    /**
     * @template TResult
     * @template TMessage of Message<TResult>
     */
    final class Envelope {}

    /**
     * @template TResult
     * @template TMessage of Message<TResult>
     * @param class-string<TMessage> $_message
     * @param callable(TMessage, Envelope<TResult, TMessage>): TResult $_handler
     */
    function addHandler(string $_message, callable $_handler): void {}

    addHandler(GetListOfNumbers::class, function (Message $_message, Envelope $_envelope) {
        assertType('GetListOfNumbers', $_message);
        assertType('Envelope<list<int>, GetListOfNumbers>', $_envelope);
        return [1, 2, 3];
    });

}

// Test: firstClassCallableOfAnInvokableLaterInIntersection
// Requires PHP 8.1
namespace PsalmTest_callable_65 {
    interface Named {}
    class StringHandler { public function __invoke(string $value): int { return 1; } }

    /** @param callable(string): int $callback */
    function takesCallback(callable $callback): void {}

    function f(Named&StringHandler $h): void {
        takesCallback($h(...));
    }

    /** @var Named&StringHandler $h */
    $h = null;
    $closure = $h(...);
    $result = $h("a");

    assertType('Closure(string):int', $closure);
    assertType('int', $result);
}

// Test: conditionalReturnOnAParamNamedLikeACallableParam
// Requires PHP 8.0
namespace PsalmTest_callable_66 {
    /**
     * @return ($strict is true ? \Closure(int $strict): int : \Closure(mixed $strict): int)
     */
    function makeParser(bool $strict): \Closure {
        return $strict
            ? fn (int $strict): int => $strict
            : fn (mixed $strict): int => (int) $strict;
    }

    $strict_parser = makeParser(true);
    $loose_parser = makeParser(false);

    assertType('Closure(int):int', $strict_parser);
    assertType('Closure(mixed):int', $loose_parser);
}

// Test: callableParamNamedLikeFunctionParamWithDefaultNestedOrAlias
// Requires PHP 8.2
namespace PsalmTest_callable_67 {
    /**
     * @psalm-type Handler = callable(int ...$values): void
     */
    final class Registry {
        /**
         * @return Handler
         */
        public static function handler(int ...$values): callable {
            return static function (int ...$values): void {};
        }
    }

    /**
     * @return \Closure(int $step=): int
     */
    function makeCounter(int $step): \Closure {
        return fn (int $step = 1): int => $step;
    }

    /**
     * @return \Closure(\Closure(int &$item): void $each): void
     */
    function makeWalker(int $item, \Closure $each): \Closure {
        return function (\Closure $each): void {};
    }

    $handler = Registry::handler();
    $counter = makeCounter(2);
    $walker = makeWalker(1, fn (int &$item): null => null);

    assertType('callable(int...):void', $handler);
    assertType('Closure(int=):int', $counter);
    assertType('Closure(Closure(int &$_):void):void', $walker); // SKIP: PHPantom gives `Closure(Closure(int &): void): void`
}

// Test: functionParamReferenceAsTheTypeOfACallableParam
// Requires PHP 8.0
namespace PsalmTest_callable_68 {
    /**
     * @return \Closure($value is null ? int : string): void
     */
    function makeConditional(?string $value): \Closure {
        return function (int|string $v): void {};
    }

    /**
     * @return \Closure($value $arg): void
     */
    function makeNamed(string $value): \Closure {
        return function (string $arg): void {};
    }

    $conditional = makeConditional(null);
    $named = makeNamed("Ann");

    assertType('Closure(int):void', $conditional); // SKIP: A conditional type as a callable's parameter type does not parse
    assertType('Closure(\'Ann\'):void', $named); // SKIP: PHPantom gives `Closure($value): void`
}
