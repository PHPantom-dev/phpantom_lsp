<?php
// Source: Psalm Template/FunctionTemplateTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: closureParamWithTemplatesNamingKeyOfAnotherTemplateNotInItsType
namespace PsalmTest_template_function_template_1 {
    /**
     * @template TKey of key-of<TArr>
     * @template TArr of TInput
     * @template TInput of array
     * @template TDict of array<TKey, mixed>
     * @param callable(string): void $c
     * @param TArr $arr
     * @param TDict $dict
     */
    function unrelated(callable $c, array $arr, array $dict): void {}

    unrelated(function ($s): void {
        assertType('string', $s);
    }, ["a" => 1], ["a" => 2]);

}

// Test: keyOfTemplateBoundByAnotherTemplateWithoutLowerBound
namespace PsalmTest_template_function_template_2 {
    /**
     * @template TKey of key-of<TArr>
     * @template TArr of TInput
     * @template TInput of array<string, int>
     * @param callable(TKey, TArr): void $c
     */
    function codex2(callable $c): void {}

    codex2(function ($k, $a): void {
        assertType('string', $k);
        assertType('array<string, int>', $a);
        $_ = 1;
    });

}

// Test: classStringOrTemplateIsBoundToTheClassOfAClassString
// Requires PHP 8.0
namespace PsalmTest_template_function_template_3 {
    final class Foo {}

    /**
     * @template T
     * @param class-string<T>|T $m
     * @return list<T>
     */
    function g(mixed $m): array { return []; }

    /** @var Foo|class-string<Foo> $u */
    $u = new Foo();

    $literal = g(Foo::class);
    $union = g($u);
    $object = g(new Foo());

    assertType('list<Foo>', $literal);
    assertType('list<Foo>', $union);
    assertType('list<Foo>', $object);
}

// Test: classStringAndTemplateParamsAreBoundByBothArguments
// Requires PHP 8.0
namespace PsalmTest_template_function_template_4 {
    final class Foo {}
    final class Bar {}

    /**
     * @template T
     * @param class-string<T> $c
     * @param T $o
     * @return list<T>
     */
    function g(string $c, mixed $o): array { return []; }

    /**
     * @template T
     * @param class-string<T>|T $a
     * @param class-string<T>|T $b
     * @return list<T>
     */
    function h(mixed $a, mixed $b): array { return []; }

    $r = g(Foo::class, new Bar());
    $s = h(Foo::class, new Bar());

    assertType('list<Bar|Foo>', $r);
    assertType('list<Bar|Foo>', $s);
}

// Test: templateBoundNamingATemplateDeclaredAfterIt
namespace PsalmTest_template_function_template_5 {
    /** @template-covariant TValue */
    interface Box {
        /** @return TValue */
        public function get();
    }

    /** @implements Box<int> */
    final class IntBox implements Box {
        public function get(): int {
            return 1;
        }
    }

    final class Store {
        /**
         * @template TBox of Box<TValue>
         * @template TValue
         * @param class-string<TBox> $type
         * @return list<TValue>
         */
        public function get(string $type): array {
            return [];
        }
    }

    /**
     * @template TBox of Box<TValue>
     * @template TValue of int
     * @param TBox $box
     * @return TValue
     */
    function valueOf(Box $box) {
        return $box->get();
    }

    $list = (new Store())->get(IntBox::class);
    $value = valueOf(new IntBox());

    assertType('list<int>', $list);
    assertType('int', $value);
}

// Test: unboundedTemplateIsBoundedByNativeParamType
// Requires PHP 8.0
namespace PsalmTest_template_function_template_6 {
    /**
     * @template T
     * @param T $value
     * @return (T is int ? string : int)
     */
    function format(int|string $value): int|string {
        return is_int($value) ? (string) $value : strlen($value);
    }

    $a = format(5);
    $b = format("x");

    assertType('string', $a);
    assertType('int', $b);
}

