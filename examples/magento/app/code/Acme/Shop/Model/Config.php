<?php

declare(strict_types=1);

namespace Acme\Shop\Model;

use Magento\Framework\App\Config\ScopeConfigInterface;
use Magento\Framework\Module\Manager;
use Magento\Store\Model\ScopeInterface;

/**
 * The module's settings, read from the fields etc/adminhtml/system.xml
 * declares, with the defaults etc/config.xml gives them.
 *
 * Try: on Config, run the "Create service interface for Config" code
 * action, which writes Api/ConfigInterface.php with the public methods and
 * their docblocks, makes Config implement it, and prefers Config for it in
 * etc/di.xml.
 */
class Config
{
    public const XML_PATH_ENABLED = 'acme_shop/checkout/enabled';
    public const XML_PATH_LIMIT = 'acme_shop/checkout/limit';

    /** The channel the module's logger writes to, which etc/di.xml names. */
    public const LOG_CHANNEL = 'acme';

    public function __construct(
        private readonly ScopeConfigInterface $scopeConfig,
        private readonly Manager $moduleManager,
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

    /**
     * The cart's heading, which view/frontend/layout/acme_cart_notes.xml
     * passes to the block's setHeading() as a helper argument.
     */
    public function getHeading(): string
    {
        return (string) __('Shopping Cart');
    }

    public function hasCatalog(): bool
    {
        // Try: go to the definition of the module name, which lands in the
        // registration.php of core's module in vendor/, hover it, which shows
        // its folder, or complete inside the quotes.
        return $this->moduleManager->isEnabled('Magento_Catalog');
    }
}
