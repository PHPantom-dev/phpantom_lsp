<?php

declare(strict_types=1);

namespace Acme\Shop\Api\Data;

use Magento\Framework\Api\ExtensibleDataInterface;

/**
 * A shopper's cart, as the service contract exposes it.
 */
interface CartInterface extends ExtensibleDataInterface
{
    public const CART_ID = 'cart_id';
    public const CUSTOMER_ID = 'customer_id';
    public const STATUS = 'status';

    /**
     * @return int|null
     */
    public function getId();

    /**
     * @return int|null
     */
    public function getCustomerId(): ?int;

    /**
     * @return $this
     */
    public function setCustomerId(?int $customerId): self;

    /**
     * @return string
     */
    public function getStatus(): string;

    /**
     * @return $this
     */
    public function setStatus(string $status): self;

    /**
     * Magento generates CartExtensionInterface from etc/extension_attributes.xml.
     *
     * @return \Acme\Shop\Api\Data\CartExtensionInterface|null
     */
    public function getExtensionAttributes(): ?CartExtensionInterface;

    /**
     * @return $this
     */
    public function setExtensionAttributes(CartExtensionInterface $extensionAttributes): self;
}
