<?php declare(strict_types = 1);

namespace OutputBuffering;

use function PHPStan\Testing\assertType;

function noBuffer(): void
{
	assertType('string|false', ob_get_contents());
	assertType('string|false', ob_get_clean());
	assertType('string|false', ob_get_flush());
	assertType('int|false', ob_get_length());
}

function activeBuffer(): void
{
	ob_start();
	assertType('(string|false)', ob_get_contents());
	assertType('(int|false)', ob_get_length());
}

function obCleanAndFlushKeepBuffer(): void
{
	ob_start();
	ob_clean();
	assertType('(string|false)', ob_get_contents());
	ob_flush();
	assertType('(string|false)', ob_get_contents());
}

function getCleanClosesBuffer(): void
{
	ob_start();
	assertType('(string|false)', ob_get_clean());
	assertType('string|false', ob_get_contents());
}

function getFlushClosesBuffer(): void
{
	ob_start();
	assertType('(string|false)', ob_get_flush());
	assertType('string|false', ob_get_contents());
}

function endCleanClosesBuffer(): void
{
	ob_start();
	assertType('(string|false)', ob_get_contents());
	ob_end_clean();
	assertType('string|false', ob_get_contents());
}

function endFlushClosesBuffer(): void
{
	ob_start();
	assertType('(string|false)', ob_get_contents());
	ob_end_flush();
	assertType('string|false', ob_get_contents());
}

function nested(): void
{
	ob_start();
	ob_start();
	assertType('(string|false)', ob_get_contents());
	ob_end_clean();
	assertType('(string|false)', ob_get_contents());
	ob_end_clean();
	assertType('string|false', ob_get_contents());
}

function conditional(bool $cond): void
{
	if ($cond) {
		ob_start();
	}
	assertType('string|false', ob_get_contents());
}

function fullyQualified(): void
{
	\ob_start();
	assertType('(string|false)', \ob_get_contents());
	assertType('(string|false)', ob_get_contents());
}

function levelNarrowedToConstInt(): void
{
	if (ob_get_level() === 2) {
		assertType('2', ob_get_level());
		assertType('(string|false)', ob_get_clean());
		// closing call decrements the const-int level, keeping it exact
		assertType('1', ob_get_level()); // SKIP: PHPantom gives `2`
	}
}

function levelNarrowedToRegularInt(): void
{
	assertType('string|false', ob_get_clean());
}

function levelNarrowedToIntRange(): void
{
	if (ob_get_level() >= 1) {
		assertType('(string|false)', ob_get_clean());
	}
}

function levelNarrowedToUnionInt(): void
{
	if (ob_get_level() === 1 || ob_get_level() === 3) {
		assertType('1|3', ob_get_level());
		assertType('(string|false)', ob_get_contents());
		ob_start();
		assertType('2|4', ob_get_level()); // SKIP: PHPantom gives `1|3`
		assertType('(string|false)', ob_get_contents());
	}
}

function levelNarrowedToZeroConstInt(): void
{
	if (ob_get_level() === 0) {
		assertType('0', ob_get_level());
		assertType('string|false', ob_get_clean());
	}
}

function levelNarrowedToBoundedIntRange(): void
{
	if (ob_get_level() >= 2 && ob_get_level() <= 5) {
		assertType('(string|false)', ob_get_clean());
		// closing call shifts the whole range down, preserving the upper bound
	}
}

function impureCallableForgetsLevel(callable $cb): void
{
	ob_start();
	$cb();
	// the callable may have closed the buffer, so the level is forgotten
	assertType('string|false', ob_get_clean());
}

function impureClosureForgetsLevel(\Closure $closure): void
{
	ob_start();
	$closure();
	assertType('string|false', ob_get_clean());
}

/** @param pure-callable $cb */
function pureCallableKeepsLevel(callable $cb): void
{
	ob_start();
	$cb();
	assertType('(string|false)', ob_get_clean());
}

function impureFunctionForgetsLevel(): void
{
	ob_start();
	impureFunction();
	assertType('string|false', ob_get_clean());
}

/** @phpstan-pure */
function pureFunction(): int
{
	return 1;
}

function impureFunction(): void
{
}

function pureFunctionKeepsLevel(): void
{
	ob_start();
	$x=pureFunction();
	assertType('(string|false)', ob_get_clean());
}

class Service
{

	public function impureMethod(): void
	{
	}

	/** @phpstan-pure */
	public function pureMethod(): int
	{
		return 1;
	}

	public static function impureStaticMethod(): void
	{
	}

	public function __invoke(): void
	{
	}

}

function impureMethodForgetsLevel(Service $service): void
{
	ob_start();
	$service->impureMethod();
	assertType('string|false', ob_get_clean());
}

function pureMethodKeepsLevel(Service $service): void
{
	ob_start();
	$x=$service->pureMethod();
	assertType('(string|false)', ob_get_clean());
}

function impureStaticMethodForgetsLevel(): void
{
	ob_start();
	Service::impureStaticMethod();
	assertType('string|false', ob_get_clean());
}

function invokableForgetsLevel(Service $service): void
{
	ob_start();
	$service();
	assertType('string|false', ob_get_clean());
}

function arrayMapPureCallbackKeepsLevel(array $a): void
{
	ob_start();
	array_map('strtoupper', $a);
	assertType('(string|false)', ob_get_clean());
}

function laterInvokedCallableKeepsLevel(callable $cb): void
{
	ob_start();
	register_shutdown_function($cb);
	assertType('(string|false)', ob_get_clean());
}

function builtinKeepsLevel(): void
{
	ob_start();
	printf('hello');
	assertType('(string|false)', ob_get_clean());
}

class WithImpureConstructor
{

	public function __construct()
	{
	}

}

class WithPureConstructor
{

	/** @phpstan-pure */
	public function __construct()
	{
	}

}

class WithoutConstructor
{

}

function impureConstructorForgetsLevel(): void
{
	ob_start();
	// the constructor may have opened or closed a buffer
	new WithImpureConstructor();
	assertType('string|false', ob_get_clean());
}

function pureConstructorKeepsLevel(): void
{
	ob_start();
	new WithPureConstructor();
	assertType('(string|false)', ob_get_clean());
}

function noConstructorKeepsLevel(): void
{
	ob_start();
	new WithoutConstructor();
	assertType('(string|false)', ob_get_clean());
}

/** @param class-string $className */
function unknownClassForgetsLevel(string $className): void
{
	ob_start();
	new $className();
	assertType('string|false', ob_get_clean());
}

function builtinConstructorKeepsLevel(): void
{
	ob_start();
	new \ArrayObject();
	assertType('(string|false)', ob_get_clean());
}

function withRequire(): void
{
	ob_start();
	require __DIR__ . '/does-not-matter.php';
}

function withEval(string $function): void
{
	ob_start();
	eval(sprintf('function %s() {}', $function));
}
