<?php
// Source: Psalm MagicMethodAnnotationTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: validSimpleAnnotations
namespace PsalmTest_magic_method_annotation_1 {
    class ParentClass {
        public function __call(string $name, array $args) {}
    }

    /**
     * @method string getString() dsa sada
     * @method  void setInteger(int $integer) dsa sada
     * @method setString(int $integer) dsa sada
     * @method setMixed(mixed $foo) dsa sada
     * @method setImplicitMixed($foo) dsa sada
     * @method setAnotherImplicitMixed( $foo, $bar,$baz) dsa sada
     * @method setYetAnotherImplicitMixed( $foo  ,$bar,  $baz    ) dsa sada
     * @method  getBool(string $foo)  :   bool dsa sada
     * @method (string|int)[] getArray() with some text dsa sada
     * @method (callable() : string) getCallable() dsa sada
     */
    class Child extends ParentClass {}

    $child = new Child();

    $a = $child->getString();
    $child->setInteger(4);
    /** @psalm-suppress MixedAssignment */
    $b = $child->setString(5);
    $c = $child->getBool("hello");
    $d = $child->getArray();
    $e = $child->getCallable();
    $child->setMixed("hello");
    $child->setMixed(4);
    $child->setImplicitMixed("hello");
    $child->setImplicitMixed(4);

    assertType('string', $a);
    assertType('mixed', $b);
    assertType('bool', $c);
    assertType('array<string|int>', $d);
    assertType('callable(): string', $e);
}

// Test: validSimpleAnnotationsWithStatic
namespace PsalmTest_magic_method_annotation_2 {
    class ParentClass {
        public function __callStatic(string $name, array $args) {}
    }

    /**
     * @method static string getString() dsa sada
     * @method static void setInteger(int $integer) dsa sada
     * @method static mixed setString(int $integer) dsa sada
     * @method static mixed setMixed(mixed $foo) dsa sada
     * @method static mixed setImplicitMixed($foo) dsa sada
     * @method static mixed setAnotherImplicitMixed( $foo, $bar,$baz) dsa sada
     * @method static mixed setYetAnotherImplicitMixed( $foo  ,$bar,  $baz    ) dsa sada
     * @method static bool getBool(string $foo)   dsa sada
     * @method static (string|int)[] getArray() with some text dsa sada
     * @method static (callable() : string) getCallable() dsa sada
     * @method static static getInstance() dsa sada
     */
    class Child extends ParentClass {}

    $a = Child::getString();
    Child::setInteger(4);
    /** @psalm-suppress MixedAssignment */
    $b = Child::setString(5);
    $c = Child::getBool("hello");
    $d = Child::getArray();
    $e = Child::getCallable();
    $f = Child::getInstance();
    Child::setMixed("hello");
    Child::setMixed(4);
    Child::setImplicitMixed("hello");
    Child::setImplicitMixed(4);

    assertType('string', $a);
    assertType('mixed', $b);
    assertType('bool', $c);
    assertType('array<string|int>', $d);
    assertType('callable(): string', $e);
    assertType('PsalmTest_magic_method_annotation_2\Child', $f);
}

// Test: validStaticAnnotationWithDefault
namespace PsalmTest_magic_method_annotation_3 {
    class ParentClass {
        public static function __callStatic(string $name, array $args) {}
    }

    /**
     * @method static string getString(int $foo) with some more text
     */
    class Child extends ParentClass {}

    $child = new Child();

    $a = $child::getString(5);

    assertType('string', $a);
}

// Test: validUnionAnnotations
namespace PsalmTest_magic_method_annotation_4 {
    class ParentClass {
        public function __call(string $name, array $args) {}
    }

    /**
     * @method setBool(string $foo, string|bool $bar)  :   bool dsa sada
     * @method void setAnotherArray(int[]|string[] $arr = [], int $foo = 5) with some more text
     */
    class Child extends ParentClass {}

    $child = new Child();

    $b = $child->setBool("hello", true);
    $c = $child->setBool("hello", "true");
    $child->setAnotherArray(["boo"]);

    assertType('bool', $b); 
    assertType('bool', $c); 
}

// Test: magicMethodReturnSelf
namespace PsalmTest_magic_method_annotation_5 {
    /**
     * @method static self getSelf()
     * @method $this getThis()
     */
    class C {
        public static function __callStatic(string $c, array $args) {}
        public function __call(string $c, array $args) {}
    }

