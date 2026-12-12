<?php // lint >= 8.5

namespace DataProviderClosureTraitTest;

use PHPUnit\Framework\Attributes\DataProviderClosure;
use PHPUnit\Framework\TestCase;

final class TraitUserTest extends TestCase
{
	#[DataProviderClosure(static function (): array {
		return [[1, 2]];
	})]
	public function testOwn(int $a, int $b): void
	{
	}

	#[DataProviderClosure('notAClosure')]
	public function testNotAClosure(int $a): void
	{
	}

	use ProviderTrait;
}
