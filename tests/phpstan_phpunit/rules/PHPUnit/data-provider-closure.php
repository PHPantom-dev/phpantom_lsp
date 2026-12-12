<?php // lint >= 8.5

namespace DataProviderClosureTest;

use PHPUnit\Framework\Attributes\DataProviderClosure;
use PHPUnit\Framework\TestCase;

final class DataTest extends TestCase
{
	#[DataProviderClosure(static function (): array {
		return [
			[0, 0, 0],
			[0, '1', 1],
			[1, 0, 1],
			[1, 1, false],
		];
	})]
	public function testAdd(int $a, int $b, int $expected): void
	{
	}

	#[DataProviderClosure(static function (): array {
		return [
			'zeros' => [0, 0, 0],
			'one plus one' => [1, 1, '2'],
		];
	})]
	public function testNamedDataSets(int $a, int $b, int $expected): void
	{
	}

	#[DataProviderClosure(static function (): iterable {
		yield [0, 0];
		yield ['0', 0];
		yield from [
			[1, 1],
			[1, true],
		];
	})]
	public function testGenerator(int $a, int $b): void
	{
	}

	#[DataProviderClosure(static function (): array {
		$data = [[1, 2], [3, 4]];
		if (rand(0, 1)) {
			$data = [[1, 'foo']];
		}

		return $data;
	})]
	public function testVariables(int $a, int $b): void
	{
	}

	#[DataProviderClosure(closure: static function (): array {
		return [[1, 'foo']];
	})]
	public function testNamedArgument(int $a, int $b): void
	{
	}

	#[DataProviderClosure(static function (): array {
		return [[1, 2, 3]];
	}, validateArgumentCount: false)]
	public function testWithoutArgumentCountValidation(int $a, int $b): void
	{
	}

	#[DataProviderClosure(static function (): array {
		return [[1, 2, 3]];
	})]
	public function testWithArgumentCountValidation(int $a, int $b): void
	{
	}

	#[DataProviderClosure(static function (): array {
		return [['foo', 'bar']];
	}, false)]
	public function testWithoutArgumentCountValidationTypeError(int $a, int $b): void
	{
	}

	#[DataProviderClosure(static function (): array {
		$fn = static function (): array {
			return [['not', 'a', 'data', 'set']];
		};

		return [[1, 2]];
	})]
	public function testNestedClosure(int $a, int $b): void
	{
	}

	#[DataProviderClosure(static function (): array {
		return [[1, 2]];
	})]
	#[DataProviderClosure(static function (): array {
		return [[1, 'two']];
	})]
	public function testRepeated(int $a, int $b): void
	{
	}

	#[DataProviderClosure(static function (): array { return [[1, 'foo']]; })]
	public function testSingleLine(int $a, int $b): void
	{
	}

	#[DataProviderClosure(static function (): array {
		return [[1, 2, 'three']];
	}, validateArgumentCount: false)]
	public function testVariadicWithoutArgumentCountValidation(int $a, int ...$rest): void
	{
	}

	const NO_VALIDATION = false;

	const WITH_VALIDATION = true;

	#[DataProviderClosure(static function (): array {
		return [[1, 2, 3]];
	}, self::NO_VALIDATION)]
	public function testConstantWithoutArgumentCountValidation(int $a, int $b): void
	{
	}

	#[DataProviderClosure(static function (): array {
		return [[1, 2, 3]];
	}, validateArgumentCount: self::WITH_VALIDATION)]
	public function testConstantWithArgumentCountValidation(int $a, int $b): void
	{
	}

	#[DataProviderClosure(static function (): array { return [[1, 2, 3]]; }), DataProviderClosure(static function (): array { return [[1, 2, 3]]; }, false)]
	public function testSameLine(int $a, int $b): void
	{
	}

	// a value not known to be false at analysis time keeps the argument count validation enabled
	#[DataProviderClosure(static function (): array {
		return [[1, 2, 3]];
	}, validateArgumentCount: ZEND_DEBUG_BUILD)]
	public function testUnknownBoolArgumentCountValidation(int $a, int $b): void
	{
	}

	// only false disables the argument count validation, other falsy values do not
	#[DataProviderClosure(static function (): array {
		return [[1, 2, 3]];
	}, validateArgumentCount: null)]
	public function testFalsyArgumentCountValidation(int $a, int $b): void
	{
	}

	#[DataProviderClosure(static function (): array {
		return [['foo']];
	})]
	public function notATest(int $a): void
	{
	}
}
