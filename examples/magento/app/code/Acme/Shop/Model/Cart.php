<?php

declare(strict_types=1);

namespace Acme\Shop\Model;

use Acme\Shop\Api\Data\CartExtensionInterface;
use Acme\Shop\Api\Data\CartInterface;
use Acme\Shop\Model\ResourceModel\Cart as CartResource;
use Magento\Framework\Model\AbstractExtensibleModel;

class Cart extends AbstractExtensibleModel implements CartInterface
{
    public const STATUS_OPEN = 'open';
    public const STATUS_CHECKED_OUT = 'checked_out';

    protected $_eventPrefix = 'acme_cart';

    protected function _construct(): void
    {
        $this->_init(CartResource::class);
    }

    public function getCustomerId(): ?int
    {
        $customerId = $this->getData(self::CUSTOMER_ID);
        return $customerId === null ? null : (int) $customerId;
    }

    public function setCustomerId(?int $customerId): CartInterface
    {
        return $this->setData(self::CUSTOMER_ID, $customerId);
    }

    public function getStatus(): string
    {
        return (string) ($this->getData(self::STATUS) ?? self::STATUS_OPEN);
    }

    public function setStatus(string $status): CartInterface
    {
        return $this->setData(self::STATUS, $status);
    }

    public function getExtensionAttributes(): ?CartExtensionInterface
    {
        // The extension attributes factory builds the class Magento generates
        // for this model's interface.
        /** @var CartExtensionInterface|null $attributes */
        $attributes = $this->_getExtensionAttributes();
        return $attributes;
    }

    public function setExtensionAttributes(CartExtensionInterface $extensionAttributes): CartInterface
    {
        return $this->_setExtensionAttributes($extensionAttributes);
    }
}
