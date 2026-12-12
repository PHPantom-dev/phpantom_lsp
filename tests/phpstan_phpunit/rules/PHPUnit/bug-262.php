<?php

namespace Bug262;

use PHPUnit\Framework\TestCase;

class Foo extends TestCase
{

	public function doFoo(\stdClass $product, \ArrayObject $products): void
	{
		$this->assertNotContains($product, $products);
		$this->assertCount(0, $products);
	}

}