// Test: unboundedTemplateIsBoundedByNativeReturnType
namespace PsalmTest_template_function_template_7 {
    interface Shape {}
    final class Circle implements Shape {}

    /**
     * @template T
     * @param class-string<T> $class
     * @return T
     */
    function create(string $class): Shape {
        return new $class();
    }

    $circle = create(Circle::class);

    assertType('Circle', $circle);
}

// Test: staticReturnDoesNotBoundTemplate
// Requires PHP 8.0
namespace PsalmTest_template_function_template_8 {
    class Base {
        /**
         * @template T
         * @param list<T> $values
         * @return T
         */
        public function pick(array $values): static {
            return $values[0];
        }
    }
    final class Child extends Base {}

    $child = (new Base())->pick([new Child()]);

    assertType('Child', $child);
}

// Test: argumentThatIsAnAtomOfAUnionWithATemplateStillBindsIt
// Requires PHP 8.1
namespace PsalmTest_template_function_template_9 {
    /**
     * @template T
     * @param T|string $x
     * @return T
     */
    function withString($x) { throw new \Exception(); }

    /**
     * @template T
     * @param T|array<int, string> $x
     * @return T
     */
    function withArray($x) { throw new \Exception(); }

    /**
     * @template T
     * @param T|1 $x
     * @return T
     */
    function withLiteral($x) { throw new \Exception(); }

    /** @param array<int, string> $arr */
    function check(string $s, array $arr): void {
        $a = withString($s);
        $b = withArray($arr);
        $c = withLiteral(1);

        assertType('string', $a);
        assertType('array<int, string>', $b);
        assertType('1', $c);
        echo 1;
    }

}

// Test: literalAtomsBesideATemplateBindTheOtherLiterals
// Requires PHP 8.1
namespace PsalmTest_template_function_template_10 {
    /**
     * @template T
     * @param T|1|2|"a" $x
     * @return T
     */
    function withLiterals($x) { throw new \Exception(); }

    /**
     * @template T
     * @param callable(): (T|1|2) $c
     * @return T
     */
    function fromCallable(callable $c) { throw new \Exception(); }

    /**
     * @template T
     * @param callable(): T $c
     * @return T
     */
    function call(callable $c) { return $c(); }

    /**
     * @param 1|2|3|"a"|"b" $v
     * @param int-mask<1, 2, 4> $mask
     */
    function check($v, int $mask): void {
        $a = withLiterals($v);
        $b = fromCallable(fn() => $v);
        $c = call(fn() => $mask);
        $d = withLiterals(1.0);

        assertType('3|"b"', $a);
        assertType('3|"a"|"b"', $b);
        assertType('0|1|2|3|4|5|6|7', $c); // SKIP: PHPantom gives `int<0, 7>`
        assertType('1.0', $d); // SKIP: PHPantom gives `float`
        echo 1;
    }

}

// Test: defaultNullOfATemplateOrNullParamDoesNotBoundTheTemplate
namespace PsalmTest_template_function_template_11 {
    /**
     * @template T
     * @param \Closure(T):void $callback
     * @param T|null $default
     */
    function withDefault(\Closure $callback, $default = null): void {}

    /**
     * @template T
     * @param T|null $value
     * @return T
     */
    function identity($value) {
        return $value;
    }

    withDefault(function (array $_item): void {});
    $null = identity(null);
    $one = identity(1);

    assertType('null', $null);
    assertType('1', $one);
}

// Test: extractTypeParameterValue
// Requires PHP 8.2
namespace PsalmTest_template_function_template_12 {
    /**
     * @template T
     */
    interface Type {}

    /**
     * @implements Type<int>
     */
    final readonly class IntType implements Type {}

    /**
     * @template T
     * @implements Type<list<T>>
     */
    final readonly class ListType implements Type
    {
        /**
         * @param Type<T> $type
         */
        public function __construct(
            public Type $type,
        ) {
        }
    }

