<?php

namespace Bug3269;

use function PHPStan\Testing\assertType;

class Foo
{

	/**
	 * @param list<list<array{start: Blah, end: Blah}>> $intervalGroups
	 */
	public static function bar(array $intervalGroups): void
	{
		$borders = [];
		foreach ($intervalGroups as $group) {
			foreach ($group as $interval) {
				$borders[] = ['version' => $interval['start']->getVersion(), 'operator' => $interval['start']->getOperator(), 'side' =>'start'];
				$borders[] = ['version' => $interval['end']->getVersion(), 'operator' => $interval['end']->getOperator(), 'side' =>'end'];
			}
		}

		assertType('list<array{version: string, operator: string, side: \'start\'}|array{version: string, operator: string, side: \'end\'}>', $borders); // PHPStan says `list<array{version: string, operator: string, side: 'end'|'start'}>`; the same type spelled differently, a union of shapes

		foreach ($borders as $border) {
			assertType('array{version: string, operator: string, side: \'start\'}|array{version: string, operator: string, side: \'end\'}', $border); // PHPStan says `array{version: string, operator: string, side: 'end'|'start'}`; the same type spelled differently, a union of shapes
			assertType('\'end\'|\'start\'', $border['side']);
		}
	}

}

class Blah
{

	public function getVersion(): string
	{
		return '';
	}

	public function getOperator(): string
	{
		return '';
	}

}
