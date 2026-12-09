<?php
// Source: Psalm Template/CallSiteVarianceTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: boundReturningACovariantSiblingReadsItsHeldType
namespace PsalmTest_template_call_site_variance_1 {
    class Animal {}
    class Dog extends Animal {}

    /**
     * @template T of Animal
     * @template U of callable(): T
     */
    final class Pair {
        /** @return U */
        public function maker(): callable {
            throw new \Exception();
        }
    }

    /** @param Pair<covariant Dog, contravariant callable(): Dog> $p */
    function a(Pair $p): void {
        $m = $p->maker();
        assertType('callable():Dog', $m);
    }

}

// Test: boundReturningACovariantSiblingAfterABoundCallingItReadsItsHeldType
namespace PsalmTest_template_call_site_variance_2 {
    class Animal {}
    class Dog extends Animal {}

    /**
     * @template T of Animal
     * @template U of callable(T): void
     * @template V of callable(): T
     */
    final class Triple {
        /** @return V */
        public function maker(): callable {
            throw new \Exception();
        }
    }

    /** @param Triple<covariant Dog, contravariant callable(Animal): void, contravariant callable(): Dog> $p */
    function a(Triple $p): void {
        $m = $p->maker();
        assertType('callable():Dog', $m);
    }

}

// Test: argumentOfTheDeclaredVarianceIsTheSameType
namespace PsalmTest_template_call_site_variance_3 {
    /** @template-covariant T */
    interface Source {
        /** @return T */
        public function get();
    }

    /** @template-contravariant T */
    interface Sink {
        /** @param T $value */
        public function put($value): void;
    }

    /** @return Source<covariant \Exception> */
    function covariantSource(): Source {
        throw new \RuntimeException();
    }

    /** @return Source<\Exception> */
    function source(): Source {
        throw new \RuntimeException();
    }

    /** @return Sink<contravariant \Exception> */
    function contravariantSink(): Sink {
        throw new \RuntimeException();
    }

    $source = rand(0, 1) ? covariantSource() : source();
    $sink = contravariantSink();
    $sink->put($source->get());

    assertType('Source<Exception>', $source);
    assertType('Sink<Exception>', $sink);
}

// Test: iteratingAProjectedArgument
namespace PsalmTest_template_call_site_variance_4 {
    class Node {}
    final class LeafNode extends Node {}

    /**
     * @template T of Node
     * @implements \IteratorAggregate<int, T>
     */
    final class Nodes implements \IteratorAggregate {
        /** @var list<T> */
        private $nodes = [];

        public function getIterator(): \ArrayIterator {
            return new \ArrayIterator($this->nodes);
        }
    }

    /** @param iterable<int, Node> $nodes */
    function takeIterable(iterable $nodes): void {}

    /**
     * @param Nodes<covariant Node> $nodes
     * @param Nodes<contravariant LeafNode> $more_nodes
     */
    function f(Nodes $nodes, Nodes $more_nodes): void {
        takeIterable($nodes);
        takeIterable($more_nodes);

        foreach ($nodes as $node) {
            assertType('Node', $node);
        }

        foreach ($more_nodes as $node) {
            assertType('Node', $node); // SKIP: PHPantom gives `LeafNode`
        }
    }

}
