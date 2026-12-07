<?php

declare(strict_types=1);

namespace Acme\Shop\Test\Integration;

/**
 * An integration test of the cart repository, run against the database
 * Magento's integration test framework sets up. PHPUnit is not installed in
 * this playground, so the test extends nothing; a real one extends
 * PHPUnit's TestCase.
 */
class CartRepositoryTest
{
    /**
     * Try: go to the definition of each fixture below, or hover it. The
     * first is core's, below dev/tests/integration/testsuite, the second is
     * the module's own file, and the third is a method of this class.
     * Delete the end of a path and complete it again, a folder at a time.
     * A file the module or the test suite lacks is reported.
     *
     * @magentoDataFixture Magento/Catalog/_files/product_simple.php
     * @magentoDataFixture Acme_Shop::Test/Integration/_files/cart.php
     * @magentoDataFixture closeCarts
     */
    public function testSave(): void
    {
    }

    public static function closeCarts(): void
    {
    }
}
