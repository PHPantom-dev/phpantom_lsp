<?php
// Source: Psalm MixinAnnotationTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: validSimpleAnnotations
namespace PsalmTest_mixin_annotation_1 {
    class ParentClass {
        public function __call(string $name, array $args) {}
        public static function __callStatic(string $name, array $args) {}
    }

    class Provider {
        public function getString() : string {
            return "hello";
        }

        public function setInteger(int $i) : void {}

        public static function getInt() : int {
            return 5;
        }
    }

    /** @mixin Provider */
    class Child extends ParentClass {}

    $child = new Child();

    $a = $child->getString();
    $b = $child::getInt();

    assertType('string', $a);
    assertType('int', $b);
}

// Test: wrapCustomIterator
namespace PsalmTest_mixin_annotation_2 {
    /**
     * @implements \Iterator<1, 2>
     */
    class Subject implements \Iterator {
        /**
         * the index method exists
         *
         * @param int $index
         * @return bool
         */
        public function index($index) {
            return true;
        }

        public function current() {
            return 2;
        }

        public function next() {}

        public function key() {
            return 1;
        }

        public function valid() {
            return false;
        }

        public function rewind() {}
    }

    $iter = new \IteratorIterator(new Subject());
    $b = $iter->index(0);

    assertType('bool', $b);
}

// Test: templatedMixin
namespace PsalmTest_mixin_annotation_3 {
    /**
     * @template T
     */
    abstract class Foo {
        /** @return T */
        abstract public function hi();
    }

    /**
     * @mixin Foo<string>
     */
    class Bar {}

    $bar = new Bar();
    $b = $bar->hi();

    assertType('string', $b);
}

// Test: multipleMixins
namespace PsalmTest_mixin_annotation_4 {
    class MixinA {
        function a(): string { return "foo"; }
    }

    class MixinB {
        function b(): int { return 0; }
    }

    /**
     * @mixin MixinA
     * @mixin MixinB
     */
    class Test {}

    $test = new Test();

    $a = $test->a();
    $b = $test->b();

    assertType('string', $a);
    assertType('int', $b);
}

// Test: templatedMixinBindStatic
namespace PsalmTest_mixin_annotation_5 {
    /**
     * @template-covariant TModel of Model
     */
    class QueryBuilder {
        /**
         * @return list<TModel>
         */
        public function getInner() {
            return [];
        }
    }

    /**
     * @mixin QueryBuilder<static>
     */
    abstract class Model {}

    class FooModel extends Model {}

    $f = new FooModel();
    $g = $f->getInner();

    assertType('list<PsalmTest_mixin_annotation_5\FooModel>', $g);
}

// Test: mixinInheritMagicMethods
namespace PsalmTest_mixin_annotation_6 {
    /**
     * @method $this active()
     */
    class A {
        public function __call(string $name, array $arguments) {}
    }

    /**
     * @mixin A
     */
    class B {
        public function __call(string $name, array $arguments) {}
    }

    $b = new B;
    $c = $b->active();

    assertType('PsalmTest_mixin_annotation_6\B', $c);
}

// Test: inaccessiblePropertyOfAClassWithGetterIsReadFromItsMixin
// Requires PHP 8.3
namespace PsalmTest_mixin_annotation_7 {
    /** @mixin Extras */
    final class Host {
        private int $secret = 1;
        protected int $hidden = 2;

        public function __get(string $name): mixed {
            return null;
        }

        public function inside(): int {
            return $this->secret + $this->hidden;
        }
    }

    final class Extras {
        public int $secret = 3;
        public int $hidden = 4;
    }

    $host = new Host();
    $secret = $host->secret;
    $hidden = $host->hidden;

    assertType('int', $secret);
    assertType('int', $hidden);
}

// Test: ownMixinExtendsInheritedMixins
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_8 {
    final class QueryBuilder
    {
        public function where(string $column): self
        {
            return $this;
        }
    }

    /** @mixin QueryBuilder */
    abstract class Record
    {
        /** @param list<mixed> $args */
        public function __call(string $name, array $args): mixed
        {
            return null;
        }

        /** @param list<mixed> $args */
        public static function __callStatic(string $name, array $args): mixed
        {
            return null;
        }
    }

    final class Helper
    {
        public function marker(): int
        {
            return 1;
        }
    }

    /** @mixin Helper */
    final class AnnotatedRecord extends Record {}

    $record = new AnnotatedRecord();
    $a = $record->where("id");
    $b = $record->marker();
    $c = AnnotatedRecord::where("id");

    assertType('QueryBuilder', $a); // SKIP: PHPantom gives `AnnotatedRecord`
    assertType('int', $b);
    assertType('QueryBuilder', $c); // SKIP: PHPantom gives `AnnotatedRecord`
}

