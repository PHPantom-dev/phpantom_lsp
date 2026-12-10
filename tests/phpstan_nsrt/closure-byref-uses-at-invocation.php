<?php // lint >= 8.0

namespace ClosureByRefUsesAtInvocation;

use PHPStan\TrinaryLogic;
use function PHPStan\Testing\assertType;
use function PHPStan\Testing\assertVariableCertainty;

function takesCallable(callable $cb): void
{
}

function mayThrow(): void
{
}

class Foo
{

	/** @var callable|null */
	public $callback;

	public function invokedOnce(): void
	{
		$x = 1;
		$c = function () use (&$x): void {
			assertType('1', $x); // SKIP: PHPantom gives `1|'a'`
			$x = 'a';
		};
		assertType('1', $x); // SKIP: PHPantom gives `1|'a'`
		$c();
		assertType("'a'", $x);
		assertType('Closure(): void', $c);
	}

	public function invokedTwice(): void
	{
		$x = 1;
		$c = function () use (&$x): void {
			assertType("1|'a'", $x);
			$x = 'a';
		};
		$c();
		$c();
		assertType("'a'", $x);
		assertType('Closure(): void', $c);
	}

	public function incrementedTwice(): void
	{
		$i = 0;
		$inc = function () use (&$i): void {
			assertType('0|1', $i); // SKIP: PHPantom gives `int<0, max>`
			$i++;
		};
		$inc();
		$inc();
		assertType('2', $i); // SKIP: PHPantom gives `int<2, max>`
		assertType('Closure(): void', $inc);
	}

	public function incrementedInLoop(): void
	{
		$i = 0;
		$inc = function () use (&$i): void {
			assertType('int<0, max>', $i);
			$i++;
		};
		for ($j = 0; $j < 10; $j++) {
			$inc();
		}
		assertType('int<1, max>', $i);
		assertType('Closure(): void', $inc);
	}

	public function invokedConditionally(bool $b): void
	{
		$x = 1;
		$c = function () use (&$x): void {
			assertType('1', $x); // SKIP: PHPantom gives `1|'a'`
			$x = 'a';
		};
		if ($b) {
			$c();
		}
		assertType("1|'a'", $x);
		assertType('Closure(): void', $c);
	}

	public function neverInvoked(): void
	{
		$x = 1;
		$c = function () use (&$x): void {
			assertType('1', $x); // SKIP: PHPantom gives `1|'a'`
			$x = 'a';
		};
		assertType('1', $x); // SKIP: PHPantom gives `1|'a'`
		assertType('Closure(): void', $c);
	}

	public function modifiedBeforeInvocation(): void
	{
		$y = 1;
		$d = function () use (&$y): void {
			assertType("'b'", $y); // SKIP: PHPantom gives `1|'b'`
		};
		$y = 'b';
		$d();
		assertType("'b'", $y);
		assertType('Closure(): void', $d);
	}

	public function undefinedBeforeCreation(): void
	{
		$c = function () use (&$x): void {
			assertType('null', $x); // SKIP: PHPantom gives `null|'a'`
			$x = 'a';
		};
		assertType('null', $x); // SKIP: PHPantom gives `'a'`
		$c();
		assertType("'a'", $x);
		assertType('Closure(): void', $c);
	}

	public function byValueCaptureAtCreation(): void
	{
		$v = 1;
		$x = null;
		$c = function () use ($v, &$x): void {
			assertType('1', $v);
			$x = $v;
		};
		$v = 2;
		$c();
		assertType('1', $x);
		assertType('Closure(): void', $c);
	}

	public function accumulator(): void
	{
		$items = [];
		$add = function (int $item) use (&$items): void {
			$items[] = $item;
		};
		$add(1);
		$add(2);
		assertType('array{1, 2}', $items); // SKIP: PHPantom gives `non-empty-list<int>`
		assertType('Closure(1|2): void', $add); // SKIP: PHPantom gives `Closure(int): void`
	}

	/** @param list<int> $values */
	public function bodyWithLoop(array $values): void
	{
		$sum = 0;
		$c = function (array $values) use (&$sum): void {
			foreach ($values as $value) {
				$sum += 1;
			}
		};
		$c($values);
		assertType('int<0, max>', $sum);
		assertType('Closure(list<int>): void', $c); // SKIP: PHPantom gives `Closure(array): void`
	}

	public function catchAfterInvocation(): void
	{
		$x = 1;
		$c = function () use (&$x): void {
			$x = 'a';
			mayThrow();
			$x = 'b';
		};
		try {
			$c();
		} catch (\Exception $e) {
			assertType("1|'a'", $x); // SKIP: PHPantom gives `1|'b'`
		}
		assertType('Closure(): void', $c);
	}