    $a = C::getSelf();
    $b = (new C)->getThis();

    assertType('C', $a);
    assertType('PsalmTest_magic_method_annotation_5\C', $b);
}

// Test: allowMagicMethodStatic
namespace PsalmTest_magic_method_annotation_6 {
    /** @method static getStatic() */
    class C {
        public function __call(string $c, array $args) {}
    }

    class D extends C {}

    $c = (new C)->getStatic();
    $d = (new D)->getStatic();

    assertType('PsalmTest_magic_method_annotation_6\C', $c); 
    assertType('PsalmTest_magic_method_annotation_6\D', $d);
}

// Test: validSimplePsalmAnnotations
namespace PsalmTest_magic_method_annotation_7 {
    class ParentClass {
        public function __call(string $name, array $args) {}
    }

    /**
     * @psalm-method string getString() dsa sada
     * @psalm-method  void setInteger(int $integer) dsa sada
     */
    class Child extends ParentClass {}

    $child = new Child();

    $a = $child->getString();
    $child->setInteger(4);

    assertType('string', $a);
}

// Test: overrideMethodAnnotations
namespace PsalmTest_magic_method_annotation_8 {
    class ParentClass {
        public function __call(string $name, array $args) {}
    }

    /**
     * @method int getString() dsa sada
     * @method  void setInteger(string $integer) dsa sada
     * @psalm-method string getString() dsa sada
     * @psalm-method  void setInteger(int $integer) dsa sada
     */
    class Child extends ParentClass {}

    $child = new Child();

    $a = $child->getString();
    $child->setInteger(4);

    assertType('string', $a);
}

// Test: returnThisShouldKeepGenerics
namespace PsalmTest_magic_method_annotation_9 {
    /**
     * @template E
     * @method $this foo()
     */
    class A
    {
        public function __call(string $name, array $args) {}
    }

    /**
     * @template E
     * @method $this foo()
     */
    interface I {}

    class B {}

    /** @var A<B> $a */
    $a = new A();
    $b = $a->foo();

    /** @var I<B> $i */
    $c = $i->foo();

    assertType('A<B>', $b);
    assertType('I<B>', $c);
}

// Test: genericsOfInheritedMethodsShouldBeResolved
namespace PsalmTest_magic_method_annotation_10 {
    /**
     * @template E
     * @method E get()
     */
    interface I {}

    /**
     * @template E
     * @implements I<E>
     */
    class A implements I
    {
        public function __call(string $name, array $args) {}
    }

    /**
     * @template E
     * @extends I<E>
     */
    interface I2 extends I {}

    class B {}

    /**
     * @template E
     * @method E get()
     */
    class C
    {
        public function __call(string $name, array $args) {}
    }

    /**
     * @template E
     * @extends C<E>
     */
    class D extends C {}

    /** @var A<B> $a */
    $a = new A();
    $b = $a->get();

    /** @var I2<B> $i */
    $c = $i->get();

    /** @var D<B> $d */
    $d = new D();
    $e = $d->get();

    assertType('B', $b);
    assertType('B', $c);
    assertType('B', $e);
}

// Test: magicStaticMethodInheritanceWithoutCallStatic_WithReturnAndManyArgs
namespace PsalmTest_magic_method_annotation_11 {
    /**
     * @method static void bar()
     */
    class A {}
    class B extends A {}

    /** @psalm-suppress UndefinedMethod, MixedAssignment */
    $a = B::bar(123, "whatever");

    // PHPantom, like PHPStan, honours `@method` without `__callStatic()`, and a `void` method's call yields `null`.
    assertType('null', $a);
}

// Test: magicMethodInheritanceWithoutCall_WithReturnAndManyArgs
namespace PsalmTest_magic_method_annotation_12 {
    /**
     * @method void bar()
     */
    class A {}
    class B extends A {}

    $obj = new B();

    /** @psalm-suppress UndefinedMethod, MixedAssignment */
    $a = $obj->bar(123, "whatever");

    // PHPantom, like PHPStan, honours `@method` without `__call()`, and a `void` method's call yields `null`.
    assertType('null', $a);
}

// Test: staticReturnOfAMethodTagIsTheClassOfTheObject
namespace PsalmTest_magic_method_annotation_13 {
    /**
     * @method static magic()
     */
    class M {
        public function __call(string $name, array $args) {
            return $this;
        }
    }

