<?php

declare(strict_types=1);

namespace Acme\Shop\Model\ResourceModel\Cart;

use Acme\Shop\Model\Cart;
use Acme\Shop\Model\ResourceModel\Cart as CartResource;
use Magento\Framework\Model\ResourceModel\Db\Collection\AbstractCollection;

class Collection extends AbstractCollection
{
    protected $_idFieldName = 'cart_id';

    protected function _construct(): void
    {
        $this->_init(Cart::class, CartResource::class);
    }

    /**
     * @return $this
     */
    public function addOpenFilter(): self
    {
        $this->addFieldToFilter('status', Cart::STATUS_OPEN);
        return $this;
    }
}
