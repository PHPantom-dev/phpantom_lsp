<?php

declare(strict_types=1);

namespace Acme\Shop\Plugin;

use Acme\Shop\Model\Config;
use Magento\Catalog\Model\Product;
use Magento\Framework\Exception\LocalizedException;
use Magento\Quote\Model\Quote;

/**
 * Registered on Magento\Quote\Model\Quote in etc/di.xml. Magento calls
 * beforeAddProduct() before Quote::addProduct(), with the quote first and
 * then addProduct()'s own arguments. Returning null leaves those
 * arguments as they were.
 *
 * Try: go to the definition of beforeAddProduct, which lands on the
 * addProduct() it intercepts in core's Quote. Find References there lists
 * this method, and so does the lens above addProduct().
 */
class CartLimit
{
    public function __construct(
        private readonly Config $config,
    ) {
    }

    /**
     * @param mixed $request
     * @throws LocalizedException
     */
    public function beforeAddProduct(Quote $subject, Product $product, $request = null): null
    {
        // Try: go to the definition of getItemsCount(), which lands in core's
        // Quote.
        $limit = $this->config->getLimit();
        if ($this->config->isEnabled() && $limit > 0 && $subject->getItemsCount() >= $limit) {
            throw new LocalizedException(__('A cart holds at most %1 items.', $limit));
        }

        return null;
    }
}
