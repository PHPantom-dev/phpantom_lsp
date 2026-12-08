<?php

namespace Bug10653;

use stdClass;
use function PHPStan\Testing\assertType;

function (A $a): void {
	$value = $a->mayFail();
	assertType('stdClass|false', $value);
	$value = $a->throwOnFailure($value);
	assertType(stdClass::class, $value);
};

// Inlined from upstream's companion `Rules/Methods/data/bug-10653.php`.
namespace Bug10653;

use stdClass;
use Exception;

class A
{
	private int $Counter = 0;

	/**
	 * @return stdClass
	 */
	public function getMayFail()
	{
		return $this->throwOnFailure($this->mayFail());
	}

	/**
	 * @template T
	 *
	 * @param T $result
	 * @return (T is false ? never : T)
	 */
	public function throwOnFailure($result)
	{
		if ($result === false) {
			throw new Exception('Operation failed');
		}
		return $result;
	}

	/**
	 * @return stdClass|false
	 */
	public function mayFail()
	{
		$this->Counter++;
		return $this->Counter % 2 ? new stdClass() : false;
	}
}
