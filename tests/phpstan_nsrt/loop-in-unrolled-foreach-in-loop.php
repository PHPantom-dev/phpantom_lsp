<?php declare(strict_types = 1);

namespace LoopInUnrolledForeachInLoop;

use function PHPStan\Testing\assertType;

/**
 * @param array<int, array{analysis?: list<string>, declarations?: list<string>}> $dependentsById
 */
function collect(array $dependentsById): void
{
	$ids = [];
	$paths = [];
	foreach ($dependentsById as $dependents) {
		$dependentIds = [];
		foreach (['analysis', 'declarations'] as $kind) {
			$pathIds = [];
			foreach ($dependents[$kind] ?? [] as $dependentFile) {
				if (!isset($ids[$dependentFile])) {
					$ids[$dependentFile] = count($paths);
					$paths[] = $dependentFile;
				}
				$pathIds[] = $ids[$dependentFile];
			}
			$dependentIds[$kind] = $pathIds;
		}
		assertType('array{analysis: list<int<0, max>>, declarations: list<int<0, max>>}', $dependentIds);
	}
}