    /**
     * @template T
     * @param Type<T> $type
     * @return T
     */
    function extractType(Type $type): mixed
    {
        throw new \RuntimeException("Should never be called at runtime");
    }

    /**
     * @template T
     * @param Type<T> $t
     * @return ListType<T>
     */
    function listType(Type $t): ListType
    {
        return new ListType($t);
    }

    function intType(): IntType
    {
        return new IntType();
    }

    $listType = listType(intType());
    $list = extractType($listType);

    assertType('ListType<int>', $listType);
    assertType('list<int>', $list);
}

// Test: staticCallOnTheMethodsOwnTemplateBindsItOnce
namespace PsalmTest_template_function_template_13 {
    final class Vec {
        /**
         * @template T
         * @param list<T> $e
         * @return list<T>
         */
        public static function first(array $e): array {
            $x = self::first([$e]);
            assertType('list<list<T>>', $x);
            return $x[0] ?? $e;
        }
    }

}

// Test: instanceCallOnTheMethodsOwnTemplateBindsItOnce
namespace PsalmTest_template_function_template_14 {
    final class Vec {
        /**
         * @template T
         * @param list<T> $e
         * @return list<T>
         */
        public function first(array $e): array {
            $x = $this->first([$e]);
            assertType('list<list<T>>', $x);
            return $x[0] ?? $e;
        }
    }

}

// Test: invariantArgumentOfARecursiveCallHoldingTheTemplate
// Requires PHP 8.0
namespace PsalmTest_template_function_template_15 {
    /** @template T */
    final class Inv {
        /** @param T $v */
        public function __construct(public mixed $v) {}
    }

    final class Wrap {
        /**
         * @template T
         * @param Inv<T> $b
         * @return Inv<T>
         */
        public static function wrap(Inv $b): Inv {
            /** @var Inv<list<T>> $c */
            $c = new Inv([$b->v]);
            $x = self::wrap($c);
            assertType('Inv<list<T>>', $x);
            return $b;
        }
    }

}

// Test: genericArrayKeys
namespace PsalmTest_template_function_template_16 {
    /**
     * @template T as array-key
     *
     * @param array<T, mixed> $arr
     * @return list<T>
     */
    function my_array_keys($arr) {
        return array_keys($arr);
    }

    $a = my_array_keys(["hello" => 5, "goodbye" => new \Exception()]);

    assertType('list<string>', $a);
}

// Test: mixedArrayPop
namespace PsalmTest_template_function_template_17 {
    /**
     * @template TValue
     *
     * @param array<array-key, TValue> $arr
     * @return TValue|null
     */
    function my_array_pop(array &$arr) {
        return array_pop($arr);
    }

    /** @var mixed */
    $b = ["a" => 5, "c" => 6];
    $a = my_array_pop($b);

    assertType('mixed', $a);
    assertType('array<array-key, mixed>', $b);
}

// Test: genericArrayPop
namespace PsalmTest_template_function_template_18 {
    /**
     * @template TValue
     * @template TKey as array-key
     *
     * @param array<TKey, TValue> $arr
     * @return TValue|null
     */
    function my_array_pop(array &$arr) {
        return array_pop($arr);
    }

    $b = ["a" => 5, "c" => 6];
    $a = my_array_pop($b);

    // Psalm says `int|null`. PHPantom is more precise: it keeps the literal.
    assertType('5|6|null', $a);
    // Psalm says `array<string, int>`. PHPantom is more precise: it keeps the literals.
    assertType("array<'a'|'c', 5|6>", $b);
}

// Test: templatedInterfaceMethodInheritReturnType
namespace PsalmTest_template_function_template_19 {
    class Foo {}

    /**
     * @psalm-suppress MissingTemplateParam
     */
    class SomeIterator implements \IteratorAggregate
    {
        public function getIterator() {
            yield new Foo;
        }
    }