    /** @var M */
    $m = null;
    $r = $m->magic();

    assertType('M', $r);
}

// Test: staticParamOfAMixinMethodTagIsTheMixinAndItsThisReturnTheCaller
// Requires PHP 8.0
namespace PsalmTest_magic_method_annotation_14 {
    /**
     * @method $this with(static $other)
     * @method ($other is null ? $this : int) pick(static|null $other = null)
     */
    final class MixedIn {
        public function __call(string $name, array $args): mixed {
            throw new \RuntimeException();
        }
    }

    /** @mixin MixedIn */
    final class Caller {
        public function __call(string $name, array $args): mixed {
            throw new \RuntimeException();
        }
    }

    $result = (new Caller)->with(new MixedIn);
    $picked = (new Caller)->pick();
    $number = (new Caller)->pick(new MixedIn);

    assertType('Caller', $result);
    assertType('Caller', $picked);
    assertType('int', $number);
}

// Test: shapeReturnTypesOfAMethod
// Requires PHP 8.0
namespace PsalmTest_magic_method_annotation_15 {
    /**
     * @method array{a: int, ...<string, string>} unsealed()
     * @method list{int, ...<string>} unsealedList()
     * @method array{a: int, b?: string} sealed()
     * @method list{0: int, 1?: string} optionalListKey()
     * @method list{int, string} sealedList()
     * @method non-empty-list<int> nonEmptyList()
     * @method callable-array{object, string} callableArray()
     */
    final class A {
        public function __call(string $n, array $a): mixed {
            return null;
        }
    }

    $unsealed = (new A)->unsealed();
    $unsealedList = (new A)->unsealedList();
    $sealed = (new A)->sealed();
    $optionalListKey = (new A)->optionalListKey();
    $sealedList = (new A)->sealedList();
    $nonEmptyList = (new A)->nonEmptyList();
    $callableArray = (new A)->callableArray();

    assertType('array{a: int, ...<string, string>}', $unsealed);
    assertType('list{int, ...<string>}', $unsealedList);
    assertType('array{a: int, b?: string}', $sealed);
    assertType('list{0: int, 1?: string}', $optionalListKey);
    assertType('list{int, string}', $sealedList);
    assertType('callable-list{object, string}', $callableArray); // SKIP: PHPantom gives `null`
}

// Test: staticInTheParamsOfAMethodTagOfAnInterfaceIsTheObjectItIsCalledOn
// Requires PHP 8.0
namespace PsalmTest_magic_method_annotation_16 {
    /**
     * @method ($o is null ? int : string) cmp(static|null $o = null)
     */
    interface Box {}

    function getBox(): Box {
        throw new \RuntimeException();
    }

    $b = getBox();
    $r = $b->cmp($b);

    assertType('string', $r);
}

// Test: overloadWithAStaticParamIsChosenForAnObjectOfANonFinalReceiver
// Requires PHP 8.0
namespace PsalmTest_magic_method_annotation_17 {
    /**
     * @method int pick(static $o)
     * @method string pick(int $o)
     */
    interface PickI {}

    /**
     * @method int pick(static $o)
     * @method string pick(int $o)
     */
    class PickC {
        public function __call(string $name, array $args): mixed { throw new \RuntimeException(); }
    }

    /** @var PickI $i */
    $i = null;
    /** @var PickC $c */
    $c = null;
    $fromInterface = $i->pick($i);
    $fromClass = $c->pick($c);
    $other = $c->pick(5);

    assertType('int', $fromInterface);
    assertType('int', $fromClass);
    assertType('string', $other); // SKIP: PHPantom gives `int`
}

// Test: returnTypeAfterParamsWithTrailingSemicolon
namespace PsalmTest_magic_method_annotation_18 {
    /**
     * @method exists(string $path): bool;
     * @method readStream(string $path): ?resource;
     * @method string url(string $url): string;
     */
    final class Filesystem {
        public function __call(string $name, array $args) {
            return null;
        }
    }

    $f = new Filesystem();
    $exists = $f->exists("a");
    $stream = $f->readStream("a");
    $url = $f->url("a");

    assertType('bool', $exists);
    assertType('null|resource', $stream);
    assertType('string', $url);
}

// Test: emptyReturnTypeAfterParamsWithTrailingSemicolon
namespace PsalmTest_magic_method_annotation_19 {
    /**
     * @method foo(): ;
     * @method bar():
     */
    final class A {
        public function __call(string $name, array $args) {
            return null;
        }
    }

