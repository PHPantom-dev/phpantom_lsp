<?php
// Source: Psalm ThisOutTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: staticReturnIsNotTheThisOutType
// Requires PHP 8.0
namespace PsalmTest_this_out_1 {
    /**
     * @template T of object
     */
    class Builder {
        /**
         * @template U of object
         * @param class-string<U> $class
         * @return static
         * @psalm-this-out static<U>
         */
        public function with(string $class): static {
            return clone $this;
        }
    }

    /** @var Builder<\Exception> $builder */
    $copy = $builder->with(\Countable::class);

    assertType('Builder<Exception>', $copy);
}

// Test: changeTemplateArguments
namespace PsalmTest_this_out_2 {
    /**
     * @template-covariant T as int
     */
    class container {
        /** @var list<T> */
        public array $data;
        /**
         * @param T $data
         */
        public function __construct($data) { $this->data = [$data]; }
        /**
         * @template NewT as int
         * @param NewT $data
         *
         * @psalm-this-out self<NewT>
         */
        public function setData($data): void {
            $this->data = [$data];
        }
        /**
         * @template NewT as int
         * @param NewT $data
         *
         * @psalm-this-out self<T|NewT>
         */
        public function addData($data): void {
            $this->data []= $data;
        }
        /**
         * @return list<T>
         */
        public function getData(): array { return $this->data; }
    }

    $a = new container(1);
    $data1 = $a->getData();
    $a->setData(2);
    $data2 = $a->getData();
    $a->addData(3);
    $data3 = $a->getData();

    assertType('list<`_0:1>', $data1); // SKIP: PHPantom gives `list<1>`
    assertType('list<2>', $data2);
    assertType('list<2|3>', $data3);
}

// Test: parameterConditionalOnBothReturnAndSelfOutForSameParam
namespace PsalmTest_this_out_3 {
    /**
     * @template T
     */
    class H {
        /**
         * @psalm-self-out ($key is null ? static<int> : static<string>)
         * @return ($key is null ? int : string)
         */
        public function m(?int $key = null) {
            return $key === null ? 1 : "x";
        }
    }
    $h1 = new H();
    $r1 = $h1->m();
    $h2 = new H();
    $r2 = $h2->m(5);

    assertType('H<int>', $h1); // SKIP: PHPantom gives `$key is null ? H<int> : H<string>`
    assertType('int', $r1);
    assertType('H<string>', $h2); // SKIP: PHPantom gives `$key is null ? H<int> : H<string>`
    assertType('string', $r2);
}

// Test: selfOutInTraitResolvesToUsingClass
namespace PsalmTest_this_out_4 {
    trait TSelfOut {
        /** @psalm-self-out self */
        public function toSelf(): void {}
    }
    final class UsesSelfOutTrait {
        use TSelfOut;
    }
    $x = new UsesSelfOutTrait();
    $x->toSelf();

    assertType('UsesSelfOutTrait', $x);
}