    $i = (new SomeIterator())->getIterator();

    assertType('Traversable<mixed, mixed>', $i);
}

// Test: upcastArrayToIterable
namespace PsalmTest_template_function_template_20 {
    /**
     * @template K
     * @template V
     * @param iterable<K,V> $collection
     * @return V
     * @psalm-suppress InvalidReturnType
     */
    function first($collection) {}

    $one = first([1,2,3]);

    // Psalm says `int`. PHPantom is more precise: it keeps the literal.
    assertType('1|2|3', $one);
}

// Test: matchMostSpecificTemplate
namespace PsalmTest_template_function_template_21 {
    /**
     * @template TReturn
     * @param callable():(\Generator<mixed, mixed, mixed, TReturn>|TReturn) $gen
     * @return array<int, TReturn>
     */
    function call(callable $gen) : array {
        $return = $gen();
        if ($return instanceof \Generator) {
            return [$return->getReturn()];
        }
        /** @var array<int, TReturn> */
        $wrapped_gen = [$gen];
        return $wrapped_gen;
    }

    $arr = call(
        function() {
            yield 1;
            return "hello";
        }
    );

    assertType('array<int, string>', $arr);
}

// Test: functionTemplateUnionType
namespace PsalmTest_template_function_template_22 {
    /**
     * @template T0 as int|string
     * @param T0 $t
     * @return T0
     */
    function foo($t) {
        return $t;
    }

    $s = foo("hello");
    $i = foo(5);

    // Psalm says `string`. PHPantom is more precise: it keeps the literal.
    assertType('\'hello\'', $s);
    // Psalm says `int`. PHPantom is more precise: it keeps the literal.
    assertType('5', $i);
}

// Test: dontGeneraliseBoundParamWithWiderCallable
namespace PsalmTest_template_function_template_23 {
    class C {
        public function foo() : void {}
    }

    /**
     * @psalm-template T
     * @psalm-param T $t
     * @psalm-param callable(?T):void $callable
     * @return T
     */
    function makeConcrete($t, callable $callable) {
        $callable(rand(0, 1) ? $t : null);
        return $t;
    }

    $c = makeConcrete(new C(), function (?C $c) : void {});

    assertType('C', $c);
}

// Test: testStringCallableInference
namespace PsalmTest_template_function_template_24 {
    class A {
        public static function dup(string $a): string {
            return $a . $a;
        }
    }

    /**
     * @template T
     * @param iterable<T> $iter
     * @return list<T>
     */
    function toArray(iterable $iter): array {
        $data = [];
        foreach ($iter as $val) {
            $data[] = $val;
        }
        return $data;
    }

    /**
     * @template T
     * @template U
     * @param callable(T): U $predicate
     * @return callable(iterable<int, T>): iterable<int, U>
     */
    function map(callable $predicate): callable {
        return
        /** @param iterable<int, T> $iter */
        function(iterable $iter) use ($predicate): iterable {
            foreach ($iter as $key => $value) {
                yield $key => $predicate($value);
            }
        };
    }

    /** @param list<string> $strings */
    function _test(array $strings): void {}
    $a =  map([A::class, "dup"])(["a", "b", "c"]);

    assertType('iterable<int, string>', $a);
}

// Test: testClosureCallableInference
namespace PsalmTest_template_function_template_25 {
    /**
     * @template T
     * @param iterable<T> $iter
     * @return list<T>
     */
    function toArray(iterable $iter): array {
        $data = [];
        foreach ($iter as $val) {
            $data[] = $val;
        }
        return $data;
    }

    /**
     * @template T
     * @template U
     * @param callable(T): U $predicate
     * @return callable(iterable<int, T>): iterable<int, U>
     */
    function map(callable $predicate): callable {
        return
        /** @param iterable<int, T> $iter */
        function(iterable $iter) use ($predicate): iterable {
            foreach ($iter as $key => $value) {
                yield $key => $predicate($value);
            }
        };
    }

