<?php declare(strict_types = 1);

namespace Bug15943;

use function PHPStan\Testing\assertType;

function takesString(string $s): void
{
	echo $s;
}

/** @param mixed $v */
function sameValueInTernary($v): void
{
	assertType('mixed', is_array($v) ? $v : $v);
	takesString(is_array($v) ? $v : $v);
}

/** @param mixed $v */
function sameValueInIfElse($v): void
{
	if (is_array($v)) {
		$x = $v;
	} else {
		$x = $v;
	}
	assertType('mixed', $x);
	takesString($x);
}

/** @param mixed $item */
function decode($item): int
{
	$decoded = $item ? json_decode($item, true) : $item;
	if ($decoded === null) {
		return 0;
	}

	return count($decoded);
}

/** @param mixed $v */
function sameValueInMatch($v): void
{
	assertType('mixed', match (true) { is_array($v) => $v, default => $v });
	takesString(match (true) { is_array($v) => $v, default => $v });
}

/** @param mixed $v */
function sameValueInShortTernary($v): void
{
	assertType('mixed', $v ?: $v); // SKIP: `?:` on `mixed` spells out the falsy values instead of giving `mixed`
	takesString($v ?: $v);
}

/** @param mixed $m */
function producedValues($m, bool $c): void
{
	takesString($c ? $m : 1);

	takesString(match ($c) { true => $m, false => 1 });

	if (is_array($m)) {
		$x = $m;
	} else {
		$x = 1;
	}
	assertType('1|array<mixed, mixed>', $x);

	if ($c) {
		$y = $m;
	} else {
		$y = 1;
	}
	takesString($y);
}

/** @param mixed $m */
function narrowingKeepsWitness($m, bool $c): void
{
	$x = $c ? $m : 1;
	takesString(is_int($x) ? $x : $x);

	if (is_int($x)) {
		$y = $x;
	} else {
		$y = $x;
	}
	takesString($y);
}