// Test: nearestOfInheritedMixinsWins
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_9 {
    final class GrandparentMixin
    {
        public function a(): int { return 1; }
        public function b(): int { return 1; }
        public function c(): int { return 1; }
    }

    final class ParentMixin
    {
        public function b(): string { return ""; }
        public function c(): string { return ""; }
    }

    final class ChildMixin
    {
        public function c(): bool { return true; }
    }

    /** @mixin GrandparentMixin */
    abstract class GrandparentHost
    {
        /** @param list<mixed> $args */
        public function __call(string $name, array $args): mixed
        {
            return null;
        }
    }

    /** @mixin ParentMixin */
    abstract class ParentHost extends GrandparentHost {}

    /** @mixin ChildMixin */
    final class ChildHost extends ParentHost {}

    $host = new ChildHost();
    $a = $host->a();
    $b = $host->b();
    $c = $host->c();

    assertType('int', $a);
    assertType('string', $b);
    assertType('bool', $c);
}

// Test: inheritedGenericMixinBindsTheTemplatesOfItsDeclaringClass
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_10 {
    /** @template TValue */
    final class Box
    {
        /** @return TValue */
        public function get(): mixed
        {
            throw new \RuntimeException();
        }
    }

    final class Helper
    {
        public function marker(): int
        {
            return 1;
        }
    }

    /**
     * @template T
     * @mixin Box<T>
     */
    abstract class Base
    {
        /** @param list<mixed> $args */
        public function __call(string $name, array $args): mixed
        {
            return null;
        }
    }

    /**
     * @extends Base<string>
     * @mixin Helper
     */
    final class Child extends Base {}

    $a = (new Child())->get();

    assertType('string', $a);
}

// Test: inheritedStaticMixinBindsTheChildThatMixesInItsParent
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_11 {
    /** @template TModel of Model */
    final class Builder
    {
        /** @return TModel */
        public function first(): Model
        {
            throw new \RuntimeException();
        }
    }

    /** @mixin Builder<static> */
    abstract class Model
    {
        /** @param list<mixed> $args */
        public function __call(string $name, array $args): mixed
        {
            return null;
        }

        /** @param list<mixed> $args */
        public static function __callStatic(string $name, array $args): mixed
        {
            return null;
        }
    }

    /** @mixin Model */
    final class Post extends Model {}

    $a = (new Post())->first();
    $b = Post::first();

    assertType('Post', $a);
    assertType('Post', $b);
}

// Test: ownMixinPseudoMethodWinsOverInheritedOne
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_12 {
    /** @method int foo() */
    final class ParentMixin
    {
        /** @param list<mixed> $args */
        public function __call(string $name, array $args): mixed
        {
            return null;
        }
    }

    /** @method string foo() */
    final class ChildMixin
    {
        /** @param list<mixed> $args */
        public function __call(string $name, array $args): mixed
        {
            return null;
        }
    }

    /** @mixin ParentMixin */
    abstract class ParentHost
    {
        /** @param list<mixed> $args */
        public function __call(string $name, array $args): mixed
        {
            return null;
        }
    }

    /** @mixin ChildMixin */
    final class ChildHost extends ParentHost {}

    $a = (new ChildHost())->foo();

    assertType('string', $a);
}

// Test: firstDeclaredMixinWinsForAProperty
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_13 {
    final class First
    {
        public int $value = 1;
    }

    final class Second
    {
        public string $value = "";
    }

    /**
     * @mixin First
     * @mixin Second
     */
    final class Host
    {
        public function __get(string $name): mixed
        {
            return null;
        }
    }

    $a = (new Host())->value;

    assertType('int', $a);
}

// Test: pseudoMembersOfTheClassWinOverItsMixins
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_14 {
    final class Delegate
    {
        public string $value = "";

        public function foo(): string
        {
            return "";
        }

        public static function bar(): string
        {
            return "";
        }
    }

    /**
     * @method int foo()
     * @method static int bar()
     * @property int $value
     * @mixin Delegate
     */
    final class Host
    {
        /** @param list<mixed> $args */
        public function __call(string $name, array $args): mixed
        {
            return null;
        }

        /** @param list<mixed> $args */
        public static function __callStatic(string $name, array $args): mixed
        {
            return null;
        }

        public function __get(string $name): mixed
        {
            return null;
        }
    }

    $a = (new Host())->foo();
    $b = Host::bar();
    $c = (new Host())->value;

    assertType('int', $a);
    assertType('int', $b);
    assertType('int', $c);
}

// Test: mixinOfTheOwnMixinWinsOverTheParentMixin
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_15 {
    final class Deep
    {
        public function foo(): int
        {
            return 1;
        }
    }

    final class ParentMixin
    {
        public function foo(): string
        {
            return "";
        }
    }

    /** @mixin Deep */
    final class ChildMixin {}

    /** @mixin ParentMixin */
    abstract class Base
    {
        /** @param list<mixed> $args */
        public function __call(string $name, array $args): mixed
        {
            return null;
        }
    }

    /** @mixin ChildMixin */
    final class Child extends Base {}

    $a = (new Child())->foo();

    assertType('int', $a);
}

// Test: mixinOfATraitIsInheritedBeforeTheParentMixin
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_16 {
    final class TraitMixin
    {
        public function foo(): int
        {
            return 1;
        }

        public static function bar(): int
        {
            return 1;
        }
    }

    final class ParentMixin
    {
        public function foo(): string
        {
            return "";
        }
    }

    /** @mixin TraitMixin */
    trait ForwardsCalls {}

    /** @mixin ParentMixin */
    abstract class Base
    {
        /** @param list<mixed> $args */
        public function __call(string $name, array $args): mixed
        {
            return null;
        }

        /** @param list<mixed> $args */
        public static function __callStatic(string $name, array $args): mixed
        {
            return null;
        }
    }

    final class Child extends Base
    {
        use ForwardsCalls;
    }

    $a = (new Child())->foo();
    $b = Child::bar();

    assertType('int', $a);
    assertType('int', $b);
}

