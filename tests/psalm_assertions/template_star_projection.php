<?php
// Source: Psalm Template/StarProjectionTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: starProjectionInAUnionParamLetsTheOtherArmBindTheTemplate
// Requires PHP 8.0
namespace PsalmTest_template_star_projection_1 {
    /** @template TValue */
    final class Box {}

    /**
     * @template TFirst
     * @template TSecond
     */
    final class Pair {}

    final class Factory {
        /**
         * @template T
         * @param Box<T>|Pair<T, *> $subject
         * @return Box<T>
         */
        public static function make(Box|Pair $subject): Box {
            throw new \Exception();
        }
    }

    /** @var Box<int> $box */
    $box = new Box();
    $result = Factory::make($box);

    assertType('Box<int>', $result);
}

// Test: starProjectionLetsTheOtherArgumentsBindTemplates
// Requires PHP 8.0
namespace PsalmTest_template_star_projection_2 {
    abstract class Model {}
    final class User extends Model {}
    final class Post extends Model {}

    /**
     * @template TFirst
     * @template TSecond of object
     */
    final class Pair {}

    /** @template T */
    final class Box {}

    /** @template TModel of Model */
    final class Builder {}

    /**
     * @template TRelated of Model
     * @template TParent of Model
     * @template TResult
     */
    class Relation {}

    /**
     * @template TRelated of Model
     * @template TParent of Model
     * @extends Relation<TRelated, TParent, list<TRelated>>
     */
    final class HasMany extends Relation {}

    /** @template TModel of Model */
    class QueryBuilder {
        /**
         * @template T of Model
         * @param Builder<T>|Relation<T, *, *>|class-string<T> $subject
         * @return static<T>
         */
        public static function for($subject): static {
            throw new \Exception();
        }
    }

    /**
     * @template T
     * @param Pair<T, *> $p
     * @return T
     */
    function first(Pair $p) {
        throw new \Exception();
    }

    /**
     * @template T
     * @param Box<T>|Pair<T, *> $x
     * @return T
     */
    function either(object $x) {
        throw new \Exception();
    }

    /** @var Pair<int, \stdClass> $pair */
    $pair = new Pair();
    /** @var Box<string> $box */
    $box = new Box();
    /** @var Builder<User> $builder */
    $builder = new Builder();
    /** @var HasMany<Post, User> $has_many */
    $has_many = new HasMany();
    /** @var Relation<User, *, *> $starred_relation */
    $starred_relation = new HasMany();

    $first = first($pair);
    $from_pair = either($pair);
    $from_box = either($box);
    $for_builder = QueryBuilder::for($builder);
    $for_relation = QueryBuilder::for($has_many);
    $for_starred_relation = QueryBuilder::for($starred_relation);
    $for_class = QueryBuilder::for(User::class);

    assertType('int', $first);
    assertType('int', $from_pair);
    assertType('string', $from_box);
    assertType('QueryBuilder<User>', $for_builder);
    assertType('QueryBuilder<Post>', $for_relation);
    assertType('QueryBuilder<User>', $for_starred_relation);
    assertType('QueryBuilder<User>', $for_class); // SKIP: PHPantom gives `QueryBuilder<Model>`
}

// Test: starProjectionTemplatedMixinIsItsBound
// Requires PHP 8.0
namespace PsalmTest_template_star_projection_3 {
    abstract class Model {
        public function save(): bool {
            return true;
        }
    }

    /**
     * @template TModel of Model
     * @mixin TModel
     */
    final class Proxy {}

    /** @return Proxy<*> */
    function proxy(): Proxy {
        throw new \Exception();
    }

    $saved = proxy()->save();

    assertType('bool', $saved);
}

// Test: starProjectionIsNoValueOfAnIteration
// Requires PHP 8.0
namespace PsalmTest_template_star_projection_4 {
    /** @return \IteratorAggregate<int, *> */
    function aggregate(): \IteratorAggregate {
        throw new \Exception();
    }

    /** @return \Traversable<*, *> */
    function traversable(): \Traversable {
        throw new \Exception();
    }

    /** @return \Generator<*, *, *, *> */
    function generator(): \Generator {
        throw new \Exception();
    }

    /**
     * @param \Generator<int, int, mixed, *> $inner
     * @return \Generator<int, int, mixed, int>
     */
    function delegate(\Generator $inner): \Generator {
        $result = yield from $inner;

        return is_int($result) ? $result : 0;
    }

    /** @return \Generator<int, int, *, int> */
    function receive(): \Generator {
        $sent = yield 1;

        return is_int($sent) ? $sent : 0;
    }

    $spread = [...aggregate()];
    $iterable = rand(0, 1) ? traversable() : [];
    $traversable_key = null;
    $traversable_value = null;
    foreach (traversable() as $key => $value) {
        $traversable_key = $key;
        $traversable_value = $value;
    }
    foreach (generator() as $_) {}

    assertType('list<mixed>', $spread);
    assertType('iterable<mixed, mixed>', $iterable); // SKIP: PHPantom gives `Traversable<mixed, mixed>|array{}`
    assertType('mixed', $traversable_key);
    assertType('mixed', $traversable_value);
}