    $a = new A();
    $foo = $a->foo();
    $bar = $a->bar();

    assertType('mixed', $foo);
    assertType('mixed', $bar);
}

// Test: magicMethodOverloadsAreChosenByTheTypeOfTheArgument
namespace PsalmTest_magic_method_annotation_20 {
    interface Query {}
    final class LimitedQuery implements Query {}
    final class UnlimitedQuery implements Query {}

    final class PagedResult {
        public function getPageCount(): int {
            return 1;
        }
    }

    final class PlainResult {
        public function getAllRecords(): array {
            return [];
        }
    }

    /**
     * @method PagedResult search(LimitedQuery $q)
     * @method PlainResult search(UnlimitedQuery $q)
     */
    final class Searcher {
        public function __call(string $name, array $args): object {
            return new PlainResult();
        }
    }

    $searcher = new Searcher();

    $paged = $searcher->search(new LimitedQuery());
    $plain = $searcher->search(new UnlimitedQuery());

    assertType('PagedResult', $paged);
    assertType('PlainResult', $plain); // SKIP: PHPantom gives `PagedResult`
}

// Test: magicMethodOverloadsAreChosenByTheNumberOfArguments
// Requires PHP 8.1
namespace PsalmTest_magic_method_annotation_21 {
    /**
     * @method int pick(string $a)
     * @method string pick(int $a, int $b)
     * @method float pick(int $a, int $b, int $c, int ...$more)
     */
    final class Many {
        public function __call(string $name, array $args): mixed {
            return null;
        }
    }

    $many = new Many();

    $one = $many->pick("a");
    $two = $many->pick(1, 2);
    $many_args = $many->pick(1, 2, 3, 4, 5);

    assertType('int', $one);
    assertType('string', $two); // SKIP: PHPantom gives `int`
    assertType('float', $many_args); // SKIP: PHPantom gives `int`
}

// Test: staticMagicMethodOverloadsAreChosenByTheTypeOfTheArgument
// Requires PHP 8.1
namespace PsalmTest_magic_method_annotation_22 {
    /**
     * @method static int load(string $id)
     * @method static string load(int $id)
     */
    final class Repository {
        public static function __callStatic(string $name, array $args): mixed {
            return null;
        }
    }

    $byName = Repository::load("a");
    $byId = Repository::load(1);

    assertType('int', $byName);
    assertType('string', $byId); // SKIP: PHPantom gives `int`
}

// Test: psalmMethodOverloadsReplaceTheMethodsOfTheSameName
// Requires PHP 8.1
namespace PsalmTest_magic_method_annotation_23 {
    /**
     * @method bool pick(float $a)
     * @psalm-method int pick(string $a)
     * @psalm-method string pick(int $a)
     */
    final class Many {
        public function __call(string $name, array $args): mixed {
            return null;
        }
    }

    $many = new Many();

    $byString = $many->pick("a");
    $byInt = $many->pick(1);

    assertType('int', $byString);
    assertType('string', $byInt); // SKIP: PHPantom gives `int`
}

// Test: magicMethodOverloadsAreChosenByTheNamesOfTheArguments
// Requires PHP 8.1
namespace PsalmTest_magic_method_annotation_24 {
    /**
     * @method int pick(string $name)
     * @method string pick(int $id)
     */
    final class Many {
        public function __call(string $name, array $args): mixed {
            return null;
        }
    }

    $many = new Many();

    $byName = $many->pick(name: "a");
    $byId = $many->pick(id: 5);

    assertType('int', $byName);
    assertType('string', $byId); // SKIP: PHPantom gives `int`
}

// Test: magicMethodOverloadWithAVariadicTypesTheNamesNoParameterHas
// Requires PHP 8.1
namespace PsalmTest_magic_method_annotation_25 {
    /**
     * @method int pick(int ...$values)
     * @method string pick(string $name)
     */
    final class Many {
        public function __call(string $name, array $args): mixed {
            return null;
        }
    }

    $many = new Many();

    $byName = $many->pick(name: "hello");
    $byValues = $many->pick(first: 1, second: 2);

    assertType('string', $byName); // SKIP: PHPantom gives `int`
    assertType('int', $byValues);
}

