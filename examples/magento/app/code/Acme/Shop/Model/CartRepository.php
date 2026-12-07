<?php

declare(strict_types=1);

namespace Acme\Shop\Model;

use Acme\Shop\Api\CartRepositoryInterface;
use Acme\Shop\Api\Data\CartInterface;
use Acme\Shop\Model\ResourceModel\Cart as CartResource;
use Magento\Framework\Exception\CouldNotSaveException;
use Magento\Framework\Exception\NoSuchEntityException;
use Psr\Log\LoggerInterface;

class CartRepository implements CartRepositoryInterface
{
    /**
     * Nothing declares CartFactory: Magento generates it into generated/code
     * from Cart, with a create() that returns a new Cart. etc/di.xml gives
     * $logger the Acme\Shop\Model\Logger virtual type.
     *
     * Try: go to the definition of CartFactory, which lands in Cart.
     */
    public function __construct(
        private readonly CartFactory $cartFactory,
        private readonly CartResource $resource,
        private readonly LoggerInterface $logger,
    ) {
    }

    public function getById(int $cartId): CartInterface
    {
        // Try: hover create(), which returns a Cart.
        $cart = $this->cartFactory->create();
        // Try: hover load(), which the resource model inherits from core's
        // AbstractDb.
        $this->resource->load($cart, $cartId);
        if (!$cart->getId()) {
            throw NoSuchEntityException::singleField(CartInterface::CART_ID, $cartId);
        }

        return $cart;
    }

    public function save(CartInterface $cart): CartInterface
    {
        try {
            $this->resource->save($this->model($cart));
        } catch (\Exception $exception) {
            $this->logger->error($exception->getMessage());
            throw new CouldNotSaveException(__('The cart could not be saved.'), $exception);
        }

        return $cart;
    }

    public function delete(CartInterface $cart): bool
    {
        $this->resource->delete($this->model($cart));
        return true;
    }

    /**
     * The resource model saves models, and every cart the service contract
     * hands out is one.
     */
    private function model(CartInterface $cart): Cart
    {
        if (!$cart instanceof Cart) {
            throw new \InvalidArgumentException('Expected a ' . Cart::class . ', got ' . $cart::class . '.');
        }

        return $cart;
    }
}
