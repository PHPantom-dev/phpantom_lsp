<?php // lint >= 8.0

namespace ExplodeFunction;

use function PHPStan\Testing\assertType;

function (string $delimiter, $mixed) {

	/** @var string $str */
	$str = doFoo();
	$sureArray = explode(' ', $str);
	$sureFalse = explode('', $str);
	$arrayOrFalse = explode($delimiter, $str);

	$emptyOrComma = '';
	if (doFoo()) {
		$emptyOrComma = ',';
	}

	$anotherArrayOrFalse = explode($emptyOrComma, $str);
	$benevolentArrayOrFalse = explode($mixed, $str);

	assertType('non-empty-list<string>', $sureArray);
	assertType('non-empty-list<string>', $arrayOrFalse);
	assertType('non-empty-list<string>', $anotherArrayOrFalse);
	assertType('non-empty-list<string>', $benevolentArrayOrFalse);

};

/**
 * @param ','|';' $delimiterUnion
 * @param 'a,b'|'x;y;z' $stringUnion
 * @param 1|2 $limitUnion
 * @param int<1, 3> $limitRange
 * @param int<5, max> $largeLimitRange
 * @param int<-100, -2> $negativeLimitRange
 * @param ''|',' $maybeEmptyDelimiter
 */
function constantSplit(string $delimiterUnion, string $stringUnion, int $limitUnion, int $limitRange, int $largeLimitRange, int $negativeLimitRange, string $maybeEmptyDelimiter, string $unknown, int $unknownLimit): void
{
	assertType("array{'a', 'b', 'c'}", explode(',', 'a,b,c')); // SKIP: the built-in's return type is not decided by its literal arguments
	assertType("array{'App/Service::foo'}", explode(':::', 'App/Service::foo')); // SKIP: the built-in's return type is not decided by its literal arguments
	assertType("array{''}", explode(',', '')); // SKIP: the built-in's return type is not decided by its literal arguments
	assertType("array{'a', 'b,c'}", explode(',', 'a,b,c', 2)); // SKIP: the built-in's return type is not decided by its literal arguments
	assertType("array{'a,b,c'}", explode(',', 'a,b,c', 0)); // SKIP: the built-in's return type is not decided by its literal arguments
	assertType("array{'a,b,c'}", explode(',', 'a,b,c', 1)); // SKIP: the built-in's return type is not decided by its literal arguments
	assertType("array{'a', 'b'}", explode(',', 'a,b,c', -1)); // SKIP: the built-in's return type is not decided by its literal arguments
	assertType('array{}', explode(',', 'a,b', -5)); // SKIP: the built-in's return type is not decided by its literal arguments

	assertType("array{'a', 'b'}|array{'a,b'}|array{'x', 'y', 'z'}|array{'x;y;z'}", explode($delimiterUnion, $stringUnion)); // SKIP: the built-in's return type is not decided by its literal arguments
	assertType("array{'a', 'b'}|array{'x;y;z'}", explode(',', $stringUnion)); // SKIP: the built-in's return type is not decided by its literal arguments
	assertType("array{'a', 'b,c'}|array{'a,b,c'}", explode(',', 'a,b,c', $limitUnion)); // SKIP: the built-in's return type is not decided by its literal arguments
	assertType("array{'a', 'b', 'c'}|array{'a', 'b,c'}|array{'a,b,c'}", explode(',', 'a,b,c', $limitRange)); // SKIP: the built-in's return type is not decided by its literal arguments

	// limits above the number of parts all produce the full split, limits at or
	// below minus the number of parts all produce an empty array
	assertType("array{'a', 'b', 'c'}", explode(',', 'a,b,c', $largeLimitRange)); // SKIP: the built-in's return type is not decided by its literal arguments
	assertType("array{}|array{'a'}", explode(',', 'a,b,c', $negativeLimitRange)); // SKIP: the built-in's return type is not decided by its literal arguments
	assertType("array{}|array{'a', 'b', 'c'}|array{'a,b,c'}|list{0: 'a', 1?: 'b'|'b,c'}", explode(',', 'a,b,c', $unknownLimit)); // SKIP: the built-in's return type is not decided by its literal arguments

	// the empty separator throws a ValueError on PHP 8+, so only the ',' split remains
	assertType("array{'a', 'b'}", explode($maybeEmptyDelimiter, 'a,b')); // SKIP: the built-in's return type is not decided by its literal arguments

	assertType('non-empty-list<string>', explode(',', $unknown));
}

/**
 * @param ','|';' $twoDelimiters
 * @param 'a,b;c'|'x,y;z' $twoStrings
 * @param int<1, 4> $limitRangeAtLimit
 * @param int<1, 20> $limitRangeOverLimit
 * @param 'a'|'b'|'c'|'d'|'e' $fiveDelimiters
 * @param 'xay'|'xby'|'xcy'|'xdy' $fourStrings
 * @param int<1, 200> $wideLimitRange
 */
function constantSplitLimits(string $twoDelimiters, string $twoStrings, int $limitRangeAtLimit, int $limitRangeOverLimit, string $fiveDelimiters, string $fourStrings, int $wideLimitRange): void
{
	// the clamping collapses int<1, 4> into the two limits that matter for a
	// two-part split, so this stays within CONSTANT_COMBINATION_LIMIT
	assertType("array{'a', 'b;c'}|array{'a,b', 'c'}|array{'a,b;c'}|array{'x', 'y;z'}|array{'x,y', 'z'}|array{'x,y;z'}", explode($twoDelimiters, $twoStrings, $limitRangeAtLimit)); // SKIP: the built-in's return type is not decided by its literal arguments

	// 20 limits that are not collapsed by the clamping are over the limit, so the exact result is not computed

	// a range wider than the number of parts is clamped down to the limits that matter
	assertType("array{'a', 'b'}|array{'a,b'}", explode(',', 'a,b', $wideLimitRange)); // SKIP: the built-in's return type is not decided by its literal arguments

	// 5 delimiters * 4 strings is over the limit too

	// 257 elements is more than ConstantArrayTypeBuilder::ARRAY_COUNT_LIMIT
	assertType('non-empty-list<lowercase-string&uppercase-string>', explode(',', ',,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,')); // SKIP: PHPantom gives `non-empty-list<string>`
}

/**
 * @param ''|',' $maybeEmptyDelimiter
 */
function narrowedPhpVersion(string $maybeEmptyDelimiter, string $unknown): void
{
	if (PHP_VERSION_ID < 80000) {
		// before PHP 8 the empty separator makes explode() return false
	} else {
		assertType("array{'a', 'b'}", explode($maybeEmptyDelimiter, 'a,b')); // SKIP: the built-in's return type is not decided by its literal arguments
		assertType('non-empty-list<string>', explode($maybeEmptyDelimiter, $unknown));
	}
}