// Test: classReachedThroughTwoMixinsIsLookedUpAtItsFirstPlace
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_17 {
    final class Shared
    {
        public function foo(): int
        {
            return 1;
        }
    }

    final class Other
    {
        public function foo(): string
        {
            return "";
        }
    }

    /** @mixin Shared */
    final class Left {}

    /**
     * @mixin Other
     * @mixin Shared
     */
    final class Right {}

    /**
     * @mixin Left
     * @mixin Right
     */
    final class Host
    {
        /** @param list<mixed> $args */
        public function __call(string $name, array $args): mixed
        {
            return null;
        }
    }

    $a = (new Host())->foo();

    assertType('int', $a);
}

// Test: mixinOfAGenericMixinIsFollowed
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_18 {
    /** @template TValue */
    final class Inner
    {
        /** @return TValue */
        public function get(): mixed
        {
            throw new \RuntimeException();
        }
    }

    /**
     * @template T
     * @mixin Inner<T>
     */
    final class Collection
    {
        /** @param list<mixed> $args */
        public function __call(string $name, array $args): mixed
        {
            return null;
        }
    }

    /** @mixin Collection<string> */
    final class Host
    {
        /** @param list<mixed> $args */
        public function __call(string $name, array $args): mixed
        {
            return null;
        }
    }

    $a = (new Host())->get();

    assertType('string', $a);
}

// Test: inheritedTemplatedMixinOfANonGenericChild
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_19 {
    final class Implementation
    {
        public function go(): int
        {
            return 1;
        }
    }

    /**
     * @template T of object
     * @mixin T
     */
    abstract class Proxy
    {
        /** @param list<mixed> $args */
        public function __call(string $name, array $args): mixed
        {
            return null;
        }

        /** @param list<mixed> $args */
        public static function __callStatic(string $name, array $args): mixed
        {
            return null;
        }
    }

    /** @extends Proxy<Implementation> */
    final class ImplementationProxy extends Proxy {}

    $a = (new ImplementationProxy())->go();
    $b = ImplementationProxy::go();

    assertType('int', $a);
    assertType('int', $b);
}

// Test: staticOfAGenericMixinIsTheGenericReceiver
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_20 {
    /** @template TValue */
    final class Holder
    {
        /** @return TValue */
        public function get(): mixed
        {
            throw new \RuntimeException();
        }
    }

    /**
     * @template T
     * @mixin Holder<static>
     */
    final class Host
    {
        /** @param list<mixed> $args */
        public function __call(string $name, array $args): mixed
        {
            return null;
        }
    }

    /** @var Host<string> $host */
    $host = new Host();
    $a = $host->get();

    assertType('Host<string>', $a);
}

// Test: mixinOfASubclassOfTheParentKeepsStaticTheClass
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_21 {
    /** @template TModel */
    final class Builder
    {
        /** @return TModel */
        public function first(): mixed
        {
            throw new \RuntimeException();
        }
    }

    /** @mixin Builder<static> */
    abstract class Model
    {
        /** @param list<mixed> $args */
        public function __call(string $name, array $args): mixed
        {
            return null;
        }
    }

    class Eloquent extends Model {}

    /** @mixin Eloquent */
    final class User extends Model {}

    $a = (new User())->first();

    assertType('User', $a);
}

// Test: pseudoMethodOfAnInterfaceWinsOverTheMixins
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_22 {
    final class Delegate
    {
        public function foo(): string
        {
            return "";
        }
    }

    /** @method int foo() */
    interface HasFoo {}

    /** @mixin Delegate */
    final class Host implements HasFoo
    {
        /** @param list<mixed> $args */
        public function __call(string $name, array $args): mixed
        {
            return null;
        }
    }

    $a = (new Host())->foo();

    assertType('int', $a);
}

// Test: firstMixinWinsForPseudoAndRealMethods
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_23 {
    /** @method int foo() */
    final class A
    {
        public function bar(): int
        {
            return 1;
        }
    }

    /** @method string foo() */
    final class B
    {
        public function bar(): string
        {
            return "";
        }
    }

    /**
     * @mixin A
     * @mixin B
     */
    final class Host
    {
        /** @param list<mixed> $args */
        public function __call(string $name, array $args): mixed
        {
            return null;
        }
    }

    $foo = (new Host())->foo();
    $bar = (new Host())->bar();

    assertType('int', $foo);
    assertType('int', $bar);
}

// Test: propertyOfAMixinWithStaticIsBoundToTheClass
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_24 {
    /** @template T */
    final class Repository
    {
        /** @var T|null */
        public mixed $current = null;
    }

    /** @mixin Repository<static> */
    final class Host
    {
        public function __get(string $name): mixed
        {
            return null;
        }
    }

    $a = (new Host())->current;

    assertType('Host|null', $a);
}

