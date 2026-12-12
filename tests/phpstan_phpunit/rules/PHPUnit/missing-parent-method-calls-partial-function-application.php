<?php // lint >= 8.6

namespace MissingParentMethodCallsPartialFunctionApplication;

use PHPUnit\Framework\TestCase;

class BaseTestCase extends TestCase
{
	public function setUp(?string $name = null): void
	{
	}

	public function tearDown(?string $name = null): void
	{
	}
}

class PartialFunctionApplicationTest extends BaseTestCase
{
	public function setUp(?string $name = null): void
	{
		$callback = parent::setUp(?);
	}

	public function tearDown(?string $name = null): void
	{
		$callback = parent::tearDown(?);
	}
}

class PartialFunctionApplicationInvokedTest extends BaseTestCase
{
	public function setUp(?string $name = null): void
	{
		$callback = parent::setUp(?);
		parent::setUp();
	}
}