// Test: starProjectionBindsAFunctionTemplateAsTheBound
// Requires PHP 8.0
namespace PsalmTest_template_star_projection_5 {
    /** @template T */
    final class Box {}

    /** @template-covariant T of \Countable */
    interface Reader {
        /** @return T */
        public function read(): \Countable;
    }

    /**
     * @template T of \Countable
     * @param list<Reader<T>> $readers
     * @return T
     */
    function readAll(array $readers): \Countable {
        throw new \Exception();
    }

    /**
     * @template T
     * @param T $value
     * @param \Closure(Box<T>): void $callback
     * @return T
     */
    function tap(mixed $value, \Closure $callback): mixed {
        return $value;
    }

    /**
     * @param Reader<*> $any
     * @param Reader<\ArrayObject<int, int>> $array_object
     * @param \Closure(Box<*>): void $any_box
     */
    function f(Reader $any, Reader $array_object, \Closure $any_box): void {
        $read = readAll([$array_object, $any]);
        assertType('ArrayObject<int, int>|Countable', $read); // SKIP: PHPantom gives `ArrayObject<int, int>|mixed`
        $tapped = tap(1, $any_box);
        assertType('1', $tapped);
    }

}

// Test: starProjectionNarrowedToAChildKnowsTheChildsBound
// Requires PHP 8.0
namespace PsalmTest_template_star_projection_6 {
    /** @template T of object */
    class Box {
        /** @return T */
        public function get(): object {
            throw new \Exception();
        }
    }

    /**
     * @template T of \DateTime
     * @extends Box<T>
     */
    final class DateBox extends Box {}

    /** @return Box<*> */
    function source(): Box {
        throw new \Exception();
    }

    $box = source();
    $value = $box instanceof DateBox ? $box->get() : null;

    assertType('DateTime|null', $value);
}

// Test: starProjectionReadThroughATemplatedMixinKeepsTheStar
// Requires PHP 8.0
namespace PsalmTest_template_star_projection_7 {
    abstract class Model {}

    /** @template T of object */
    final class Box {}

    /** @template TModel of Model */
    final class Builder {
        /** @return TModel */
        public function first(): Model {
            throw new \Exception();
        }

        /** @return Builder<TModel> */
        public function self(): Builder {
            return $this;
        }

        /** @return Box<TModel> */
        public function boxed(): Box {
            throw new \Exception();
        }
    }

    /**
     * @template TModel of Model
     * @mixin Builder<TModel>
     */
    final class Relation {}

    /** @var Relation<*> $relation */
    $relation = new Relation();
    $first = $relation->first();
    $self = $relation->self();
    $boxed = $relation->boxed();

    assertType('Model', $first);
    assertType('Builder<*>', $self); // SKIP: PHPantom gives `Builder<mixed>`
    assertType('Box<covariant Model>', $boxed); // SKIP: PHPantom gives `Box<mixed>`
}

// Test: starProjectionReadThroughACovariantMixinReadsTheBoundOfTheReceiver
// Requires PHP 8.0
namespace PsalmTest_template_star_projection_8 {
    class Model {}
    final class Post extends Model {}

    /** @template-covariant T of Model */
    final class Box {
        /** @return T */
        public function first(): Model {
            throw new \Exception();
        }

        /** @return Box<T> */
        public function self(): Box {
            return $this;
        }
    }

    /**
     * @template T of Post
     * @template D
     * @mixin Box<T>
     */
    final class Many {}

    /** @var Many<*, int> $many */
    $many = new Many();
    $first = $many->first();
    $self = $many->self();

    assertType('Post', $first);
    assertType('Box<Post>', $self); // SKIP: PHPantom gives `Box<mixed>`
}

// Test: starProjectionInheritedThroughAWrappedImplementsKeepsTheStar
// Requires PHP 8.0
namespace PsalmTest_template_star_projection_9 {
    /** @template T of object */
    interface Getter {
        /** @return T */
        public function get(): object;
    }

    /**
     * @template T of object
     * @implements Getter<Box<T>>
     */
    final class Box implements Getter {
        public function get(): object {
            return $this;
        }
    }

    /**
     * @param Box<*> $any
     * @param Box<\stdClass> $concrete
     */
    function f(Box $any, Box $concrete): void {
        $inherited = $any->get();
        assertType('Box<*>', $inherited); // SKIP: PHPantom gives `Box<mixed>`
        $known = $concrete->get();
        assertType('Box<stdClass>', $known);
    }

}

// Test: starProjectionNarrowedToAGrandchildKeepsTheStarAndAppliesTheChildsBound
// Requires PHP 8.0
namespace PsalmTest_template_star_projection_10 {
    /** @template T of object */
    class Box {}

    /**
     * @template U of object
     * @extends Box<U>
     */
    class Middle extends Box {}

    /**
     * @template V of \DateTimeInterface
     * @extends Middle<V>
     */
    final class Child extends Middle {
        /** @return V */
        public function get() {
            throw new \Exception();
        }
    }

    /** @param Box<*> $box */
    function f(Box $box): void {
        if ($box instanceof Child) {
            assertType('Child<*>', $box); // SKIP: PHPantom gives `Child`
            $date = $box->get();
            assertType('DateTimeInterface', $date);
        }
    }

}
