<?php // lint >= 8.1

declare(strict_types = 1);

namespace Bug15964Nsrt;

use function PHPStan\Testing\assertType;

trait ManagesTransactions
{
	/**
	 * @template TReturn of mixed
	 *
	 * @param  (\Closure(static): TReturn)  $callback
	 * @param  int  $attempts
	 * @return TReturn
	 */
	public function transaction(\Closure $callback, $attempts = 1)
	{
		return $callback($this);
	}
}

class Conn
{
	use ManagesTransactions;
}

final class Foo {}

enum Status
{
	case Active;
	case Inactive;
}

function run(Conn $conn, ?Foo $a, ?Foo $b): ?Foo
{
	$result = $conn->transaction(function () use ($a, $b): array {
		if ($a === null) {
			return [null, false];
		}

		if ($b !== null) {
			return [$b, false];
		}

		return [$a, true];
	});
	assertType('array{Bug15964Nsrt\Foo, true}|array{Bug15964Nsrt\Foo|null, false}', $result); // SKIP: a union of shapes that differ at two keys is merged into one shape

	[$foo, $ok] = $result;
	assertType('Bug15964Nsrt\Foo|null', $foo); // SKIP: a union of shapes that differ at two keys is merged into one shape
	assertType('bool', $ok);

	if ($ok) {
		assertType('Bug15964Nsrt\Foo', $foo); // SKIP: a union of shapes that differ at two keys is merged into one shape
	}

	return $ok ? $foo : null;
}

/**
 * Shapes differing at one key merge into one shape, whose value at that key can
 * normalize to a type that is not a union, such as bool or int<1, 3>. A union of
 * the original shapes accepts the merged shape by splitting it back at that key.
 *
 * @param array{Foo, true}|array{Foo, false} $bool
 * @param array{Foo, Status::Active}|array{Foo, Status::Inactive} $enum
 * @param array{Foo, int<1, 2>}|array{Foo, 3} $range
 * @param array{Foo, true}|array{Foo|null, false} $differentAtTwoKeys
 */
function mergedShapes(array $bool, array $enum, array $range, array $differentAtTwoKeys): void
{
	assertType('array{Bug15964Nsrt\Foo, bool}', $bool);
	assertType('array{Bug15964Nsrt\Foo, Bug15964Nsrt\Status::Active|Bug15964Nsrt\Status::Inactive}', $enum);
	assertType('array{Bug15964Nsrt\Foo, int<1, 3>}', $range);
	assertType('array{Bug15964Nsrt\Foo, true}|array{Bug15964Nsrt\Foo|null, false}', $differentAtTwoKeys); // SKIP: a union of shapes that differ at two keys is merged into one shape
}
