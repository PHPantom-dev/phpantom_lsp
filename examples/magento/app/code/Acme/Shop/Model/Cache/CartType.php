<?php

declare(strict_types=1);

namespace Acme\Shop\Model\Cache;

use Magento\Framework\App\Cache\Type\FrontendPool;
use Magento\Framework\Cache\Frontend\Decorator\TagScope;

/**
 * The cache type etc/cache.xml declares, which the cache management page
 * lists as Acme Carts.
 */
class CartType extends TagScope
{
    public const TYPE_IDENTIFIER = 'acme_cart';

    public const CACHE_TAG = 'ACME_CART';

    public function __construct(FrontendPool $cacheFrontendPool)
    {
        parent::__construct($cacheFrontendPool->get(self::TYPE_IDENTIFIER), self::CACHE_TAG);
    }
}