// Test: classTemplateOfAPseudoMethodOfAGenericMixin
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_25 {
    /**
     * @template T
     * @method T get()
     */
    final class Box
    {
        /** @param list<mixed> $args */
        public function __call(string $name, array $args): mixed
        {
            return null;
        }
    }

    /** @mixin Box<int> */
    final class Holder
    {
        /** @param list<mixed> $args */
        public function __call(string $name, array $args): mixed
        {
            return null;
        }
    }

    $a = (new Holder())->get();

    assertType('int', $a);
}

// Test: staticPseudoMethodOfAnInterfaceWinsOverTheMixins
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_26 {
    final class Delegate
    {
        public static function foo(): string
        {
            return "";
        }
    }

    /** @method static int foo() */
    interface HasFoo {}

    /** @mixin Delegate */
    final class Host implements HasFoo
    {
        /** @param list<mixed> $args */
        public static function __callStatic(string $name, array $args): mixed
        {
            return null;
        }
    }

    $a = Host::foo();

    assertType('int', $a);
}

// Test: nearestMixinWinsForAStaticMethodOfNestedMixins
namespace PsalmTest_mixin_annotation_27 {
    final class Deep
    {
        public static function foo(): int
        {
            return 1;
        }
    }

    /**
     * @mixin Deep
     */
    final class Near
    {
        public static function foo(): string
        {
            return "";
        }
    }

    /**
     * @mixin Near
     */
    final class Host {}

    $a = Host::foo();

    assertType('string', $a);
}

// Test: staticMethodOnlyOfTheDeeperOfNestedMixins
namespace PsalmTest_mixin_annotation_28 {
    final class Deep
    {
        public static function deepOnly(): int
        {
            return 1;
        }
    }

    /**
     * @mixin Deep
     */
    final class Near {}

    /**
     * @mixin Near
     */
    final class Host {}

    $a = Host::deepOnly();

    assertType('int', $a);
}

// Test: nearestMixinWinsForAMethodOfNestedMixins
namespace PsalmTest_mixin_annotation_29 {
    final class Deep
    {
        public function foo(): int
        {
            return 1;
        }
    }

    /**
     * @mixin Deep
     */
    final class Near
    {
        public function foo(): string
        {
            return "";
        }
    }

    /**
     * @mixin Near
     */
    final class Host {}

    $a = (new Host())->foo();

    assertType('string', $a);
}

// Test: staticMethodsOfSeveralMixins
namespace PsalmTest_mixin_annotation_30 {
    interface Mixin
    {
        public static function mix(): string;
    }

    interface OtherMixin
    {
        public static function otherMix(): int;
    }

    /**
     * @mixin Mixin
     * @mixin OtherMixin
     */
    class Bar {}

    $a = Bar::mix();
    $b = Bar::otherMix();

    assertType('string', $a);
    assertType('int', $b);
}

// Test: severalMixinsDeclaringTheSameMethodBindStaticToTheHost
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_31 {
    /** @template T */
    final class Repository {
        /** @return T|null */
        public function first(): mixed { return null; }
    }

    final class Labels {
        public function first(): string { return ""; }
    }

    /**
     * @mixin Labels
     * @mixin Repository<static>
     */
    final class Post {
        public function __call(string $name, array $args): mixed { return null; }
    }

    /**
     * @mixin Repository<static>
     * @mixin Labels
     */
    final class Tag {
        public function __call(string $name, array $args): mixed { return null; }
    }

    /** @mixin Repository<static> */
    final class Comment {
        public function __call(string $name, array $args): mixed { return null; }
    }

    $p = (new Post)->first();
    $t = (new Tag)->first();
    $c = (new Comment)->first();

    assertType('string', $p);
    assertType('Tag|null', $t);
    assertType('Comment|null', $c);
}

// Test: severalMixinsDeclaringTheSameMethodBindStaticToTheHostForAStaticCall
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_32 {
    /** @template T */
    final class Repository {
        /** @return T|null */
        public function first(): mixed { return null; }
    }

    final class Labels {
        public function first(): string { return ""; }
    }

    /**
     * @mixin Repository<static>
     * @mixin Labels
     */
    final class Post {
        public function __call(string $name, array $args): mixed { return null; }
        public static function __callStatic(string $name, array $args): mixed { return null; }
    }

    $post = Post::first();

    assertType('Post|null', $post);
}

// Test: mixinCallDoesNotRebindTheTemplatedMixinOfTheMixinTarget
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_33 {
    /** @template T */
    final class Repository {
        /** @return T|null */
        public function first(): mixed { return null; }
    }

    final class Labels {
        public function first(): string { return ""; }
    }

    /** @mixin Target */
    final class Host {
        public function __call(string $name, array $args): mixed { return null; }
    }

    /**
     * @template T
     * @mixin Repository<T>
     */
    final class Target {
        public function foo(): void {}
        public function __call(string $name, array $args): mixed { return null; }
    }

    (new Host)->foo();

    /** @var Target<string> $target */
    $target = new Target;
    $r = $target->first();

    assertType('null|string', $r);
}

