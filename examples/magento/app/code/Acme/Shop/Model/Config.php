<?php

declare(strict_types=1);

namespace Acme\Shop\Model;

use Magento\Framework\App\Config\ScopeConfigInterface;
use Magento\Store\Model\ScopeInterface;

/**
 * The module's settings, read from the fields etc/adminhtml/system.xml
 * declares, with the defaults etc/config.xml gives them.
 */
class Config
{
    public const XML_PATH_ENABLED = 'acme_shop/checkout/enabled';
    public const XML_PATH_LIMIT = 'acme_shop/checkout/limit';

    public function __construct(
        private readonly ScopeConfigInterface $scopeConfig,
    ) {
    }

    public function isEnabled(): bool
    {
        // Try: complete after $this->scopeConfig->.
        return $this->scopeConfig->isSetFlag(self::XML_PATH_ENABLED, ScopeInterface::SCOPE_STORE);
    }

    public function getLimit(): int
    {
        // Try: hover the path, which shows the admin field's label and its
        // default, go to its definition, which lands in etc/adminhtml/system.xml
        // and etc/config.xml, or complete inside the quotes, which offers
        // core's paths too (general/locale/code).
        return (int) $this->scopeConfig->getValue('acme_shop/checkout/limit', ScopeInterface::SCOPE_STORE);
    }
}