    /** @param list<string> $strings */
    function _test(array $strings): void {}

    $a = map(
        function (string $a) {
            return $a . $a;
        }
    )(["a", "b", "c"]);

    assertType('iterable<int, string>', $a);
}

// Test: inferTemplateFromCallableReturningNullableList
// Requires PHP 8.0
namespace PsalmTest_template_function_template_26 {
    /**
     * @template TNode
     * @param callable(): (list<TNode>|null) $fetch
     * @return list<TNode>
     */
    function nullable(callable $fetch): array {
        return $fetch() ?? [];
    }

    /** @var list<int>|null $ints */
    $ints = null;
    $a = nullable(fn () => $ints);

    assertType('list<int>', $a);
}

// Test: inferTemplateFromNullableListParam
// Requires PHP 8.0
namespace PsalmTest_template_function_template_27 {
    /**
     * @template T
     * @param list<T>|null $items
     * @return list<T>
     */
    function fromNullable($items): array {
        return $items ?? [];
    }

    /** @var list<int>|null $ints */
    $ints = null;
    $a = fromNullable($ints);

    assertType('list<int>', $a);
}

// Test: inferTemplateFromListOrFalseParam
// Requires PHP 8.0
namespace PsalmTest_template_function_template_28 {
    /**
     * @template T
     * @param list<T>|false $items
     * @return list<T>
     */
    function fromFalsable($items): array {
        return $items === false ? [] : $items;
    }

    /** @var list<string>|false $strings */
    $strings = false;
    $a = fromFalsable($strings);

    assertType('list<string>', $a);
}

// Test: inferTemplateFromArrayOrFalseParam
// Requires PHP 8.0
namespace PsalmTest_template_function_template_29 {
    /**
     * @template T
     * @param array<T>|false $items
     * @return list<T>
     */
    function fromFalsableArray($items): array {
        return $items === false ? [] : array_values($items);
    }

    /** @var array<string, int>|false $map */
    $map = false;
    $a = fromFalsableArray($map);

    assertType('list<int>', $a);
}

// Test: inferTemplateFromNullableListInConstructor
// Requires PHP 8.0
namespace PsalmTest_template_function_template_30 {
    /**
     * @template T
     */
    final class Coll {
        /**
         * @param list<T>|null $items
         */
        public function __construct(public ?array $items = null) {}
    }

    /** @var list<int>|null $ints */
    $ints = null;
    $a = new Coll($ints);

    assertType('Coll<int>', $a);
}

// Test: subtractArrayFromTemplateUnionWithArray
// Requires PHP 8.0
namespace PsalmTest_template_function_template_31 {
    /**
     * @template T
     * @param T|array $var
     * @return T
     */
    function notArray($var) {
        if (\is_array($var)) {
            throw new \InvalidArgumentException("");
        }

        return $var;
    }

    /** @var array<string>|int $in */
    $in = 1;
    $a = notArray($in);

    assertType('int', $a);
}

// Test: inferTemplateFromTemplateOrListUnion
// Requires PHP 8.0
namespace PsalmTest_template_function_template_32 {
    /**
     * @template T
     * @param T|list<T> $var
     * @return list<T>
     */
    function toList($var): array {
        return [];
    }

    /** @var int|list<int> $in */
    $in = 1;
    $a = toList($in);

    assertType('list<int>', $a);
}

// Test: functionTemplateDefaultForTemplateTheCallDoesNotInfer
// Requires PHP 8.0
namespace PsalmTest_template_function_template_33 {
    /**
     * @template TD = never
     * @param (callable(): TD)|null $d
     * @return string|TD
     */
    function get(?callable $d = null) {
        return "";
    }

    /**
     * @template T of bool = true
     * @param T $v
     * @return T
     */
    function flag(bool $v = true): bool {
        return $v;
    }

