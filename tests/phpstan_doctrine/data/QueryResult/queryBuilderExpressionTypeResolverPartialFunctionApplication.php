<?php declare(strict_types = 1);  // lint >= 8.6

namespace QueryResult\PartialFunctionApplication;

use Doctrine\ORM\EntityManagerInterface;
use Doctrine\ORM\QueryBuilder;
use QueryResult\Entities\Many;
use function PHPStan\Testing\assertType;

class QueryBuilderExpressionTypeResolverTest
{

	public function testPartialFunctionApplication(EntityManagerInterface $em): void
	{
		assertType('Closure(Doctrine\\ORM\\EntityManagerInterface): Doctrine\\ORM\\QueryBuilder', $this->getQueryBuilder(?));
		assertType('static-Closure(Doctrine\\ORM\\EntityManagerInterface): Doctrine\\ORM\\QueryBuilder', self::getStaticQueryBuilder(?)); // SKIP: PHPantom gives `Closure(Doctrine\ORM\EntityManagerInterface): Doctrine\ORM\QueryBuilder`
	}

	private function getQueryBuilder(EntityManagerInterface $em): QueryBuilder
	{
		return $em->createQueryBuilder()
			->select('m')
			->from(Many::class, 'm');
	}

	private static function getStaticQueryBuilder(EntityManagerInterface $em): QueryBuilder
	{
		return $em->createQueryBuilder()
			->select('m')
			->from(Many::class, 'm');
	}

}
