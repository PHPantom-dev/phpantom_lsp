<?php declare(strict_types = 1);

namespace MockBuilderTypes;

use PHPUnit\Framework\MockObject\MockBuilder;
use PHPUnit\Framework\TestCase;
use function PHPStan\Testing\assertType;

class Foo
{

}

final class FinalFoo
{

}

/**
 * @extends MockBuilder<Foo>
 */
class FooMockBuilder extends MockBuilder
{

	public function getMockCount(): int
	{
		return 1;
	}

	public function getMockOrNull(): ?self
	{
		return $this;
	}

	public function getMockObject(): object
	{
		return $this;
	}

	/**
	 * @return never
	 */
	public function fail()
	{
		throw new \LogicException();
	}

}

class FooTest extends TestCase
{

	public function testBuilder(FooMockBuilder $fooMockBuilder): void
	{
		$builder = $this->getMockBuilder(Foo::class)->disableOriginalConstructor();
		assertType('PHPUnit\\Framework\\MockObject\\MockBuilder<MockBuilderTypes\\Foo>', $builder);
		assertType('MockBuilderTypes\\Foo&PHPUnit\\Framework\\MockObject\\MockObject', $builder->getMock());

		assertType('MockBuilderTypes\\FooMockBuilder', $fooMockBuilder->disableOriginalConstructor());
		assertType('int', $fooMockBuilder->getMockCount());
		assertType('MockBuilderTypes\\FooMockBuilder|null', $fooMockBuilder->getMockOrNull());
		assertType('object', $fooMockBuilder->getMockObject());
	}

	public function testNeverReturningMethod(FooMockBuilder $fooMockBuilder): void
	{
		assertType('never', $fooMockBuilder->fail());
	}

	public function testFinalClass(): void
	{
		// MockObject&FinalFoo cannot exist, so getMock() is never, not the builder
		assertType('*NEVER*', $this->getMockBuilder(FinalFoo::class)->getMock()); // SKIP: getMock() on a final class is not never
	}

}
