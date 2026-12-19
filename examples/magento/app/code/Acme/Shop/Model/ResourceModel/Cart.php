<?php

declare(strict_types=1);

namespace Acme\Shop\Model\ResourceModel;

use Magento\Framework\Model\ResourceModel\Db\AbstractDb;

class Cart extends AbstractDb
{
    protected function _construct(): void
    {
        // The table etc/db_schema.xml declares, and its primary key.
        // Try: go to the definition of acme_cart or cart_id, which land in
        // etc/db_schema.xml, hover them, which shows the table's columns and
        // the column's type, or complete inside the quotes.
        $this->_init('acme_cart', 'cart_id');
    }

    /**
     * The quote table's name, with the installation's table prefix.
     */
    public function getQuoteTable(): string
    {
        // Try: go to the definition of quote, which lands in Magento_Quote's
        // etc/db_schema.xml in vendor/, or complete inside the quotes.
        return $this->getTable('quote');
    }

    /**
     * The IDs of a customer's open carts.
     *
     * @return list<int>
     */
    public function getOpenCartIds(int $customerId): array
    {
        $connection = $this->getConnection();
        // Try: hover $select, or complete after the last where(): the chain
        // keeps Magento's Select, though core declares from() and where() to
        // return Zend_Db_Select, the class it extends.
        $select = $connection->select()
            ->from($this->getMainTable(), ['cart_id'])
            ->where('customer_id = ?', $customerId)
            ->where('status = ?', \Acme\Shop\Model\Cart::STATUS_OPEN);

        return array_map('intval', $connection->fetchCol($select));
    }
}
