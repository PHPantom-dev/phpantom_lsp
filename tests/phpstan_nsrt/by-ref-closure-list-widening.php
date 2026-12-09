<?php declare(strict_types = 1);

namespace ByRefClosureListWidening;

use function PHPStan\Testing\assertType;

// a pass that writes a list at a computed index makes it an array: widening
// the previous pass's list with it must not bring the list back, or the
// convergence keeps walking back to it until the iteration limit, where the
// by-ref variables keep no type

/**
 * @param list<int> $jobs
 * @param callable(int): void $jobRunner
 */
function runPool(array $jobs, int $concurrency, callable $jobRunner): void
{
	$results = [];
	$pending = 0;
	$index = 0;
	$total = count($jobs);
	$rejected = false;

	$runNext = static function () use (&$runNext, &$jobs, &$results, &$pending, &$index, &$rejected, $total, $concurrency, $jobRunner): void {
		if ($rejected) {
			return;
		}
		while ($pending < $concurrency && $index < $total) {
			$currentIndex = $index++;
			$pending++;
			$jobRunner($jobs[$currentIndex]);
			$results[$currentIndex] = 'x';
			$pending--;
			if (count($results) === $total) {
				ksort($results);
			} else {
				$runNext();
			}
		}
	};

	$runNext();
	assertType('false', $rejected);
	assertType('array<int<0, max>, \'x\'>', $results); // SKIP: PHPantom gives `array{0?: 'x', 1?: 'x', 2?: 'x', 3?: 'x', 4?: 'x'}`
	assertType('int<0, max>', $index); // SKIP: PHPantom gives `0|1|2|3|4|5`
}
