<?php

namespace Bug1452;

use DateInterval;
use DateTime;
use DateTimeImmutable;
use DateTimeInterface;
use function PHPStan\Testing\assertType;

function doFoo(): void {
	$dateInterval = (new DateTimeImmutable('now -60 minutes'))->diff(new DateTimeImmutable('now'));
	assertType('float|int', $dateInterval->format('%a') * 60);
}

function doBar(DateTime $a, DateTime $b): void {
	$interval = $a->diff($b);
}

function doBaz(DateTimeInterface $a, DateTimeInterface $b): void {
	$interval = $a->diff($b);
}

function doDateDiff(DateTime $a, DateTime $b): void {
	$interval = date_diff($a, $b);
}

function doPlainInterval(DateInterval $interval): void {
}

function doDateIntervalFormat(DateTime $a, DateTime $b): void {
	$interval = date_diff($a, $b);
}

function doDateIntervalFormatPlain(DateInterval $interval): void {
}
