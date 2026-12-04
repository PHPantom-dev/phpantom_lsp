<?php

declare(strict_types=1);

namespace Acme\Shop\Block;

use Magento\Framework\View\Element\Template;

/**
 * The block view/frontend/layout/acme_cart_index.xml declares as acme.cart,
 * rendering the template Acme_Shop::cart.phtml.
 */
class Cart extends Template
{
    /**
     * Written without its module, so it is Acme_Shop's.
     *
     * Try: go to the definition of 'cart.phtml', which lands in the module's
     * template and the Acme/luma_child theme's version of it, or complete
     * inside the quotes.
     *
     * @var string
     */
    protected $_template = 'cart.phtml';

    public function getTitle(): string
    {
        return (string) __('Your Cart');
    }

    public function getCheckoutUrl(): string
    {
        // Try: go to the definition of the path, which lands on the action
        // Controller/Cart/Checkout.php, hover it, or complete inside the
        // quotes, which offers core's paths too (checkout/cart/index).
        return $this->getUrl('acme/cart/checkout');
    }
}
