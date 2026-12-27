<?php declare(strict_types = 1);

namespace Bug8442;

use stdClass;
use function PHPStan\Testing\assertType;
use DateInterval;

function () {
	assertType('DateInterval', DateInterval::createFromDateString('foo')); // PHPStan says `false`; since PHP 8.3 a string it cannot read throws
	assertType('DateInterval', DateInterval::createFromDateString('1 Day'));

	if (rand(0,1)) {
		$interval = '1 day';
	} else {
		$interval = '2 day';
	}

	assertType('DateInterval', DateInterval::createFromDateString($interval));

	if (rand(0,1)) {
		$interval = 'foo';
	} else {
		$interval = '2 day';
	}

	assertType('DateInterval', DateInterval::createFromDateString($interval)); // PHPStan says `DateInterval|false`; since PHP 8.3 a string it cannot read throws

	if (rand(0,1)) {
		$interval = 'foo';
	} else {
		$interval = 'foo';
	}

	assertType('DateInterval', DateInterval::createFromDateString($interval)); // PHPStan says `false`; since PHP 8.3 a string it cannot read throws

	assertType('DateInterval',DateInterval::createFromDateString(str_shuffle('1 day'))); // PHPStan says `DateInterval|false`; since PHP 8.3 a string it cannot read throws
	assertType('DateInterval',DateInterval::createFromDateString()); // PHPStan says `DateInterval|false`; since PHP 8.3 a string it cannot read throws
	assertType('DateInterval',DateInterval::createFromDateString(new stdClass())); // PHPStan says `DateInterval|false`; since PHP 8.3 a string it cannot read throws
};
