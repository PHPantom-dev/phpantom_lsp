<?php

declare(strict_types=1);

namespace Acme\Shop\Cron;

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
    ) {
    }

    public function execute(): void
    {
        $this->logger->info('Purging abandoned carts');
    }
}
