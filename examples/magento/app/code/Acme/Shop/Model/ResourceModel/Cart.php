<?php

declare(strict_types=1);

namespace Acme\Shop\Model\ResourceModel;

use Magento\Framework\Model\ResourceModel\Db\AbstractDb;

class Cart extends AbstractDb
{
    protected function _construct(): void
    {
        // The table etc/db_schema.xml declares, and its primary key.
        $this->_init('acme_cart', 'cart_id');
    }

    /**
     * The IDs of a customer's open carts.
     *
     * @return list<int>
     */
    public function getOpenCartIds(int $customerId): array
    {
        $connection = $this->getConnection();
        $select = $connection->select()
            ->from($this->getMainTable(), ['cart_id'])
            ->where('customer_id = ?', $customerId)
            ->where('status = ?', \Acme\Shop\Model\Cart::STATUS_OPEN);

        return array_map('intval', $connection->fetchCol($select));
    }
}
