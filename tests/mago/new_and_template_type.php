<?php
// Ported from Mago (MIT OR Apache-2.0)
// crates/analyzer/tests/cases/new_and_template_type_utilities.php. Each
// argument Mago checks against a parameter type became an assertType().
// See README.md.

namespace MagoNewUtility {
    use function PHPStan\Testing\assertType;

    class Foo {}
    class Bar {}
    class Baz {}

    /** @return new<Foo::class> */
    function make_from_class_const(): Foo
    {
        return new Foo();
    }

    /** @return new<class-string<Bar>> */
    function make_from_bounded_class_string(): Bar
    {
        return new Bar();
    }

    /** @return new<class-string> */
    function make_from_unbounded_class_string(): object
    {
        return new Baz();
    }

    function assertions(): void
    {
        assertType('MagoNewUtility\Foo', make_from_class_const()); // SKIP T58: `new<T>` is not supported
        assertType('MagoNewUtility\Bar', make_from_bounded_class_string()); // SKIP T58: `new<T>` is not supported
        assertType('object', make_from_unbounded_class_string()); // SKIP T58: `new<T>` is not supported
    }
}

namespace MagoTemplateTypeSingle {
    use function PHPStan\Testing\assertType;

    class Item {}
    class SubItem {}

    /**
     * @template T
     */
    class Container
    {
        /** @var T */
        public mixed $value;

        /** @param T $value */
        public function __construct(mixed $value)
        {
            $this->value = $value;
        }
    }

    /**
     * @param Container<Item> $c
     *
     * @return template-type<Container<Item>, Container::class, 'T'>
     */
    function extract_item(Container $c): object
    {
        return $c->value;
    }

    /**
     * @param Container<SubItem> $c
     *
     * @return template-type<Container<SubItem>, Container::class, 'T'>
     */
    function extract_subitem(Container $c): object
    {
        return $c->value;
    }

    function assertions(): void
    {
        $a = new Container(new Item());
        assertType('MagoTemplateTypeSingle\Item', extract_item($a)); // SKIP T80: `template-type<T, Class, 'Name'>` is not supported

        $b = new Container(new SubItem());
        assertType('MagoTemplateTypeSingle\SubItem', extract_subitem($b)); // SKIP T80: `template-type<T, Class, 'Name'>` is not supported
    }
}

namespace MagoTemplateTypeMulti {
    use function PHPStan\Testing\assertType;

    class KeyType {}
    class ValueType {}

    /**
     * @template TKey of object
     * @template TValue of object
     */
    class Pair
    {
        /** @var TKey */
        public object $key;
        /** @var TValue */
        public object $value;

        /**
         * @param TKey $key
         * @param TValue $value
         */
        public function __construct(object $key, object $value)
        {
            $this->key = $key;
            $this->value = $value;
        }
    }

    /**
     * @param Pair<KeyType, ValueType> $pair
     *
     * @return template-type<Pair<KeyType, ValueType>, Pair::class, 'TKey'>
     */
    function extract_key(Pair $pair): object
    {
        return $pair->key;
    }

    /**
     * @param Pair<KeyType, ValueType> $pair
     *
     * @return template-type<Pair<KeyType, ValueType>, Pair::class, 'TValue'>
     */
    function extract_value(Pair $pair): object
    {
        return $pair->value;
    }

    function assertions(): void
    {
        $pair = new Pair(new KeyType(), new ValueType());
        assertType('MagoTemplateTypeMulti\KeyType', extract_key($pair)); // SKIP T80: `template-type<T, Class, 'Name'>` is not supported
        assertType('MagoTemplateTypeMulti\ValueType', extract_value($pair)); // SKIP T80: `template-type<T, Class, 'Name'>` is not supported
    }
}

namespace MagoDiscussion9053 {
    use function PHPStan\Testing\assertType;

    /**
     * @template TChild of ChildInterface
     */
    interface ModelInterface
    {
        /**
         * @return non-empty-list<TChild>
         */
        public function getChildren(): array;
    }

    /**
     * @implements ModelInterface<Child>
     */
    class Model implements ModelInterface
    {
        /**
         * @param non-empty-list<Child> $children
         */
        public function __construct(
            public array $children,
        ) {}

        #[\Override]
        public function getChildren(): array
        {
            return $this->children;
        }
    }

    /**
     * @template T of ModelInterface
     */
    interface ChildInterface
    {
        /**
         * @return T
         */
        public function getModel(): ModelInterface;
    }

    /**
     * @implements ChildInterface<Model>
     */
    class Child implements ChildInterface
    {
        public function __construct(private Model $model) {}

        #[\Override]
        public function getModel(): Model
        {
            return $this->model;
        }
    }

    /**
     * @template T of ModelInterface
     */
    class Helper
    {
        /**
         * @param T $model
         */
        public function __construct(private ModelInterface $model) {}

        /**
         * @return template-type<T, ModelInterface, 'TChild'>
         */
        public function getFirstChildren(): ChildInterface
        {
            return $this->model->getChildren()[0];
        }
    }

    function assertions(Child $c): void
    {
        $model = new Model([$c]);
        $helper = new Helper($model);
        assertType('MagoDiscussion9053\Child', $helper->getFirstChildren()); // SKIP T80: `template-type<T, Class, 'Name'>` is not supported
    }
}

namespace MagoBug13474 {
    use function PHPStan\Testing\assertType;

    /**
     * @template TValue of mixed
     */
    interface ModelInterface
    {
        /**
         * @return TValue
         */
        public function getValue(): mixed;
    }

    /**
     * @implements ModelInterface<int>
     */
    class ModelA implements ModelInterface
    {
        #[\Override]
        public function getValue(): int
        {
            return 0;
        }
    }

    /**
     * @implements ModelInterface<string>
     */
    class ModelB implements ModelInterface
    {
        #[\Override]
        public function getValue(): string
        {
            return 'foo';
        }
    }

    /**
     * @template T of ModelInterface
     */
    trait ModelTrait
    {
        /**
         * @return T
         */
        abstract public function model(): ModelInterface;

        /**
         * @return template-type<T, ModelInterface, 'TValue'>
         */
        public function getValue(): mixed
        {
            return $this->model()->getValue();
        }
    }

    class TestA
    {
        /** @use ModelTrait<ModelA> */
        use ModelTrait;

        #[\Override]
        public function model(): ModelA
        {
            return new ModelA();
        }
    }

    class TestB
    {
        /** @use ModelTrait<ModelB> */
        use ModelTrait;

        #[\Override]
        public function model(): ModelB
        {
            return new ModelB();
        }
    }

    function assertions(): void
    {
        assertType('int', (new TestA())->getValue()); // SKIP T80: `template-type<T, Class, 'Name'>` is not supported
        assertType('string', (new TestB())->getValue()); // SKIP T80: `template-type<T, Class, 'Name'>` is not supported
    }
}
