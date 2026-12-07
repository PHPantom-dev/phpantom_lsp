<?php

/**
 * A cart for the tests that name this fixture
 * (`@magentoDataFixture Acme_Shop::Test/Integration/_files/cart.php`).
 */

declare(strict_types=1);

use Acme\Shop\Api\CartRepositoryInterface;
use Acme\Shop\Model\Cart;
use Magento\Framework\App\ObjectManager;

$objectManager = ObjectManager::getInstance();
$cart = $objectManager->create(Cart::class);
$cart->setCustomerId(1);
$cart->setStatus('open');
$objectManager->get(CartRepositoryInterface::class)->save($cart);