	public function escapesAsArgument(): void
	{
		$x = 1;
		$c = function () use (&$x): void {
			assertType("1|'a'", $x);
			$x = 'a';
		};
		takesCallable($c);
		assertType("1|'a'", $x);
		assertType('Closure(): void', $c);
	}

	public function escapesToProperty(): void
	{
		$x = 1;
		$c = function () use (&$x): void {
			assertType("1|'a'", $x);
			$x = 'a';
		};
		$this->callback = $c;
		assertType("1|'a'", $x);
		assertType('Closure(): void', $c);
	}

	public function escapesByCapture(): void
	{
		$x = 1;
		$c = function () use (&$x): void {
			assertType("1|'a'", $x);
			$x = 'a';
		};
		$g = function () use ($c): void {
			$c();
		};
		$g();
		assertType("1|'a'", $x);
		assertType('Closure(): void', $c);
		assertType('Closure(): void', $g);
	}

	public function escapedButAlsoInvokedLocally(): void
	{
		$x = 1;
		$c = function () use (&$x): void {
			assertType("1|2|'a'", $x);
			$x = 'a';
		};
		takesCallable($c);
		$x = 2;
		$c();
		assertType("2|'a'", $x); // SKIP: PHPantom gives `2`
		assertType('Closure(): void', $c);
	}

	public function immediatelyInvoked(): void
	{
		$x = 1;
		(function () use (&$x): void {
			assertType('1', $x);
			$x = 'a';
		})();
		assertType("'a'", $x);
	}

	public function invokedBeforeThrow(bool $b): void
	{
		$x = 1;
		$c = function () use (&$x): void {
			assertType("1|'a'", $x);
		};
		if ($b) {
			$x = 'a';
			$c();
			throw new \Exception();
		}
		$c();
		assertType('Closure(): void', $c);
	}

	public function invokedBeforeReturn(bool $b): void
	{
		$x = 1;
		$c = function () use (&$x): void {
			assertType("1|'a'", $x);
		};
		if ($b) {
			$x = 'a';
			$c();
			return;
		}
		$c();
		assertType('Closure(): void', $c);
	}

	public function invokedInTry(): void
	{
		$x = 1;
		$c = function () use (&$x): void {
			assertType("1|'a'", $x);
			mayThrow();
		};
		try {
			$c();
			$x = 'a';
			$c();
		} catch (\Exception $e) {
			assertType("1|'a'", $x);
		}
		assertType('Closure(): void', $c);
	}

	public function invokedInSwitchBreak(int $i): void
	{
		$x = 1;
		$c = function () use (&$x): void {
			assertType("1|2|3", $x);
		};
		switch ($i) {
			case 1:
				$x = 2;
				$c();
				break;
			case 2:
				$x = 3;
				$c();
				exit();
			default:
				$c();
		}
		assertType('Closure(): void', $c);
	}

	/** @param list<bool> $a */
	public function invokedInLoopBreak(array $a): void
	{
		$x = 1;
		$c = function () use (&$x): void {
			assertType("1|'a'", $x);
		};
		foreach ($a as $v) {
			if ($v) {
				$x = 'a';
				$c();
				continue;
			}
			$c();
			break;
		}
		assertType('Closure(): void', $c);
	}

	public function parametersAndReturn(): void
	{
		$x = 1;
		$c = function ($p) use (&$x) {
			assertType("2|'a'", $p); // SKIP: PHPantom gives no type
			assertType("1|'a'", $x); // SKIP: PHPantom gives no type
			$x = $p;
			return $x;
		};
		$c('a');
		assertType("'a'", $x); // SKIP: PHPantom gives `mixed`
		$c(2);
		assertType('2', $x); // SKIP: PHPantom gives `mixed`
		assertType("Closure(2|'a'): (2|'a')", $c); // SKIP: PHPantom gives `Closure(mixed)`
	}

	public function escapesByArrowFunctionCapture(): void
	{
		$x = 1;
		$c = function () use (&$x): void {
			assertType("1|'a'", $x);
			$x = 'a';
		};
		$g = fn () => $c();
		$g();
		assertType("1|'a'", $x);
		assertType('Closure(): void', $c);
		assertType('Closure(): void', $g);
	}

