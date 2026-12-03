<?php

declare(strict_types=1);

namespace Acme\Shop\Api;

use Acme\Shop\Api\Data\CartInterface;
use Magento\Framework\Exception\CouldNotSaveException;
use Magento\Framework\Exception\NoSuchEntityException;

/**
 * The service contract for carts. etc/di.xml prefers Model\CartRepository.
 */
interface CartRepositoryInterface
{
    /**
     * @throws NoSuchEntityException
     */
    public function getById(int $cartId): CartInterface;

    /**
     * @throws CouldNotSaveException
     */
    public function save(CartInterface $cart): CartInterface;

    public function delete(CartInterface $cart): bool;
}
