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
     * Try: the lens above this method says etc/webapi.xml serves it as
     * GET /V1/acme/carts/:cartId, and leads to the route.
     *
     * Try: delete the @return line. Magento builds the route's output from
     * the docblock, so this method and the route in etc/webapi.xml are
     * reported, and the quick fix writes the tag back from the native type.
     *
     * @param int $cartId
     * @return \Acme\Shop\Api\Data\CartInterface
     * @throws NoSuchEntityException
     */
    public function getById(int $cartId): CartInterface;

    /**
     * Try: on save, run the "Add web API route for
     * CartRepositoryInterface::save()" code action, which writes a POST
     * route for it in etc/webapi.xml, guarded by Acme_Shop::carts, and adds
     * the return tag Magento needs to describe it here.
     *
     * @throws CouldNotSaveException
     */
    public function save(CartInterface $cart): CartInterface;

    public function delete(CartInterface $cart): bool;
}