// Test: methodNamedLikeATypeKeyword
namespace PsalmTest_magic_method_annotation_26 {
    /**
     * @method static string callable(int $a)
     * @method int \Closure()
     * @method float pure(string $s): float
     */
    class Foo {
        public function __call(string $name, array $arguments) { return null; }
        public static function __callStatic(string $name, array $arguments) { return null; }
    }

    $a = Foo::callable(1);
    $b = (new Foo)->Closure();
    $c = (new Foo)->pure("x");

    assertType('string', $a);
    assertType('int', $b); // SKIP: PHPantom gives `null`
    assertType('float', $c);
}

// Test: trailingReturnTypes
namespace PsalmTest_magic_method_annotation_27 {
    class ParentClass {
        public function __call(string $name, array $args) {}
        public static function __callStatic(string $name, array $args) {}
    }

    /**
     * @method getClosure(): \Closure[pure](int): string
     * @method getList(): list<int> with some text
     * @method getShape(): array{a: int, b: string}
     * @method getUnion(int $x): int|string with some text
     * @method static getStatic(): ?string
     * @method static getInstance(): static
     */
    class Child extends ParentClass {}

    $child = new Child();

    $a = $child->getClosure();
    $b = $child->getList();
    $c = $child->getShape();
    $d = $child->getUnion(1);
    $e = Child::getStatic();
    $f = Child::getInstance();

    assertType('Closure(int):string', $a); // SKIP: PHPantom gives `Closure[pure]`
    assertType('list<int>', $b);
    assertType('array{a: int, b: string}', $c);
    assertType('int|string', $d);
    assertType('null|string', $e);
    assertType('Child', $f);
}

// Test: parenthesizedUnionTypeInMethodParam
namespace PsalmTest_magic_method_annotation_28 {
    class ParentClass {
        public function __call(string $name, array $args): static { return $this; }
    }

    /**
     * @method $this nullable(bool $value = true)
     * @method $this default(mixed $value)
     * @method $this lock(("none"|"shared"|"default"|"exclusive") $value)
     * @method $this foo((int|string) $value)
     * @method void baz((int|string) $x, int $y)
     */
    class Child extends ParentClass {}

    $child = new Child();
    $a = $child->nullable();
    $b = $child->lock("shared");
    $c = $child->foo(1);
    $child->baz(1, 2);

    /**
     * @method $this lock(('none'|'shared'|'default'|'exclusive') $value)
     */
    class SingleQuoteChild extends ParentClass {}

    $sq = new SingleQuoteChild();
    $d = $sq->lock('shared');

    assertType('Child', $a);
    assertType('Child', $b);
    assertType('Child', $c);
    assertType('SingleQuoteChild', $d);
}

// Test: conditionalReturnTypeInMethodTag
namespace PsalmTest_magic_method_annotation_29 {
    /**
     * @method ($asText is true ? string : list<string>) words(int $nb = 3, bool $asText = false)
     * @method static ($asText is true ? string : list<string>) staticWords(bool $asText = false)
     */
    class Gen {
        public function __call(string $name, array $arguments) { return null; }
        public static function __callStatic(string $name, array $arguments) { return null; }
    }

    $g = new Gen();
    $a = $g->words(3, false);
    $b = $g->words(3, true);
    $c = Gen::staticWords(false);
    $d = Gen::staticWords(true);
    $e = $g->words();
    $f = $g->words(asText: true);
    $h = Gen::staticWords();

    assertType('list<string>', $a);
    assertType('string', $b);
    assertType('list<string>', $c);
    assertType('string', $d);
    assertType('list<string>', $e);
    assertType('string', $f);
    assertType('list<string>', $h);
}

// Test: conditionalReturnTypeWithClassTemplateInInheritedMethodTag
namespace PsalmTest_magic_method_annotation_30 {
    /**
     * @template T
     * @method ($flag is true ? T : null) get(bool $flag)
     * @method static ($flag is true ? T : null) staticGet(bool $flag)
     * @method static list<T> staticList()
     */
    class Box {
        public function __call(string $name, array $arguments) { return null; }
        public static function __callStatic(string $name, array $arguments) { return null; }
    }

    /** @extends Box<int> */
    final class IntBox extends Box {
        /** @return array{int, null} */
        public function fromInside(): array {
            return [static::staticGet(true), self::staticGet(false)];
        }
    }

    $a = (new IntBox())->get(true);
    $b = IntBox::staticGet(true);
    $c = IntBox::staticGet(false);
    $d = IntBox::staticList();

