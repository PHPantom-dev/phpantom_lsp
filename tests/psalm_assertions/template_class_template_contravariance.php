<?php
// Source: Psalm Template/ClassTemplateContravarianceTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: newWithCovariantAndContravariantTemplates
// Requires PHP 8.1
namespace PsalmTest_template_class_template_contravariance_1 {
    /**
     * @template-covariant A
     * @template-contravariant B
     */
    final class Pipe {
        /**
         * @param A $value
         * @param \Closure(B): void $consumer
         */
        public function __construct(public readonly mixed $value, private \Closure $consumer) {}
        /** @param B $value */
        public function put(mixed $value): void { ($this->consumer)($value); }
    }
    $pipe = new Pipe(1, function (string $s): void {});

    assertType('Pipe<1, string>', $pipe);
}
