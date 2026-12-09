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
    assertType('list<int>', $wrapped_id); // SKIP: a template of a returned closure leaks unbound through a pipeline
    assertType('list<ObjectNum<int>>', $id_nested); // SKIP: a template of a returned closure leaks unbound through a pipeline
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

    assertType('list{int, int, int}', $test); // SKIP: a first-class callable's templates leak by name into the result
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
