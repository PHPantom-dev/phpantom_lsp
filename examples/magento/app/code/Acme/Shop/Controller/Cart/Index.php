<?php

declare(strict_types=1);

namespace Acme\Shop\Controller\Cart;

use Magento\Framework\App\Action\HttpGetActionInterface;
use Magento\Framework\View\Result\Page;
use Magento\Framework\View\Result\PageFactory;

/**
 * The action behind /acme/cart/index (and /acme/cart): etc/frontend/routes.xml
 * maps the front name acme to this module. Its page loads the layout handle
 * acme_cart_index, which view/frontend/layout/acme_cart_index.xml fills.
 */
class Index implements HttpGetActionInterface
{
    public function __construct(
        private readonly PageFactory $pageFactory,
    ) {
    }

    public function execute(): Page
    {
        $page = $this->pageFactory->create();
        $page->getConfig()->getTitle()->set(__('Your Cart'));

        // Try: hover $heading. Magento_Theme's default.xml declares
        // page.main.title as core's Title block, so setPageTitle() is known.
        // Go to the definition of 'page.main.title', which lands there, or
        // complete inside the quotes.
        $heading = $page->getLayout()->getBlock('page.main.title');
        if ($heading !== false) {
            $heading->setPageTitle((string) __('Your Cart'));
        }

        return $page;
    }
}
