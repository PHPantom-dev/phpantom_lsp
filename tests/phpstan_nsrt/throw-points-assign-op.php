<?php

namespace ThrowPoints\Assign;

use PHPStan\TrinaryLogic;
use stdClass;
use function PHPStan\Testing\assertType;
use function PHPStan\Testing\assertVariableCertainty;
use function ThrowPoints\Helpers\doesntThrow;
use function ThrowPoints\Helpers\maybeThrows;

function () {
	try {
		$foo .= doesntThrow();
	} finally {
		assertVariableCertainty(TrinaryLogic::createYes(), $foo);
	}
};

function () {
	try {
		$foo .= maybeThrows();
	} finally {
		assertVariableCertainty(TrinaryLogic::createMaybe(), $foo);
	}
};

function () {
	try {
		$foo[0] .= doesntThrow();
	} finally {
		assertVariableCertainty(TrinaryLogic::createYes(), $foo);
	}
};

function () {
	try {
		$foo[0] .= maybeThrows();
	} finally {
		assertVariableCertainty(TrinaryLogic::createMaybe(), $foo);
	}
};

function () {
	try {
		$foo[doesntThrow()] .= 0;
	} finally {
		assertVariableCertainty(TrinaryLogic::createYes(), $foo);
	}
};

function () {
	try {
		$foo[maybeThrows()] .= 0;
	} finally {
		assertVariableCertainty(TrinaryLogic::createMaybe(), $foo);
	}
};

function () {
	try {
		$foo = new stdClass();
		$foo->bar = 'a';
		$foo->bar .= [doesntThrow(), 'b'][1];
	} finally {
		assertType('\'ab\'', $foo->bar);
	}
};

function () {
	try {
		$foo = new stdClass();
		$foo->bar = 'a';
		$foo->bar .= [maybeThrows(), 'b'][1];
	} finally {
		assertType('\'a\'|\'ab\'', $foo->bar);
	}
};

function () {
	try {
		$obj = new stdClass();
		$obj->{doesntThrow()} .= ($foo = 1);
	} finally {
		assertVariableCertainty(TrinaryLogic::createYes(), $foo);
	}
};

function () {
	try {
		$obj = new stdClass();
		$obj->{maybeThrows()} .= ($foo = 1);
	} finally {
		assertVariableCertainty(TrinaryLogic::createMaybe(), $foo);
	}
};

function () {
	try {
		Foo::$bar = 'a';
		Foo::$bar .= [doesntThrow(), 'b'][1];
	} finally {
		assertType('\'ab\'', Foo::$bar);
	}
};

function () {
	try {
		Foo::$bar = 'a';
		Foo::$bar .= [maybeThrows(), 'b'][1];
	} finally {
		assertType('\'a\'|\'ab\'', Foo::$bar);
	}
};

function () {
	try {
		Foo::${doesntThrow()} .= ($foo = 1);
	} finally {
		assertVariableCertainty(TrinaryLogic::createYes(), $foo);
	}
};

function () {
	try {
		Foo::${maybeThrows()} .= ($foo = 1);
	} finally {
		assertVariableCertainty(TrinaryLogic::createMaybe(), $foo);
	}
};

// Inlined from upstream's companion `Analyser/data/throw-points/helpers.php`.
namespace ThrowPoints\Helpers;

use Exception;

/**
 * @return mixed
 * @throws Exception
 */
function throws(...$args)
{
}

/**
 * @return mixed
 */
function maybeThrows(...$args)
{
}

/**
 * @return mixed
 * @throws void
 */
function doesntThrow(...$args)
{
}

class ThrowPointTestObject
{
	/**
	 * @return mixed
	 * @throws Exception
	 */
	public function throws(...$args)
	{
	}

	/**
	 * @return mixed
	 */
	public function maybeThrows(...$args)
	{
	}

	/**
	 * @return mixed
	 * @throws void
	 */
	public function doesntThrow(...$args)
	{
	}

	/**
	 * @return mixed
	 * @throws Exception
	 */
	public static function staticThrows(...$args)
	{
	}

	/**
	 * @return mixed
	 */
	public static function staticMaybeThrows(...$args)
	{
	}

	/**
	 * @return mixed
	 * @throws void
	 */
	public static function staticDoesntThrow(...$args)
	{
	}
}