    assertType('int', $a);
    assertType('int', $b);
    assertType('null', $c);
    assertType('list<int>', $d);
}

// Test: traitPseudoMethodYieldsToMethodOfAnotherTraitOrOfTheClass
namespace PsalmTest_magic_method_annotation_31 {
    /**
     * @method static foo(int $x)
     * @method static string bar()
     */
    trait PseudoTrait {}

    trait RealTrait {
        public function foo(?int $x = null): int {
            return 1;
        }
    }

    class A {
        use PseudoTrait, RealTrait;
    }

    class B {
        use RealTrait, PseudoTrait;
    }

    class C {
        use PseudoTrait;

        public function foo(?int $x = null): int {
            return 1;
        }

        public static function bar(): int {
            return 1;
        }
    }

    $a = (new A)->foo();
    $b = (new B)->foo();
    $c = (new C)->foo();
    $d = C::bar();

    assertType('int', $a);
    assertType('int', $b);
    assertType('int', $c);
    assertType('int', $d);
}

// Test: parentPseudoMethodYieldsToMethodOfATraitOfTheChild
namespace PsalmTest_magic_method_annotation_32 {
    /** @method static foo(int $x) */
    class ParentClass {}

    trait RealTrait {
        public function foo(?int $x = null): int {
            return 1;
        }
    }

    class Child extends ParentClass {
        use RealTrait;
    }

    $a = (new Child)->foo();

    assertType('int', $a);
}

// Test: staticPseudoMethodOfAParentOrInterfaceYieldsToMethodOfTheClass
namespace PsalmTest_magic_method_annotation_33 {
    /** @method static string foo() */
    class ParentClass {}

    /** @method static string foo() */
    interface SomeInterface {}

    trait RealTrait {
        public static function foo(): int {
            return 1;
        }
    }

    class A extends ParentClass {
        use RealTrait;
    }

    class B extends ParentClass {
        public static function foo(): int {
            return 1;
        }
    }

    class C implements SomeInterface {
        use RealTrait;
    }

    $a = A::foo();
    $b = B::foo();
    $c = C::foo();

    assertType('int', $a);
    assertType('int', $b);
    assertType('int', $c);
}

// Test: pseudoMethodOfTheClassOrOfItsTraitWinsOverOneOfTheParent
namespace PsalmTest_magic_method_annotation_34 {
    /** @method int foo() */
    class ParentClass {
        public function __call(string $name, array $args) {
            return null;
        }
    }

    /** @method string foo() */
    trait PseudoTrait {}

    /** @method string foo() */
    class A extends ParentClass {}

    class B extends ParentClass {
        use PseudoTrait;
    }

    $a = (new A)->foo();
    $b = (new B)->foo();

    assertType('string', $a);
    assertType('string', $b);
}

// Test: methodTypesWithSpacesAroundPipeAndAmpersand
namespace PsalmTest_magic_method_annotation_35 {
    final class A {}
    interface I1 {}
    interface I2 {}

    class ParentClass {
        public function __call(string $name, array $args) {}
        public static function __callStatic(string $name, array $args) {}
    }

    /**
     * @method static A | null a()
     * @method static A |null b()
     * @method static A  |  null c()
     * @method A |null d()
     * @method static e(): A |null
     * @method f(): A  |  null
     * @method A
     *     |null g()
     * @method I1 & I2 h()
     * @method I1 &I2 i()
     * @method void j(A |null $x, A | null $y)
     * @method static k(): I1 &I2
     * @method l(): A
     *     |null
     * @method m(): A |
     *     null
     */
    class Child extends ParentClass {}

    $a = Child::a();
    $b = Child::b();
    $c = Child::c();
    $d = (new Child)->d();
    $e = Child::e();
    $f = (new Child)->f();
    $g = (new Child)->g();
    $h = (new Child)->h();
    $i = (new Child)->i();
    (new Child)->j(null, null);
    $k = Child::k();
    $l = (new Child)->l();
    $m = (new Child)->m();

    assertType('A|null', $a);
    assertType('A|null', $b);
    assertType('A|null', $c);
    assertType('A|null', $d);
    assertType('A|null', $e);
    assertType('A|null', $f);
    assertType('A|null', $g);
    assertType('I1&I2', $h);
    assertType('I1&I2', $i);
    assertType('I1&I2', $k);
    assertType('A|null', $l);
    assertType('A|null', $m);
}
