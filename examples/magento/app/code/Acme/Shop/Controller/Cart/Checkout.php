<?php

declare(strict_types=1);

namespace Acme\Shop\Controller\Cart;

use Acme\Shop\Model\Checkout as CheckoutService;
use Magento\Framework\App\Action\HttpPostActionInterface;
use Magento\Framework\App\RequestInterface;
use Magento\Framework\Controller\Result\Redirect;
use Magento\Framework\Controller\Result\RedirectFactory;
use Magento\Framework\Exception\NoSuchEntityException;
use Magento\Framework\Message\ManagerInterface;

/**
 * The action behind /acme/cart/checkout, which Block\Cart links to.
 *
 * Try: Find References on the class, which lists Block\Cart's getUrl().
 */
class Checkout implements HttpPostActionInterface
{
    public function __construct(
        private readonly RequestInterface $request,
        private readonly RedirectFactory $redirectFactory,
        private readonly ManagerInterface $messageManager,
        private readonly CheckoutService $checkout,
    ) {
    }

    public function execute(): Redirect
    {
        $redirect = $this->redirectFactory->create();
        try {
            // Try: hover getPostValue(), or go to its definition.
            // RequestInterface lacks it, but app/etc/di.xml prefers core's
            // Request\Http for the interface, and that class has it.
            $this->checkout->checkout((int) $this->request->getPostValue('id'));
            $this->messageManager->addSuccessMessage(__('Thank you for your order.'));
            // Try: go to the definition of the path, which lands on core's
            // Magento\Checkout\Controller\Onepage\Success.
            return $redirect->setPath('checkout/onepage/success');
        } catch (NoSuchEntityException) {
            $this->messageManager->addErrorMessage(__('This cart no longer exists.'));
            return $redirect->setPath('acme/cart');
        }
    }
}