    /**
     * @template T = int
     * @return list<T>
     */
    function emptyListWithDefault(): array {
        return [];
    }

    /**
     * @template T
     * @return list<T>
     */
    function emptyList(): array {
        return [];
    }

    /** @var mixed $m */
    $m = null;

    $omitted = get();
    $null = get(null);
    $int = get(fn(): int => 1);
    $mixed = get(fn(): mixed => $m);
    $flag = flag();
    $with_default = emptyListWithDefault();
    $without_default = emptyList();

    assertType('string', $omitted);
    assertType('string', $null);
    assertType('1|string', $int); // SKIP: PHPantom gives `string|int`
    assertType('mixed', $mixed);
    assertType('list<int>', $with_default);
    assertType('array<never, never>', $without_default); // SKIP: PHPantom gives `list<mixed>`
}

// Test: functionTemplateBoundUsingTemplateDeclaredWithAnotherTagPrefix
// Requires PHP 8.0
namespace PsalmTest_template_function_template_34 {
    final class Foo {}

    /**
     * @psalm-template T of object
     * @template U of T
     * @param U $value
     * @return U
     */
    function same(object $value): object {
        return $value;
    }

    $foo = same(new Foo());

    assertType('Foo', $foo);
}

// Test: functionTemplateDefaultNamingEarlierTemplate
// Requires PHP 8.0
namespace PsalmTest_template_function_template_35 {
    /**
     * @template T
     * @template U = list<T>
     * @param T $t
     * @param (callable(T): U)|null $cb
     * @return U
     */
    function wrap(mixed $t, ?callable $cb = null): mixed {
        throw new \Exception();
    }

    $default = wrap(1);
    $inferred = wrap("s", fn(string $s): bool => true);

    assertType('list<1>', $default);
}

// Test: functionTemplateDefaultYieldsToArgumentEvidence
// Requires PHP 8.0
namespace PsalmTest_template_function_template_36 {
    /**
     * @template T
     * @template R = T
     * @param list<T> $list
     * @param (callable(T): R)|null $f
     * @return list<R>
     */
    function mapOr(array $list, ?callable $f = null): array {
        throw new \Exception();
    }

    /**
     * @template T = string
     * @param callable(T): void $cb
     * @return T
     */
    function fromCallbackParam(callable $cb): mixed {
        throw new \Exception();
    }

    $default = mapOr([1, 2]);
    $null = mapOr([1, 2], null);
    $closure = mapOr([1, 2], fn($x) => [$x]);
    $upper_bound = fromCallbackParam(function (int $i): void {});

    assertType('list<1|2>', $default);
    assertType('list<1|2>', $null);
    assertType('list<list{1|2}>', $closure);
    assertType('int', $upper_bound);
}

// Test: templateDefaultsFollowTheDeclarationOrderAcrossTagForms
// Requires PHP 8.0
namespace PsalmTest_template_function_template_37 {
    /**
     * @psalm-template T = int
     * @template U = list<T>
     * @return U
     */
    function f(): mixed {
        throw new \Exception();
    }

    final class C {
        /**
         * @phpstan-template T = string
         * @template U = array{T}
         * @return U
         */
        public static function m(): mixed {
            throw new \Exception();
        }
    }

    $function = f();
    $method = C::m();

    assertType('list<int>', $function);
    assertType('list{string}', $method);
}

// Test: templateDefaultNeedsEveryArgumentForTheTemplateToNameNone
// Requires PHP 8.0
namespace PsalmTest_template_function_template_38 {
    /**
     * @template T = int
     * @param (callable(): T)|null $a
     * @param (callable(): T)|null $b
     * @return T
     */
    function two(?callable $a, ?callable $b): mixed {
        throw new \Exception();
    }

    /** @var callable $callable */
    $callable = null;

    $nulls = two(null, null);
    $null_then_bare = two(null, $callable);
    $bare_then_null = two($callable, null);

