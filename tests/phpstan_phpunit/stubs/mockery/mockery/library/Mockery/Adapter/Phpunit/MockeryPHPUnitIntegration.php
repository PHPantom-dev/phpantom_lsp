<?php

/**
 * Mockery (https://docs.mockery.io/en/stable/)
 *
 * @copyright https://github.com/mockery/mockery/blob/HEAD/COPYRIGHT.md
 * @license   https://github.com/mockery/mockery/blob/HEAD/LICENSE BSD 3-Clause License
 * @see       https://github.com/mockery/mockery for the canonical source repository
 */

namespace Mockery\Adapter\Phpunit;

use Mockery;
use PHPUnit\Event\Facade;
use PHPUnit\Framework\Attributes\After;
use PHPUnit\Framework\Attributes\Before;
use Throwable;

use function get_class;
use function method_exists;

/**
 * Integrates Mockery into PHPUnit. Ensures Mockery expectations are verified
 * for each test and are included by the assertion counter.
 */
trait MockeryPHPUnitIntegration
{
    use MockeryPHPUnitIntegrationAssertPostConditions;

    protected $mockeryOpen;

    protected function addMockeryExpectationsToAssertionCount()
    {}

    protected function checkMockeryExceptions()
    {}

    /**
     * @throws Throwable
     */
    protected function closeMockery()
    {}

    /**
     * Performs assertions shared by all tests of a test case. This method is
     * called before execution of a test ends and before the tearDown method.
     *
     * @throws Throwable
     */
    protected function mockeryAssertPostConditions()
    {}

    /**
     * @after
     *
     * @throws Throwable
     */
    #[After]
    protected function purgeMockeryContainer()
    {}

    /**
     * @before
     */
    #[Before]
    protected function startMockery()
    {}
}
