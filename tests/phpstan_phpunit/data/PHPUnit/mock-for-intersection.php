<?php

namespace MockForIntersection;

use PHPUnit\Framework\TestCase;

use function PHPStan\Testing\assertType;

class Foo extends TestCase
{

	public function testFoo(bool $bool): void
	{
		assertType( // SKIP: the mocks createMockForIntersectionOfInterfaces() and createStubForIntersectionOfInterfaces() return are not intersections
			'MockForIntersection\BarInterface&MockForIntersection\FooInterface&PHPUnit\Framework\MockObject\MockObject',
			$this->createMockForIntersectionOfInterfaces([FooInterface::class, BarInterface::class]),
		);
		assertType( // SKIP: the mocks createMockForIntersectionOfInterfaces() and createStubForIntersectionOfInterfaces() return are not intersections
			'MockForIntersection\BarInterface&MockForIntersection\FooInterface&PHPUnit\Framework\MockObject\Stub',
			self::createStubForIntersectionOfInterfaces([FooInterface::class, BarInterface::class]),
		);


		assertType(
			'PHPUnit\Framework\MockObject\MockObject',
			$this->createMockForIntersectionOfInterfaces($bool ? [FooInterface::class, BarInterface::class] : [FooInterface::class]),
		);
		assertType(
			'PHPUnit\Framework\MockObject\MockObject',
			$this->createMockForIntersectionOfInterfaces($bool ? [FooInterface::class] : [BarInterface::class]),
		);
	}

}

interface FooInterface {}
interface BarInterface {}
