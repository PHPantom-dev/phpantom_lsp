<?php

declare(strict_types=1);

namespace Acme\Shop\Model;

use Acme\Shop\Api\CartRepositoryInterface;
use Magento\Customer\Model\Session;
use Magento\Framework\Event\ManagerInterface;

class Checkout
{
    /**
     * Nothing declares Session\Proxy either: Magento generates it as a
     * subclass of Session that builds the real session on first use.
     */
    public function __construct(
        private readonly CartRepositoryInterface $cartRepository,
        private readonly ManagerInterface $eventManager,
        private readonly Session\Proxy $customerSession,
    ) {
    }

    public function checkout(int $cartId): void
    {
        $cart = $this->cartRepository->getById($cartId);
        // Try: complete after $this->customerSession->, which offers the
        // session's methods.
        if ($cart->getCustomerId() === null && $this->customerSession->isLoggedIn()) {
            $cart->setCustomerId((int) $this->customerSession->getCustomerId());
        }

        $cart->setStatus(Cart::STATUS_CHECKED_OUT);
        $this->cartRepository->save($cart);

        // etc/events.xml attaches Observer\Notify to this event.
        $this->eventManager->dispatch('acme_cart_checked_out', ['cart' => $cart]);
    }
}
