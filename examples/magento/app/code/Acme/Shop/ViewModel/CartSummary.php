<?php

declare(strict_types=1);

namespace Acme\Shop\ViewModel;

use Acme\Shop\Model\Config;
use Magento\Framework\View\Element\Block\ArgumentInterface;

/**
 * The view model view/frontend/layout/acme_cart_index.xml gives the
 * acme.cart block as its view_model argument.
 */
class CartSummary implements ArgumentInterface
{
    public function __construct(
        private readonly Config $config,
    ) {
    }

    public function getLimit(): int
    {
        return $this->config->getLimit();
    }
}
