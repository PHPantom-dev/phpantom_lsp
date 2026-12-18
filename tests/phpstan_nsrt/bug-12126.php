<?php // lint >= 7.4

namespace Bug12126;

use function PHPStan\Testing\assertType;


class HelloWorld
{
	public function sayHello(): void
	{
		$options = ['footest', 'testfoo'];
		$key = array_rand($options, 1);

		$regex = '/foo(?P<test>test)|test(?P<test>foo)/J';
		if (!preg_match_all($regex, $options[$key], $matches, PREG_SET_ORDER)) {
			return;
		}

		// could be assertType("list<array{0: string, test: 'foo'|'test', 1?: 'test', 2?: 'foo'}>", $matches);
		if (!preg_match_all($regex, $options[$key], $matches, PREG_PATTERN_ORDER)) {
			return;
		}

		assertType("array{0: non-empty-list<non-falsy-string>, test: non-empty-list<''|'test'|'foo'>, 1: non-empty-list<''|'test'>, 2: non-empty-list<''|'foo'>}", $matches); // PHPantom: `(?J)` is read, close to the shape the comment below hopes for, and a match leaves no list empty
		// could be assertType("array{0: list<string>, test: list<'foo'|'test'>, 1: list<'test'|''>, 2: list<''|'foo'>}", $matches);

		if (!preg_match($regex, $options[$key], $matches)) {
			return;
		}

		assertType("array{0: non-falsy-string, test: 'test', 1: 'test'}|array{0: non-falsy-string, test: 'foo', 1: '', 2: 'foo'}", $matches); // PHPantom: `(?J)` is read, as the comment below hopes for
		// could be assertType("array{0: list<string>, test: 'foo', 1: '', 2: 'foo'}|array{0: list<string>, test: 'test', 1: 'test', 2: ''}", $matches);
	}
}
