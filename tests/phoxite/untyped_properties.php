<?php
// Ported from Phoxite (Apache-2.0)
// crates/phoxite/src/types/provider/tests.rs: `phpunit_set_up_fields`,
// `properties_filled_element_by_element` and
// `a_bare_container_return_takes_what_the_body_returns`, with a minimal
// PHPUnit in place of the installed one. See README.md.
namespace PHPUnit\Framework\MockObject {
    interface MockObject {}
}

namespace PHPUnit\Framework {
    abstract class TestCase {
        /**
         * @template T of object
         * @param class-string<T> $originalClassName
         * @return MockObject\MockObject&T
         */
        protected function createMock(string $originalClassName): MockObject\MockObject { throw new \Exception(); }
    }
}

namespace App {
    interface Mailer { public function send(string $to): bool; }
    class Clock { public function now(): int { return 0; } }
}

namespace Tests {
    use App\{Mailer, Clock};
    use PHPUnit\Framework\TestCase;
    use function PHPStan\Testing\assertType;

    final class ClockTest extends TestCase {
        private $clock;
        private $mailer = null;
        private $later;
        /** @var Mailer */
        private $documented;
        private int $count = 0;

        protected function setUp(): void {
            $this->clock = new Clock();
            $this->mailer = $this->createMock(Mailer::class);
            $this->documented = $this->createMock(Mailer::class);
        }

        public function testLater(): void {
            $this->later = new Clock();
        }

        public function testIt(): void {
            assertType('App\\Clock', $this->clock);
            assertType('int', $this->clock->now());
            assertType('App\\Mailer&PHPUnit\\Framework\\MockObject\\MockObject', $this->mailer); // SKIP: an untyped property is not typed from a call assigned to it
            assertType('bool', $this->mailer->send('a')); // SKIP: an untyped property is not typed from a call assigned to it
            // Assigned in another test method.
            assertType('App\\Clock', $this->later);
            // A declared type wins.
            assertType('App\\Mailer', $this->documented);
            assertType('int', $this->count);
        }
    }

    class Grid {
        protected $columns = [];
        protected $mixed = [];

        public function add(Clock $clock, $unknown): void {
            $this->columns[] = $clock;
            $this->mixed[] = $unknown;
        }

        public function getColumns(): array { return $this->columns; }

        public function read(): void {
            assertType('list<App\\Clock>', $this->columns); // SKIP: an untyped property is not typed from elements appended to it
            assertType('array', $this->mixed); // SKIP: an untyped property is not typed from its default
            assertType('list<App\\Clock>', $this->getColumns()); // SKIP: an untyped property is not typed from elements appended to it
            foreach ($this->getColumns() as $c) {
                assertType('App\\Clock', $c); // SKIP: an untyped property is not typed from elements appended to it
            }
        }
    }
}
