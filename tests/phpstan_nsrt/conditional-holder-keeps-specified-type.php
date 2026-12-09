<?php declare(strict_types = 1);

namespace ConditionalHolderKeepsSpecifiedType;

use PHPStan\TrinaryLogic;
use function PHPStan\Testing\assertType;
use function PHPStan\Testing\assertVariableCertainty;

interface Builder
{

	/** @return mixed */
	public function getEmptyData();

}

function ifElse(Builder $builder, bool $withMinutes): void
{
	if ($builder->getEmptyData()) {
		$emptyData = $builder->getEmptyData();
	} else {
		$emptyData = [];
	}

	if ($emptyData instanceof \Closure) {
		$lazyEmptyData = static fn ($option) => $option;
	}

	if ($withMinutes) {
		if ($emptyData instanceof \Closure) {
			assertType('Closure', $emptyData);
			assertVariableCertainty(TrinaryLogic::createYes(), $lazyEmptyData);
		}
	}
}

function shortTernary(Builder $builder, bool $withMinutes): void
{
	$emptyData = $builder->getEmptyData() ?: [];

	if ($emptyData instanceof \Closure) {
		$lazyEmptyData = static fn ($option) => $option;
	}

	if ($withMinutes) {
		if ($emptyData instanceof \Closure) {
			assertType('Closure', $emptyData);
			assertVariableCertainty(TrinaryLogic::createYes(), $lazyEmptyData);
		}
	}
}
