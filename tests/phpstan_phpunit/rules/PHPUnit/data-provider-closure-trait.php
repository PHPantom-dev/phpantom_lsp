<?php // lint >= 8.5

namespace DataProviderClosureTraitTest;

use PHPUnit\Framework\Attributes\DataProviderClosure;

trait ProviderTrait
{
	#[DataProviderClosure(static function (): array {
		return [[1, 'fromTrait']];
	})]
	public function testInTrait(int $a, int $b): void
	{
	}
}