// Test: inheritedShadowedMixinBindsStaticToTheChildHost
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_34 {
    /** @template T */
    final class Repository {
        /** @return T|null */
        public function first(): mixed { return null; }
    }

    final class Labels {
        public function first(): string { return ""; }
    }

    /**
     * @mixin Repository<static>
     * @mixin Labels
     */
    abstract class Model {
        public function __call(string $name, array $args): mixed { return null; }
        public static function __callStatic(string $name, array $args): mixed { return null; }
    }

    final class Child extends Model {}

    $instance = (new Child)->first();
    $static = Child::first();

    assertType('Child|null', $instance);
    assertType('Child|null', $static);
}

// Test: shadowedMixinCalledThroughThisBindsStaticToTheHost
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_35 {
    /** @template T */
    final class Repository {
        /** @return T|null */
        public function first(): mixed { return null; }
    }

    final class Labels {
        public function first(): string { return ""; }
    }

    /**
     * @mixin Repository<static>
     * @mixin Labels
     */
    final class Post {
        public function __call(string $name, array $args): mixed { return null; }

        public function run(): void {
            $r = $this->first();
            assertType('Post|null', $r);
        }
    }

}

// Test: shadowedMixinOfATemplatedHostBindsTheTemplate
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_36 {
    /** @template T */
    final class Repository {
        /** @return T|null */
        public function first(): mixed { return null; }
    }

    final class Labels {
        public function first(): string { return ""; }
    }

    /**
     * @template T
     * @mixin Repository<T>
     * @mixin Labels
     */
    final class Box {
        public function __call(string $name, array $args): mixed { return null; }
    }

    /** @var Box<int> $box */
    $box = new Box;
    $r = $box->first();

    assertType('int|null', $r);
}

// Test: firstOfSeveralTemplatedMixinsDeclaringTheMethodWins
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_37 {
    final class A {
        public function foo(): int { return 1; }
    }

    final class B {
        public function foo(): string { return ""; }
    }

    /**
     * @template TA of object
     * @template TB of object
     * @mixin TA
     * @mixin TB
     */
    final class Host {
        public function __call(string $name, array $args): mixed { return null; }
    }

    /** @var Host<A, B> $host */
    $host = new Host;
    $r = $host->foo();

    assertType('int', $r);
}

// Test: firstOfSeveralTemplatedMixinsDeclaringTheMethodAsPseudoMethodWins
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_38 {
    /** @method int foo() */
    final class PA {}

    /** @method string foo() */
    final class PB {}

    final class RA {
        public function foo(): int { return 1; }
    }

    /**
     * @template TA of object
     * @template TB of object
     * @mixin TA
     * @mixin TB
     */
    final class H {
        public function __call(string $name, array $args): mixed { return null; }
    }

    /** @var H<PA, PB> $h */
    $h = new H;
    $r = $h->foo();

    /** @var H<RA, PB> $h2 */
    $h2 = new H;
    $r2 = $h2->foo();

    assertType('int', $r);
    assertType('int', $r2);
}

// Test: nestedMixinResolvesReturnType
namespace T {
    class Base {
        public function value(): int { return 1; }
    }

    /** @mixin \T\Base */
    class Middle {}

    /** @mixin \T\Middle */
    class Top {}

    $top = new Top();
    $result = $top->value();

    assertType('int', $result);
}

// Test: nestedMixinDirectShadowsTransitive
namespace T {
    class Deep {
        public function foo(): int { return 1; }
    }

    /** @mixin \T\Deep */
    class Near {
        public function foo(): string { return ""; }
    }

    /** @mixin \T\Near */
    class Host {}

    $host = new Host();
    $result = $host->foo();

    assertType('string', $result);
}

// Test: nestedMixinStaticCall
namespace T {
    class StaticBase {
        public static function make(): int { return 1; }
    }

    /** @mixin \T\StaticBase */
    class StaticMiddle {}

    /** @mixin \T\StaticMiddle */
    class StaticTop {}

    $result = StaticTop::make();

    assertType('int', $result);
}

// Test: nestedMixinPropertyFetch
namespace T {
    class PropBase {
        public int $count = 0;
    }

    /** @mixin \T\PropBase */
    class PropMiddle {}

    /** @mixin \T\PropMiddle */
    class PropTop {}

    $top = new PropTop();
    $result = $top->count;

    assertType('int', $result);
}

// Test: templatedMixinPropertyFetchViaThisInSubclass
namespace T {
    /** @property string $headline */
    class Post {
        public function __get(string $name): string { return ""; }
    }

    /**
     * @template T of object
     * @mixin T
     */
    abstract class Wrapper {
        public function __get(string $name): int { return 0; }
    }

    /** @extends Wrapper<Post> */
    final class PostWrapper extends Wrapper {
        public function title(): string {
            $result = $this->headline;
            assertType('string', $result);
            return $result;
        }
    }

}

// Test: templatedMixinPropertyFetchViaGenericReceiver
namespace T {
    /** @property string $headline */
    class Post {
        public function __get(string $name): string { return ""; }
    }

    /**
     * @template T of object
     * @mixin T
     */
    abstract class Wrapper {
        public function __get(string $name): int { return 0; }
    }

    /** @param Wrapper<Post> $w */
    function test(Wrapper $w): string {
        $result = $w->headline;
        assertType('string', $result);
        return $result;
    }

}

