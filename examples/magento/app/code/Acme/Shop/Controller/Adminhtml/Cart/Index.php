<?php

declare(strict_types=1);

namespace Acme\Shop\Controller\Adminhtml\Cart;

use Magento\Backend\App\Action;
use Magento\Framework\App\Action\HttpGetActionInterface;
use Magento\Framework\Controller\ResultFactory;
use Magento\Framework\Controller\ResultInterface;

/**
 * The admin action behind /admin/acme_shop/cart/index
 * (etc/adminhtml/routes.xml).
 */
class Index extends Action implements HttpGetActionInterface
{
    /**
     * The ACL resource etc/acl.xml declares. Only an admin role granted it
     * reaches this action.
     *
     * Try: go to the definition of carts, which lands in etc/acl.xml, hover
     * it, which shows its title, or complete inside the quotes.
     */
    public const ADMIN_RESOURCE = 'Acme_Shop::carts';

    public function execute(): ResultInterface
    {
        // Try: hover $page, a Page: the TYPE_* constant picks the result
        // class, and in the admin area Magento_Backend's etc/adminhtml/di.xml
        // makes it the backend's Page, which has setActiveMenu().
        $page = $this->resultFactory->create(ResultFactory::TYPE_PAGE);
        $page->setActiveMenu('Acme_Shop::carts');
        $page->getConfig()->getTitle()->prepend(__('Carts'));

        return $page;
    }

    /**
     * Whether the admin user may delete carts too.
     */
    public function canDelete(): bool
    {
        // Try: go to the definition of carts_delete, find its references,
        // which list etc/webapi.xml too, or complete inside the quotes.
        return $this->_authorization->isAllowed('Acme_Shop::carts_delete');
    }
}
