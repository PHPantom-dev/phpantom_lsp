<?php

declare(strict_types=1);

namespace Acme\Shop\Model;

use Acme\Shop\Api\CartRepositoryInterface;
// Try: on Session, run the "Create preference for Session in Acme_Shop" code
// action, which writes Model/Session.php extending core's session and
// registers it as the session's preference in etc/di.xml.
use Magento\Customer\Model\Session;
use Magento\Framework\App\ObjectManager;
use Magento\Framework\Event\ManagerInterface;
use Psr\Log\LoggerInterface;

class Checkout
{
    private readonly LoggerInterface $logger;

    /**
     * Nothing declares Session\Proxy either: Magento generates it as a
     * subclass of Session that builds the real session on first use.
     *
     * Try: hover CartRepositoryInterface, which says Magento runs
     * CartRepository for it, the class etc/di.xml prefers. Go to its
     * implementation, which lists CartRepository first.
     *
     * Try: on $eventManager, run the "Give $eventManager through di.xml"
     * code action, which adds an object argument of ManagerInterface to
     * Checkout's arguments in etc/di.xml, for you to point at another class.
     */
    public function __construct(
        private readonly CartRepositoryInterface $cartRepository,
        private readonly ManagerInterface $eventManager,
        private readonly Session\Proxy $customerSession,
        ?LoggerInterface $logger = null,
    ) {
        if ($logger === null) {
            // An optional dependency, fetched from the object manager when a
            // caller predates it, the way core adds one without breaking its
            // subclasses. Logger is the virtual type etc/di.xml declares, so
            // no class has its name. Try: hover $logger, which is core's
            // Monolog, the class the virtual type is of. Go to the definition
            // of Logger, which lands in etc/di.xml, where Find References and
            // a rename reach this line too.
            $logger = ObjectManager::getInstance()->get(Logger::class);
        }
        $this->logger = $logger;
    }

    public function checkout(int $cartId): void
    {
        $cart = $this->cartRepository->getById($cartId);
        // Try: complete after $this->customerSession->, which offers the
        // session's methods.
        if ($cart->getCustomerId() === null && $this->customerSession->isLoggedIn()) {
            $cart->setCustomerId((int) $this->customerSession->getCustomerId());
        }

        // etc/extension_attributes.xml adds gift_note and customer to
        // CartInterface, and Magento generates their getters and setters on
        // CartExtensionInterface. Try: complete after $extension->, hover
        // getGiftNote(), which returns string|null, or go to its definition,
        // which lands in etc/extension_attributes.xml, where Find References
        // on the code lists the getter and the setter.
        $extension = $cart->getExtensionAttributes();
        if ($extension !== null && $extension->getGiftNote() === null) {
            $cart->setExtensionAttributes($extension->setGiftNote(''));
        }

        $cart->setStatus(Cart::STATUS_CHECKED_OUT);
        // Try: on save, run the "Create around plugin for
        // CartRepositoryInterface::save()" code action, which writes
        // Plugin/CartRepositorySavePlugin.php with the parameters Magento
        // passes and registers it in etc/di.xml.
        $this->cartRepository->save($cart);

        // The session answers any method whose name starts with get, set,
        // uns, or has, and throws for any other name. Try: complete after
        // setAcmeLastCartId($cartId)->, which offers the session's methods,
        // since a setter returns the session. hasAcmeLastCartId() is a bool.
        if (!$this->customerSession->hasAcmeLastCartId()) {
            $this->customerSession->setAcmeLastCartId($cartId)->regenerateId();
        }
        $this->logger->info('Cart checked out', ['cart_id' => $cartId]);

        // etc/events.xml attaches Observer\Notify to this event. Try: hover
        // the event name, which lists its observers, or go to its
        // definition, which lands in etc/events.xml. Inside the quotes,
        // completion offers the events core's modules observe too. The
        // "Create observer for acme_cart_checked_out" code action writes an
        // observer in Observer/ and attaches it in etc/events.xml.
        $this->eventManager->dispatch('acme_cart_checked_out', ['cart' => $cart]);
    }
}