// Test: templatedMixinPropertyFetchViaSubclassReceiver
namespace T {
    /** @property string $headline */
    class Post {
        public function __get(string $name): string { return ""; }
    }

    /**
     * @template T of object
     * @mixin T
     */
    abstract class Wrapper {
        public function __get(string $name): int { return 0; }
    }

    /** @extends Wrapper<Post> */
    final class PostWrapper extends Wrapper {}

    function test(PostWrapper $w): string {
        $result = $w->headline;
        assertType('string', $result);
        return $result;
    }

}

// Test: ownMixinOfTheChildWinsOverTheTemplatedMixinOfTheParentForAProperty
namespace T {
    class ParentTarget {
        public int $views = 0;
    }

    class LocalTarget {
        public string $views = "";
    }

    /**
     * @template T of object
     * @mixin T
     */
    class Host {}

    /**
     * @extends Host<ParentTarget>
     * @mixin LocalTarget
     */
    class Child extends Host {}

    $child = new Child();
    $result = $child->views;

    assertType('string', $result);
}

// Test: templatedMixinPropertyFetchRealProperty
namespace T {
    class Post {
        public int $views = 0;
    }

    /**
     * @template T of object
     * @mixin T
     */
    abstract class Wrapper {}

    /** @extends Wrapper<Post> */
    final class PostWrapper extends Wrapper {}

    $w = new PostWrapper();
    $result = $w->views;

    assertType('int', $result);
}

// Test: nestedMixinDiamondResolvesSharedTarget
namespace T {
    class Shared {
        public function shared(): int { return 1; }
    }

    /** @mixin \T\Shared */
    class LeftArm {}

    /** @mixin \T\Shared */
    class RightArm {}

    /**
     * @mixin \T\LeftArm
     * @mixin \T\RightArm
     */
    class Diamond {}

    $d = new Diamond();
    $result = $d->shared();

    assertType('int', $result);
}

// Test: nestedMixinTargetInheritsMixinFromParent
namespace T {
    class GrandChildMethods {
        public function deep(): int { return 1; }
    }

    /** @mixin \T\GrandChildMethods */
    class MixinParent {}

    class MixinChild extends MixinParent {}

    /** @mixin \T\MixinChild */
    class HostDeclaredFirst {}

    $host = new HostDeclaredFirst();
    $result = $host->deep();

    assertType('int', $result);
}

// Test: nestedMixinOfTheFirstSiblingWins
namespace T {
    class SibTargetA { public function val(): int { return 1; } }
    class SibTargetB { public function val(): string { return ""; } }

    /** @mixin \T\SibTargetA */
    class SibLeft {}

    /** @mixin \T\SibTargetB */
    class SibRight {}

    /**
     * @mixin \T\SibLeft
     * @mixin \T\SibRight
     */
    class SibHost {}

    $host = new SibHost();
    $result = $host->val();

    assertType('int', $result);
}

// Test: nestedMixinPseudoMethodViaMagicCall
namespace T {
    /** @method string pseudo() */
    class PseudoBase {
        public function __call(string $n, array $a) {}
    }

    /** @mixin \T\PseudoBase */
    class PseudoMiddle {}

    /** @mixin \T\PseudoMiddle */
    class PseudoTop {
        public function __call(string $n, array $a) {}
    }

    $result = (new PseudoTop())->pseudo();

    assertType('string', $result);
}

// Test: selfAndStaticInTheMixinOfATraitMeanTheClassUsingIt
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_39 {
    /** @template T */
    final class Builder
    {
        /** @return T */
        public function first(): mixed
        {
            throw new \Exception();
        }
    }

    abstract class Model {}

    /** @template T of Model */
    final class ModelBuilder
    {
        /** @return T */
        public function firstModel(): mixed
        {
            throw new \Exception();
        }
    }

    /** @mixin Builder<self> */
    trait HasSelfBuilder {}

    /** @mixin ModelBuilder<static> */
    trait HasModelBuilder {}

    final class Document
    {
        use HasSelfBuilder;
    }

    final class Customer extends Model
    {
        use HasModelBuilder;
    }

    $a = (new Document())->first();
    $b = (new Customer())->firstModel();

    assertType('Document', $a);
    assertType('Customer', $b);
}

// Test: magicMemberOfTheFirstMixinWinsWhenTheClassHasMagicMethods
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_40 {
    /**
     * @method string foo()
     * @property string $bar
     */
    final class Magic
    {
        /** @param list<mixed> $args */
        public function __call(string $name, array $args): mixed
        {
            return null;
        }

        public function __get(string $name): mixed
        {
            return null;
        }
    }

    final class Real
    {
        public int $bar = 1;

        public function foo(): int
        {
            return 1;
        }
    }

    /**
     * @mixin Magic
     * @mixin Real
     */
    final class Host
    {
        /** @param list<mixed> $args */
        public function __call(string $name, array $args): mixed
        {
            return null;
        }

        public function __get(string $name): mixed
        {
            return null;
        }
    }

    $a = (new Host())->foo();
    $b = (new Host())->bar;

    assertType('string', $a);
    assertType('string', $b);
}

