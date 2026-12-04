<?php

declare(strict_types=1);

namespace Acme\Shop\Observer;

use Acme\Shop\Api\Data\CartInterface;
use Magento\Framework\Event\Observer;
use Magento\Framework\Event\ObserverInterface;
use Psr\Log\LoggerInterface;

/**
 * Observes acme_cart_checked_out (etc/events.xml). etc/di.xml gives $logger
 * the Acme\Shop\Model\Logger virtual type.
 *
 * Try: the lens above the class goes to the dispatch() in Model/Checkout.php.
 */
class Notify implements ObserverInterface
{
    public function __construct(
        private readonly LoggerInterface $logger,
    ) {
    }

    public function execute(Observer $observer): void
    {
        // Model\Checkout dispatches the event with a 'cart' key.
        $cart = $observer->getEvent()->getData('cart');
        if ($cart instanceof CartInterface) {
            $this->logger->info('Cart checked out', ['cart_id' => $cart->getId()]);
        }
    }
}
