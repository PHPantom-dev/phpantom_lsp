<?php

namespace TraitPhpDocs;

use function PHPStan\Testing\assertType;

class Foo extends Bar
{

	use \TraitPhpDocsTwo\FooTrait, \TraitPhpDocsThree\BarTrait {
		\TraitPhpDocsTwo\FooTrait::methodInMoreTraits insteadof \TraitPhpDocsThree\BarTrait;
		\TraitPhpDocsThree\BarTrait::anotherMethodInMoreTraits insteadof \TraitPhpDocsTwo\FooTrait;
		\TraitPhpDocsTwo\FooTrait::yetAnotherMethodInMoreTraits insteadof \TraitPhpDocsThree\BarTrait;
		\TraitPhpDocsThree\BarTrait::yetAnotherMethodInMoreTraits as aliasedYetAnotherMethodInMoreTraits;
		\TraitPhpDocsThree\BarTrait::yetYetAnotherMethodInMoreTraits insteadof \TraitPhpDocsTwo\FooTrait;
		\TraitPhpDocsTwo\FooTrait::yetYetAnotherMethodInMoreTraits as aliasedYetYetAnotherMethodInMoreTraits;
	}

	/** @var PropertyTypeFromClass */
	private $conflictingProperty;

	/** @var AmbiguousPropertyType */
	private $bogusProperty;

	/** @var BogusPropertyType */
	private $anotherBogusProperty;

	public function doFoo()
	{
		assertType('mixed', $this->propertyWithoutPhpDoc);
		assertType('TraitPhpDocsTwo\TraitPropertyType', $this->traitProperty);
		assertType('TraitPhpDocs\PropertyTypeFromClass', $this->conflictingProperty);
		assertType('TraitPhpDocs\BogusPropertyType', $this->anotherBogusProperty);
		assertType('TraitPhpDocsTwo\BogusPropertyType', $this->differentBogusProperty);
		assertType('string', $this->methodWithoutPhpDoc());
		assertType('TraitPhpDocsTwo\TraitMethodType', $this->traitMethod());
		assertType('TraitPhpDocs\MethodTypeFromClass', $this->conflictingMethod());
		assertType('TraitPhpDocs\AmbiguousMethodType', $this->bogusMethod());
		assertType('TraitPhpDocs\BogusMethodType', $this->anotherBogusMethod());
		assertType('TraitPhpDocsTwo\BogusMethodType', $this->differentBogusMethod());
		assertType('TraitPhpDocsTwo\DuplicateMethodType', $this->methodInMoreTraits());
		assertType('TraitPhpDocsThree\AnotherDuplicateMethodType', $this->anotherMethodInMoreTraits());
		assertType('TraitPhpDocsTwo\YetAnotherDuplicateMethodType', $this->yetAnotherMethodInMoreTraits());
		assertType('TraitPhpDocsThree\YetAnotherDuplicateMethodType', $this->aliasedYetAnotherMethodInMoreTraits());
		assertType('TraitPhpDocsThree\YetYetAnotherDuplicateMethodType', $this->yetYetAnotherMethodInMoreTraits());
		assertType('TraitPhpDocsTwo\YetYetAnotherDuplicateMethodType', $this->aliasedYetYetAnotherMethodInMoreTraits());
		assertType('int', $this->propertyFromTraitUsingTrait);
		assertType('string', $this->methodFromTraitUsingTrait());
		assertType('TraitPhpDocsThree\Foo', $this->loremTraitProperty);
	}

	/**
	 * @return MethodTypeFromClass
	 */
	public function conflictingMethod()
	{

	}

	/**
	 * @return AmbiguousMethodType
	 */
	public function bogusMethod()
	{

	}

	/**
	 * @return BogusMethodType
	 */
	public function anotherBogusMethod()
	{

	}

}

// Inlined from upstream's companion `Analyser/data/traits/Bar.php`.
namespace TraitPhpDocs;

use TraitPhpDocsThree\LoremTrait;

class Bar
{

	use LoremTrait;

}

// Inlined from upstream's companion `Analyser/data/traits/BarTrait.php`.
namespace TraitPhpDocsThree;

trait BarTrait
{

	use BazTrait;

	/**
	 * @return DuplicateMethodType
	 */
	public function methodInMoreTraits()
	{

	}

	/**
	 * @return AnotherDuplicateMethodType
	 */
	public function anotherMethodInMoreTraits()
	{

	}

	/**
	 * @return YetAnotherDuplicateMethodType
	 */
	public function yetAnotherMethodInMoreTraits()
	{

	}

	/**
	 * @return YetYetAnotherDuplicateMethodType
	 */
	public function yetYetAnotherMethodInMoreTraits()
	{

	}

}

// Inlined from upstream's companion `Analyser/data/traits/BazTrait.php`.
namespace TraitPhpDocsThree;

trait BazTrait
{

	/** @var int */
	private $propertyFromTraitUsingTrait;

	public function methodFromTraitUsingTrait(): string
	{

	}

}

// Inlined from upstream's companion `Analyser/data/traits/FooTrait.php`.
namespace TraitPhpDocsTwo;

trait FooTrait
{

	private $propertyWithoutPhpDoc;

	/** @var TraitPropertyType */
	private $traitProperty;

	/** @var PropertyTypeFromTrait */
	private $conflictingProperty;

	/** @var AmbiguousPropertyType */
	private $bogusProperty;

	/** @var BogusPropertyType */
	private $differentBogusProperty;

	public function methodWithoutPhpDoc(): string
	{

	}

	/**
	 * @return TraitMethodType
	 */
	public function traitMethod()
	{

	}

	/**
	 * @return MethodTypeFromTrait
	 */
	public function conflictingMethod()
	{

	}

	/**
	 * @return AmbiguousMethodType
	 */
	public function bogusMethod()
	{

	}

	/**
	 * @return BogusMethodType
	 */
	public function differentBogusMethod()
	{

	}

	/**
	 * @return DuplicateMethodType
	 */
	public function methodInMoreTraits()
	{

	}

	/**
	 * @return AnotherDuplicateMethodType
	 */
	public function anotherMethodInMoreTraits()
	{

	}

	/**
	 * @return YetAnotherDuplicateMethodType
	 */
	public function yetAnotherMethodInMoreTraits()
	{

	}

	/**
	 * @return YetYetAnotherDuplicateMethodType
	 */
	public function yetYetAnotherMethodInMoreTraits()
	{

	}

}

// Inlined from upstream's companion `Analyser/data/traits/LoremTrait.php`.
namespace TraitPhpDocsThree;

trait LoremTrait
{

	/** @var Foo */
	protected $loremTraitProperty;

}