// Test: mixinNamingAClassAlias
namespace PsalmTest_mixin_annotation_41 {
    final class Real
    {
        public function real(): int
        {
            return 1;
        }
    }

    final class Other
    {
        public function other(): string
        {
            return "";
        }
    }

    class_alias(Real::class, "Aliased");

    /** @mixin Other */
    abstract class ParentHost {}

    /** @mixin Aliased */
    final class Host extends ParentHost {}

    $a = (new Host())->real();
    $b = (new Host())->other();

    assertType('int', $a); // SKIP: PHPantom gives no type
    assertType('string', $b);
}

// Test: mixinDeclaredFirstWinsBetweenANamedAndATemplatedMixin
namespace PsalmTest_mixin_annotation_42 {
    final class Target
    {
        public int $p = 1;

        public function m(): int
        {
            return 1;
        }
    }

    final class Named
    {
        public string $p = "";

        public function m(): string
        {
            return "";
        }
    }

    /**
     * @template T
     * @mixin Named
     * @mixin T
     */
    final class NamedFirst {}

    /**
     * @template T
     * @mixin T
     * @mixin Named
     */
    final class TemplatedFirst {}

    /** @return NamedFirst<Target> */
    function namedFirst(): NamedFirst
    {
        throw new \Exception();
    }

    /** @return TemplatedFirst<Target> */
    function templatedFirst(): TemplatedFirst
    {
        throw new \Exception();
    }

    $a = namedFirst()->m();
    $b = namedFirst()->p;
    $c = templatedFirst()->m();
    $d = templatedFirst()->p;

    assertType('string', $a);
    assertType('string', $b);
    assertType('int', $c); // SKIP: PHPantom gives `string`
    assertType('int', $d); // SKIP: PHPantom gives `string`
}

// Test: inheritedPseudoMethodWinsOverTheOwnMixinOfTheClass
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_43 {
    final class QueryBuilder
    {
        public function find(): self
        {
            return $this;
        }
    }

    /** @method string find() */
    abstract class Model
    {
        /** @param list<mixed> $args */
        public function __call(string $name, array $args): mixed
        {
            return null;
        }
    }

    /** @mixin QueryBuilder */
    final class Post extends Model {}

    /** @method int find() */
    interface HasFind {}

    /** @mixin QueryBuilder */
    final class Comment implements HasFind
    {
        /** @param list<mixed> $args */
        public function __call(string $name, array $args): mixed
        {
            return null;
        }
    }

    $a = (new Post())->find();
    $b = (new Comment())->find();

    assertType('string', $a);
    assertType('int', $b);
}

// Test: propertiesOfTheGenericMixinOfAnInterface
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_44 {
    /**
     * @template TValue
     * @property-read Expectation<TValue> $not
     */
    final class Expectation
    {
        /** @var TValue */
        public mixed $value;

        /** @param TValue $value */
        public function __construct(mixed $value)
        {
            $this->value = $value;
        }

        public function __get(string $name): mixed
        {
            return $this;
        }
    }

    /** @mixin Expectation<string> */
    interface StringExpectation {}

    function f(StringExpectation $e): void
    {
        $not = $e->not;
        $value = $e->value;
        assertType('Expectation<string>', $not);
        assertType('string', $value);
    }

}

// Test: pseudoMethodOfTheMixinOfAnInterface
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_45 {
    /** @method int bar() */
    class WithBar
    {
        /** @param list<mixed> $args */
        public function __call(string $name, array $args): mixed
        {
            return null;
        }
    }

    /** @mixin WithBar */
    interface HasBar {}

    function f(HasBar $object): int
    {
        $result = $object->bar();
        assertType('int', $result);
        return $result;
    }

}

// Test: protectedMethodOfTheClassStaysCalledFromInsideTheClassWithItsMixin
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_46 {
    /** @method Registrar prefix(string $prefix) */
    class Registrar
    {
        public function __call(string $method, array $parameters): mixed
        {
            return $this;
        }
    }

    /** @mixin Registrar */
    class Router
    {
        public function __call(string $method, array $parameters): mixed
        {
            return (new Registrar())->$method(...$parameters);
        }

        protected function prefix(string $uri): string
        {
            return $uri;
        }

        public function group(): string
        {
            $prefix = $this->prefix("api");
            assertType('string', $prefix);

            return $prefix;
        }
    }

}

// Test: staticCallOnAClassStringKeepsTheTemplateParamsOfTheClassForItsGenericMixin
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_47 {
    /** @template M */
    final class Builder
    {
        /** @return M */
        public function read(): mixed
        {
            throw new \Exception();
        }
    }

    /**
     * @template X
     * @template Y
     * @mixin Builder<X>
     */
    final class Host
    {
        /** @param list<mixed> $args */
        public static function __callStatic(string $name, array $args): mixed
        {
            return null;
        }
    }

    /** @var class-string<Host<int, string>> $class */
    $class = Host::class;
    $result = $class::read();

    assertType('int', $result);
}

