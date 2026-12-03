<?php

namespace Bug4708Two;

use function PHPStan\Testing\assertType;

/**
 * @param string[] $columns
 *
 * @return string[]|false
 */

function GenerateData($columns)
{
	$res = [];

	if (!empty($columns))
	{
		foreach ($columns as $col)
		{
			$res[$col] = $col;
		}
	}
	else
	{
		$res = false;
	}

	return $res;
}

/**
 * Get a bunch of configurational fields about an ASC.
 *
 * @return array
 */

function GetASCConfig()
{
	$columns = ['bsw', 'bew', 'utc', 'ssi'];

	$result = GenerateData($columns);

	if ($result === FALSE)
	{
		$result = ['result'  => FALSE,
			'dberror' => 'xyz'];
	}
	else
	{
		assertType('array<string>', $result);
		if (!isset($result['bsw']))
		{
			assertType('array<string>', $result);
			$result['bsw'] = 1;
			assertType("array{bsw: 1, ...<array-key, string>}", $result); // PHPStan says `non-empty-array<1|string>&hasOffsetValue('bsw', 1)`
		}
		else
		{
			assertType("array{bsw: string, ...<array-key, string>}", $result); // PHPStan says `non-empty-array<string>&hasOffsetValue('bsw', string)`
			$result['bsw'] = (int) $result['bsw'];
			assertType("array{bsw: int, ...<array-key, string>}", $result); // PHPStan says `non-empty-array<int|string>&hasOffsetValue('bsw', int)`
		}

		assertType("array{bsw: int, ...<array-key, string>}", $result); // PHPStan says `non-empty-array<int|string>&hasOffsetValue('bsw', int)`

		if (!isset($result['bew']))
		{
			assertType("array{bsw: int, ...<array-key, string>}", $result); // PHPStan says `non-empty-array<int|string>&hasOffsetValue('bsw', int)`
			$result['bew'] = 5;
			assertType("array{bsw: int, bew: 5, ...<array-key, string>}", $result); // PHPStan says `non-empty-array<int|string>&hasOffsetValue('bew', 5)&hasOffsetValue('bsw', int)`
		}
		else
		{
			assertType("array{bsw: int, bew: string, ...<array-key, string>}", $result); // PHPStan says `non-empty-array<int|string>&hasOffsetValue('bew', int|string)&hasOffsetValue('bsw', int)`
			$result['bew'] = (int) $result['bew'];
			assertType("array{bsw: int, bew: int, ...<array-key, string>}", $result); // PHPStan says `non-empty-array<int|string>&hasOffsetValue('bew', int)&hasOffsetValue('bsw', int)`
		}

		assertType("array{bsw: int, bew: int, ...<array-key, string>}", $result); // PHPStan says `non-empty-array<int|string>&hasOffsetValue('bew', int)&hasOffsetValue('bsw', int)`

		foreach (['utc', 'ssi'] as $field)
		{
			if (array_key_exists($field, $result))
			{
				$result[$field] = (int) $result[$field];
			}
		}

		assertType("array{bsw: int, bew: int, utc?: int|string, ssi?: int|string, ...<array-key, string>}", $result); // PHPStan says `non-empty-array<int|string>&hasOffsetValue('bew', int)&hasOffsetValue('bsw', int)`
	}

	assertType('array{result: false, dberror: \'xyz\'}|array{bsw: int, bew: int, utc?: int|string, ssi?: int|string, ...<array-key, string>}', $result); // PHPStan says `non-empty-array<int|string|false>`; PHPantom is more precise here

	return $result;
}
