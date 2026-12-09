<?php declare(strict_types = 1);

namespace Bug15906;

use ReflectionClass;
use function PHPStan\Testing\assertType;

/**
 * @param array{a?: int, b?: int} $d
 */
function foo(array $d): int
{
	if (!isset($d['a'])) {
		$d['a'] = 1;
	}
	if (!isset($d['b'])) {
		$d['b'] = 1;
	}
	assertType('array{a: int, b: int}', $d);

	$d['a'] = 2;
	assertType('array{a: 2, b: int}', $d);

	return $d['b'];
}

/** @param array{id?: int} $tkt */
function f(array $tkt, bool $b): void
{
	$tkt['flag'] = false;
	if (isset($tkt['id'])) {
		assertType('array{id: int, flag: false}', $tkt);
		$tkt['flag'] = $b;
		assertType('array{id: int, flag: bool}', $tkt);
		echo $tkt['id'];
	}
}

class Newsletter { public function getId(): ?int { return 1; } }
class Task { public function getNewsletter(): ?Newsletter { return null; } }

/**
 * @param Task[] $tasks
 * @param int[] $ids
 */
function g(array $tasks, array $ids): void {
	/** @var array<int, array{newsletter: Newsletter, tasks: Task[]}> $held */
	$held = [];
	foreach ($tasks as $task) {
		$n = $task->getNewsletter();
		if ($n instanceof Newsletter) {
			$held[(int)$n->getId()]['newsletter'] = $n;
			$held[(int)$n->getId()]['tasks'][] = $task;
		}
	}
	assertType('array<int, array{newsletter: Bug15906\Newsletter, tasks: array<Bug15906\Task>}>', $held); // SKIP: PHPantom gives `array<int, non-empty-array{newsletter?: Newsletter, tasks?: array<Task>}>`
	foreach ($ids as $id) {
		if (!isset($held[$id])) {
			continue;
		}
		var_dump($held[$id]['newsletter'], $held[$id]['tasks']);
	}
}

/** @param list<array{option_id: string, title: string}> $rows */
function h(array $rows): void
{
	$fieldnames = ['option_id', 'title'];
	$types = [];
	foreach ($rows as $ll) {
		foreach ($fieldnames as $val) {
			$types[$ll['option_id']][$val] = $ll[$val];
		}
	}
	assertType('array<string, array{option_id: string, title: string}>', $types);
	foreach ($types as $t) {
		echo $t['option_id'], $t['title'];
	}
}

final class Hydrator
{

	/** @var array<string, class-string> */
	public array $newObject = [];

	/** @return array<string, mixed>|null */
	private function hydrateColumnInfo(string $key): ?array { return null; }

	/**
	 * @param array<string, mixed> $data
	 */
	public function gatherRowData(array $data): void
	{
		$rowData = ['data' => [], 'newObjects' => []];

		foreach ($this->newObject as $objIndex => $newObject) {
			$rowData['newObjects'][$objIndex]['class'] = new ReflectionClass($newObject);
			$rowData['newObjects'][$objIndex]['args']  = [];
		}

		foreach ($data as $key => $value) {
			$cacheKeyInfo = $this->hydrateColumnInfo($key);
			if ($cacheKeyInfo === null) {
				continue;
			}

			$fieldName = $cacheKeyInfo['fieldName'];

			switch (true) {
				case isset($cacheKeyInfo['isNewObjectParameter']):
					$rowData['newObjects'][$cacheKeyInfo['objIndex']]['args'][$cacheKeyInfo['argIndex']] = $value;
					break;

				case isset($cacheKeyInfo['isScalar']):
					$rowData['scalars'][$fieldName] = $value;
					break;

				default:
					$dqlAlias = $cacheKeyInfo['dqlAlias'];

					if (
						isset($cacheKeyInfo['discriminatorColumn'], $data[$cacheKeyInfo['discriminatorColumn']])
						&& ! in_array((string) $data[$cacheKeyInfo['discriminatorColumn']], $cacheKeyInfo['discriminatorValues'], true)
					) {
						break;
					}

					if (isset($rowData['data'][$dqlAlias][$fieldName])) {
						break;
					}

					$rowData['data'][$dqlAlias][$fieldName] = $value;
					break;
			}
		}

		assertType('array{data: array<non-empty-array<mixed>>, newObjects: array<array{class: ReflectionClass<object>, args: array{}}|array{class?: ReflectionClass<object>, args: non-empty-array<mixed>}>, scalars?: non-empty-array<mixed>}', $rowData); // SKIP: PHPantom gives `array{data: array<int|string, non-empty-array<int|string, mixed>>, newObjects: array<string|int, array{class?: ReflectionClass<object>, args: array<int|string, mixed>}>, scalars?: non-empty-array<int|string, mixed>}`
	}

}