// Test: staticCallOnAClassStringBindsTheTemplatedMixinOfTheClass
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_48 {
    final class Builder
    {
        public function read(): int
        {
            return 1;
        }

        public static function make(): float
        {
            return 1.0;
        }
    }

    /**
     * @template T
     * @mixin T
     */
    final class Host
    {
        /** @param list<mixed> $args */
        public static function __callStatic(string $name, array $args): mixed
        {
            return null;
        }
    }

    /** @var class-string<Host<Builder>> $class */
    $class = Host::class;
    $read = $class::read();
    $make = $class::make();

    assertType('int', $read);
    assertType('float', $make);
}

// Test: staticCallOnAClassStringWithoutTemplateParamsReachesTheMixinOfTheClass
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_49 {
    final class Builder
    {
        public function read(): int
        {
            return 1;
        }
    }

    /**
     * @template T of Builder
     * @mixin T
     */
    final class TemplatedHost
    {
        /** @param list<mixed> $args */
        public static function __callStatic(string $name, array $args): mixed
        {
            return null;
        }
    }

    /** @mixin Builder */
    final class Host
    {
        /** @param list<mixed> $args */
        public static function __callStatic(string $name, array $args): mixed
        {
            return null;
        }
    }

    /** @var class-string<TemplatedHost> $templated_class */
    $templated_class = TemplatedHost::class;
    $templated_read = $templated_class::read();
    /** @var class-string<Host> $class */
    $class = Host::class;
    $read = $class::read();

    assertType('int', $templated_read);
    assertType('int', $read);
}

// Test: staticCallOnAClassStringWithTemplateParamsOutsideTheMixinBoundReachesTheBound
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_50 {
    interface Tagged {}

    class Reader
    {
        public function read(): int
        {
            return 1;
        }
    }

    final class A extends Reader implements Tagged {}

    final class B extends Reader implements Tagged {}

    /**
     * @template T of Reader
     * @mixin T
     */
    final class Host
    {
        /** @param list<mixed> $args */
        public static function __callStatic(string $name, array $args): mixed
        {
            return null;
        }
    }

    /** @var class-string<Host<A|B>> $union */
    $union = Host::class;
    $from_union = $union::read();

    /** @var class-string<Host<Tagged&Reader>> $intersection */
    $intersection = Host::class;
    $from_intersection = $intersection::read();

    /**
     * @template U of Reader
     * @param class-string<Host<U>> $class
     */
    function read(string $class): int
    {
        return $class::read();
    }

    assertType('int', $from_union);
    assertType('int', $from_intersection);
}

// Test: staticCallOnAClassStringWithAUnionTemplateParamKeepsTheOrderOfTheMixins
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_51 {
    class Reader
    {
        public function read(int $id): int
        {
            return $id;
        }
    }

    final class A extends Reader {}

    final class B extends Reader {}

    final class Other
    {
        public function read(string $id): string
        {
            return $id;
        }
    }

    /**
     * @template T of Reader
     * @mixin T
     * @mixin Other
     */
    final class Host
    {
        /** @param list<mixed> $args */
        public static function __callStatic(string $name, array $args): mixed
        {
            return (new A())->read(42);
        }
    }

    /** @var class-string<Host<A|B>> $class */
    $class = Host::class;
    $result = $class::read(42);

    assertType('int', $result);
}

// Test: staticCallThroughAGenericMixinReachesTheMethodTheStaticLookupFound
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_52 {
    class Base {}

    /** @method string read() */
    final class Extra extends Base {}

    /** @template T */
    final class Box
    {
        /** @param T $value */
        public function __construct(private mixed $value) {}

        /** @return T */
        public function read(): mixed
        {
            return $this->value;
        }
    }

    /**
     * @template T of Base
     * @mixin T
     * @mixin Box<int>
     */
    final class Host
    {
        /** @param list<mixed> $args */
        public static function __callStatic(string $name, array $args): int
        {
            return (new Box(42))->read();
        }

        /** @param list<mixed> $args */
        public function __call(string $name, array $args): string
        {
            return "instance";
        }
    }

    /** @var class-string<Host<Extra>> $class */
    $class = Host::class;
    $result = $class::read();

    assertType('int', $result);
}

// Test: staticCallOnAClassStringWithAUnionTemplateParamReachesANestedTemplatedMixinThroughItsBound
// Requires PHP 8.0
namespace PsalmTest_mixin_annotation_53 {
    class Reader
    {
        public function read(): int
        {
            return 1;
        }
    }

    final class A extends Reader {}

    final class B extends Reader {}

    /**
     * @template-covariant U of Reader
     * @mixin U
     */
    final class Wrapper {}

    trait ForwardRead
    {
        /** @param list<mixed> $args */
        public static function __callStatic(string $name, array $args): int
        {
            return (new Reader())->read();
        }
    }

    /**
     * @template T of Reader
     * @mixin Wrapper<T>
     */
    final class GenericHost
    {
        use ForwardRead;
    }

    /**
     * @template T of Wrapper<Reader>
     * @mixin T
     */
    final class TemplateHost
    {
        use ForwardRead;
    }

    /** @var class-string<GenericHost<A|B>> $generic */
    $generic = GenericHost::class;
    $through_wrapper = $generic::read();

    /** @var class-string<TemplateHost<Wrapper<A|B>>> $template */
    $template = TemplateHost::class;
    $through_template = $template::read();

    assertType('int', $through_wrapper);
    assertType('int', $through_template);
}
