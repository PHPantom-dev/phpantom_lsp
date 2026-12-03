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
    public function getTitle(): string
    {
        return (string) __('Your Cart');
    }

    public function getCheckoutUrl(): string
    {
        return $this->getUrl('acme/cart/checkout');
    }
}