    assertType('int', $nulls);
    assertType('mixed', $null_then_bare); // SKIP: PHPantom gives `int`
    assertType('mixed', $bare_then_null); // SKIP: PHPantom gives `int`
}

// Test: templateDefaultIgnoresWhatAnArgumentSaysAboutOtherTemplates
// Requires PHP 8.0
namespace PsalmTest_template_function_template_39 {
    /**
     * @template T = int
     * @template U
     * @param (callable(): T)|list<U> $value
     * @return array{T, U}
     */
    function select(callable|array $value): array {
        throw new \Exception();
    }

    $selected = select([true]);

    assertType('list{int, true}', $selected);
}

// Test: templateDefaultsFollowTheDeclarationOrderWhenAPrefixedTagComesLater
// Requires PHP 8.0
namespace PsalmTest_template_function_template_40 {
    /**
     * @template T = int
     * @psalm-template U = list<T>
     * @return U
     */
    function f(): mixed {
        throw new \Exception();
    }

    $value = f();

    assertType('list<int>', $value);
}

// Test: templateDefaultUsingKeyOfAnEarlierTemplate
// Requires PHP 8.0
namespace PsalmTest_template_function_template_41 {
    /**
     * @template T of array
     * @template K of array-key = key-of<T>
     * @param T $array
     * @param (callable(): K)|null $pick
     * @return K
     */
    function firstKey(array $array, ?callable $pick = null): int|string {
        throw new \Exception();
    }

    $key = firstKey(["x" => 1]);

    assertType('\'x\'', $key);
}

// Test: methodTemplateDefaultNamingParent
// Requires PHP 8.0
namespace PsalmTest_template_function_template_42 {
    class Par {}

    final class Child extends Par {
        /**
         * @template R of Par = parent
         * @return R
         */
        public function make(): Par {
            throw new \Exception();
        }
    }

    $made = (new Child())->make();

    assertType('Par', $made);
}

// Test: iterableTemplateFromSingleArgIterableSubclass
namespace PsalmTest_template_function_template_43 {
    /**
     * @template TKey
     * @template TValue
     * @param iterable<TKey, TValue> $items
     * @return list<TValue>
     */
    function returnChunk(iterable $items): array { return []; }

    /**
     * @template TValue
     * @extends \ArrayObject<int, TValue>
     * @psalm-capabilities read-props|write-this-props
     */
    class A extends \ArrayObject {}

    /** @var A<string> $input */
    $input = new A();
    $a = returnChunk($input);

    assertType('list<string>', $a);
}

// Test: templateOrStringIsNotBoundToALiteralString
namespace PsalmTest_template_function_template_44 {
    /**
     * @template T
     * @param T|string $arg
     * @return T
     */
    function notString($arg) {
        if (is_string($arg)) {
            throw new \Exception();
        }

        return $arg;
    }

    $foo = random_int(0, 1) ? "foobar" : [];
    $bar = notString($foo);

    assertType('array<never, never>', $bar);
}

// Test: templateOrIntIsNotBoundToALiteralInt
namespace PsalmTest_template_function_template_45 {
    /**
     * @template T
     * @param T|int $arg
     * @return T
     */
    function notInt($arg) { throw new \Exception(); }

    $r = notInt(random_int(0, 1) ? 5 : "x");

    assertType('\'x\'', $r);
}

// Test: templateOrStringStillTakesTheOtherTypesOfTheArgument
namespace PsalmTest_template_function_template_46 {
    /**
     * @template T
     * @param T|string $arg
     * @return T
     */
    function notString($arg) { throw new \Exception(); }

    /** @var int|"lit"|null $v */
    $v = 1;
    $r = notString($v);

    assertType('int|null', $r);
}

// Test: templateOrObjectIsNotBoundToAnObject
namespace PsalmTest_template_function_template_47 {
    /**
     * @template T
     * @param T|object $arg
     * @return T
     */
    function notObject($arg) { throw new \Exception(); }

