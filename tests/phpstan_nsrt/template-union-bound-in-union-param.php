<?php declare(strict_types = 1);

namespace TemplateUnionBoundInUnionParam;

use function PHPStan\Testing\assertType;

interface Foo {}
interface Bar {}

/**
 * @template T
 * @param T|null $value
 * @return T
 */
function orNull($value)
{
	throw new \Exception();
}

/**
 * @template T of int|string
 * @param T|null $value
 * @return T
 */
function scalarOrNull($value)
{
	throw new \Exception();
}

/**
 * @template T of int|string
 * @param T|false $value
 * @return T
 */
function scalarOrFalse($value)
{
	throw new \Exception();
}

/**
 * @template T of Foo|Bar
 * @param T|null $value
 * @return T
 */
function objectOrNull($value)
{
	throw new \Exception();
}

/**
 * @template T of Foo
 * @param T|null $value
 * @return T
 */
function fooOrNull($value)
{
	throw new \Exception();
}

/**
 * @template T
 * @param T $value
 * @return T
 */
function identity($value)
{
	return $value;
}

/**
 * @template T
 * @param T|array<T> $value
 * @return T
 */
function oneOrMany($value)
{
	throw new \Exception();
}

/**
 * @template T
 * @template U
 * @param T|U $value
 * @return array{T, U}
 */
function twoTemplates($value)
{
	throw new \Exception();
}

/**
 * @template T of object
 * @param class-string<T>|T $value
 * @return T
 */
function classOrObject($value)
{
	throw new \Exception();
}

/**
 * @template T of Foo|Bar
 */
final class Box
{

	/** @var T|null */
	public $value;

	/**
	 * @param T|null $value
	 */
	public function __construct($value)
	{
		$this->value = $value;
	}

}

/**
 * @template TScalar of int|string
 * @template TObject of Foo|Bar
 * @template TFoo of Foo
 * @template TKey of array-key
 * @param TScalar $scalar
 * @param TObject $object
 * @param TFoo $foo
 * @param TKey $key
 * @param array-key $arrayKey
 * @param int|string $intOrString
 * @param 1|array{2} $oneOrArray
 */
function doFoo($scalar, $object, $foo, $key, $arrayKey, $intOrString, $oneOrArray, bool $b): void
{
	// a template type with a union bound stays the template type
	assertType('TScalar of int|string (function TemplateUnionBoundInUnionParam\doFoo(), argument)', orNull($scalar));
	assertType('TScalar of int|string (function TemplateUnionBoundInUnionParam\doFoo(), argument)', scalarOrNull($scalar));
	assertType('TScalar of int|string (function TemplateUnionBoundInUnionParam\doFoo(), argument)', scalarOrFalse($scalar));
	assertType('TScalar of int|string (function TemplateUnionBoundInUnionParam\doFoo(), argument)', scalarOrNull($b ? $scalar : null));
	assertType('TObject of TemplateUnionBoundInUnionParam\Bar|TemplateUnionBoundInUnionParam\Foo (function TemplateUnionBoundInUnionParam\doFoo(), argument)', objectOrNull($object));
	assertType('TObject of TemplateUnionBoundInUnionParam\Bar|TemplateUnionBoundInUnionParam\Foo (function TemplateUnionBoundInUnionParam\doFoo(), argument)', objectOrNull($b ? $object : null));
	assertType('TObject of TemplateUnionBoundInUnionParam\Bar|TemplateUnionBoundInUnionParam\Foo (function TemplateUnionBoundInUnionParam\doFoo(), argument)', classOrObject($object)); // SKIP: PHPantom gives `mixed`
	assertType('TScalar of int|string (function TemplateUnionBoundInUnionParam\doFoo(), argument)', oneOrMany($scalar));
	assertType('array{TScalar of int|string (function TemplateUnionBoundInUnionParam\doFoo(), argument), TScalar of int|string (function TemplateUnionBoundInUnionParam\doFoo(), argument)}', twoTemplates($scalar));
	assertType('TemplateUnionBoundInUnionParam\Box<TObject of TemplateUnionBoundInUnionParam\Bar|TemplateUnionBoundInUnionParam\Foo (function TemplateUnionBoundInUnionParam\doFoo(), argument)>', new Box($object));
	assertType('TemplateUnionBoundInUnionParam\Box<TObject of TemplateUnionBoundInUnionParam\Bar|TemplateUnionBoundInUnionParam\Foo (function TemplateUnionBoundInUnionParam\doFoo(), argument)>', new Box($b ? $object : null)); // SKIP: PHPantom gives `Box<Foo|Bar>`

	// a benevolent union stays benevolent
	assertType('TKey of (int|string) (function TemplateUnionBoundInUnionParam\doFoo(), argument)', orNull($key));
	assertType('(int|string)', orNull($arrayKey));

	// a template type without a union bound, a bare template parameter and a union that is not a template type
	assertType('TFoo of TemplateUnionBoundInUnionParam\Foo (function TemplateUnionBoundInUnionParam\doFoo(), argument)', fooOrNull($foo));
	assertType('TScalar of int|string (function TemplateUnionBoundInUnionParam\doFoo(), argument)', identity($scalar));
	assertType('int|string', orNull($intOrString));
	assertType('int|string', scalarOrNull($intOrString));

	// the array is what array<T> takes, the 1 is what T takes
	assertType('1|2', oneOrMany($oneOrArray)); // SKIP: PHPantom gives `2`
}