	public function arrowFunctionCapturesByValue(): void
	{
		$x = 1;
		$c = function () use (&$x): void {
			assertType('1', $x); // SKIP: PHPantom gives `1|'a'`
			$x = 'a';
		};
		$before = fn () => $x;
		$c();
		$after = fn () => $x;
		assertType("'a'", $x);
		assertType('Closure(): void', $c);
		assertType('Closure(): 1', $before); // SKIP: PHPantom gives `Closure(): (1|'a')`
		assertType("Closure(): 'a'", $after);
		assertType('1', $before()); // SKIP: PHPantom gives `1|'a'`
		assertType("'a'", $after());
	}

	public function arrowFunctionInvokedWithCapturedValue(): void
	{
		$x = 1;
		$c = function () use (&$x): void {
			$x = 'a';
		};
		$f = fn ($a) => $a;
		assertType('1', $f($x)); // SKIP: PHPantom gives `mixed`
		$c();
		assertType("'a'", $f($x)); // SKIP: PHPantom gives `mixed`
		assertType("Closure(1|'a'): (1|'a')", $f); // SKIP: PHPantom gives `Closure(mixed)`
	}

	public function invokedThroughInvokeMethod(): void
	{
		$x = 1;
		$c = function () use (&$x): void {
			assertType("1|'a'", $x);
			$x = 'a';
		};
		$c->__invoke();
		assertType("1|'a'", $x);
	}

	public function invokedThroughNullsafeInvokeMethod(): void
	{
		$x = 1;
		$c = function () use (&$x): void {
			assertType("1|'a'", $x);
			$x = 'a';
		};
		$c?->__invoke();
		assertType("1|'a'", $x);
	}

	public function invokedThroughCallMethod(): void
	{
		$x = 1;
		$c = function () use (&$x): void {
			assertType("1|'a'", $x);
			$x = 'a';
		};
		$c->call($this);
		assertType("1|'a'", $x);
	}

	public function invokedThroughArrayCallable(): void
	{
		$x = 1;
		$c = function () use (&$x): void {
			assertType("1|'a'", $x);
			$x = 'a';
		};
		$callable = [$c, '__invoke'];
		$callable();
		assertType("1|'a'", $x);
	}

	public function invokedAsAbsorbedUnionMember(?\Closure $e): void
	{
		$x = 1;
		$c = function () use (&$x): void {
			assertType("1|'a'", $x);
			$x = 'a';
		};
		$d = $e ?? $c;
		$d();
		assertType("1|'a'", $x);
	}

	public function unsetBetweenCreationAndInvocation(): void
	{
		$x = 1;
		$c = function () use (&$x): void {
			assertType("1|'a'", $x);
			$x = 'a';
		};
		unset($x);
		$c();
		assertVariableCertainty(TrinaryLogic::createNo(), $x);
	}

	public function referenceReboundBetweenCreationAndInvocation(): void
	{
		$x = 1;
		$y = 2;
		$c = function () use (&$x): void {
			assertType("1|'a'", $x); // SKIP: PHPantom gives `1|2|'a'`
			$x = 'a';
		};
		$x = &$y;
		$c();
		assertType('2', $x); // SKIP: PHPantom gives `'a'`
		assertType('2', $y); // SKIP: PHPantom gives `'a'`
	}

	/**
	 * @param non-empty-list<int> $list
	 */
	public function referenceReboundByForeach(array $list): void
	{
		$x = 1;
		$c = function () use (&$x): void {
			assertType("1|'a'", $x);
			$x = 'a';
		};
		foreach ($list as &$x) {
		}
		$c();
		assertType('int', $x); // SKIP: PHPantom gives `'a'`
	}

	/**
	 * @param array{int} $list
	 */
	public function referenceReboundByDestructuring(array $list): void
	{
		$x = 1;
		$c = function () use (&$x): void {
			assertType("1|'a'", $x);
			$x = 'a';
		};
		[&$x] = $list;
		$c();
		assertType('int', $x); // SKIP: PHPantom gives `'a'`
	}

	/**
	 * @param callable(callable(): void, callable(): void): void $then
	 */
	public function invokesItselfFromNestedClosure(callable $then): void
	{
		$rejected = false;
		$runNext = function () use (&$runNext, &$rejected, $then): void {
			if ($rejected) {
				return;
			}
			$then(
				function () use ($runNext): void {
					$runNext();
				},
				function () use (&$rejected): void {
					$rejected = true;
				},
			);
		};
		$runNext();
	}

	public function nestedGeneratorKeepsInvocationsFollowed(): void
	{
		$x = 1;
		$c = function () use (&$x): void {
			assertType('1', $x); // SKIP: PHPantom gives `1|'a'`
			$g = function () {
				yield 1;
			};
			$x = 'a';
		};
		$c();
		assertType("'a'", $x);
	}

}
