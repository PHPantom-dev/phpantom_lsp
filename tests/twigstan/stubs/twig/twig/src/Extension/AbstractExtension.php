<?php

/*
 * This file is part of Twig.
 *
 * (c) Fabien Potencier
 *
 * For the full copyright and license information, please view the LICENSE
 * file that was distributed with this source code.
 */

namespace Twig\Extension;

abstract class AbstractExtension implements LastModifiedExtensionInterface
{
    public function getTokenParsers()
    {}

    public function getNodeVisitors()
    {}

    public function getFilters()
    {}

    public function getTests()
    {}

    public function getFunctions()
    {}

    public function getOperators()
    {}

    public function getExpressionParsers(): array
    {}

    public function getLastModified(): int
    {}
}