    /** @var \stdClass|array<string, int> $a */
    $a = new \stdClass();
    $r = notObject($a);

    assertType('array<string, int>', $r);
}

// Test: templateOrIntIsNotBoundToAnIntLiteralOfAMixedInput
namespace PsalmTest_template_function_template_48 {
    /**
     * @template T
     * @param T|int $arg
     * @return T
     */
    function notInt($arg) { throw new \Exception(); }

    /** @var "x"|5 $b */
    $b = 5;
    $r = notInt($b);
    $single = notInt("lit");

    assertType('\'x\'', $r);
    assertType('\'lit\'', $single);
}

// Test: templateOrIterableOfTheTemplateIsBoundByTheIterablesOfTheArgument
namespace PsalmTest_template_function_template_49 {
    /**
     * @template TKey of array-key
     * @template TValue
     * @implements \IteratorAggregate<TKey, TValue>
     */
    final class Coll implements \IteratorAggregate {
        public function getIterator(): \Iterator { throw new \Exception(); }

        /**
         * @template TWrapValue
         * @param iterable<array-key, TWrapValue>|TWrapValue $value
         * @return Coll<array-key, TWrapValue>
         */
        public static function wrap($value): Coll { throw new \Exception(); }
    }

    /** @var Coll<array-key, mixed>|array<array-key, mixed> $in */
    $in = [];
    $w = Coll::wrap($in);

    assertType('Coll<array-key, mixed>', $w);
}

// Test: methodClassStringTemplateTakesAClassOfItsBound
namespace PsalmTest_template_function_template_50 {
    interface Vehicle {}
    class Car implements Vehicle {}

    class Garage {
        /**
         * @template U of Vehicle
         * @param class-string<U> $class
         * @return list<U>
         */
        public function find(string $class): array { return []; }
    }

    $cars = (new Garage)->find(Car::class);

    assertType('list<Car>', $cars);
}

// Test: methodTemplateBoundTakesAConstructedGenericOfASubtype
// Requires PHP 8.0
namespace PsalmTest_template_function_template_51 {
    /** @template T */
    final class Coll {
        /** @param list<T> $items */
        public function __construct(public array $items) {}
    }
    class A {}
    class B extends A {}
    final class C extends B {}

    final class Finder {
        /**
         * @template TB of B
         * @param Coll<TB> $coll
         * @return TB
         */
        public function first(Coll $coll): B { return $coll->items[0]; }
    }

    $c = (new Finder)->first(new Coll([new C()]));
    $b = (new Finder)->first(new Coll([new B()]));

    assertType('C', $c);
    assertType('B', $b);
}

// Test: conditionalReturnOnArgumentOnlyCoercedToTheBoundKeepsTheBoundPartsItContains
namespace PsalmTest_template_function_template_52 {
    /** @return array|scalar */
    function arrayOrScalar() {
        return "";
    }

    /** @return array|int */
    function arrayOrInt() {
        return [];
    }

    $from_scalar = substr_replace(arrayOrScalar(), "x", 0, 1);
    $from_int = substr_replace(arrayOrInt(), "x", 0, 1);

    assertType('array<array-key, string>|string', $from_scalar);
    assertType('array<array-key, string>', $from_int); // SKIP: PHPantom gives `array<array-key, string>|string`
}

// Test: closureReturningNullStillBindsATemplateOfTheCalledFunction
// Requires PHP 8.1
namespace PsalmTest_template_function_template_53 {
    /**
     * @template X
     * @param callable(): X $f
     * @return X
     */
    function produce(callable $f) {
        return $f();
    }

    function maybe(): ?int {
        return null;
    }

    $a = produce(fn() => null);
    $b = produce(maybe(...));
    $c = array_map(fn(int $i) => null, [1, 2]);

    assertType('null', $a);
    assertType('int|null', $b);
    assertType('list{null, null}', $c);
}
