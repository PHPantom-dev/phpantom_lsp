<?php

declare(strict_types=1);

namespace Acme\Shop\Cron;

use Acme\Shop\Api\CartRepositoryInterface;
use Acme\Shop\Model\ResourceModel\Cart\CollectionFactory;
use Psr\Log\LoggerInterface;

/**
 * Runs nightly as the acme_purge_carts job (etc/crontab.xml).
 *
 * Try: Find References on execute() lists the job in etc/crontab.xml.
 *
 * Try: make execute() protected. The job in etc/crontab.xml is reported,
 * since Magento cannot call it, and its "Make PurgeCarts::execute()
 * public" quick fix makes it public again.
 */
class PurgeCarts
{
    public function __construct(
        private readonly LoggerInterface $logger,
        private readonly CollectionFactory $collectionFactory,
        private readonly CartRepositoryInterface $cartRepository,
    ) {
    }

    public function execute(): void
    {
        $this->logger->info('Purging abandoned carts');
        foreach ($this->collectionFactory->create()->addOpenFilter() as $cart) {
            // Try: hover $cart, or complete after $cart->. The collection's
            // iterator says nothing of its items. Magento writes the @var
            // that types them in a plain comment as often as in a docblock,
            // and either makes $cart the Cart the collection holds.
            /* @var $cart \Acme\Shop\Model\Cart */
            if ($cart->getCustomerId() === null) {
                $this->cartRepository->delete($cart);
            }
        }
    }
}
