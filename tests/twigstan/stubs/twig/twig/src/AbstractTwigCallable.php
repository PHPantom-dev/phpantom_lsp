<?php

/*
 * This file is part of Twig.
 *
 * (c) Fabien Potencier
 *
 * For the full copyright and license information, please view the LICENSE
 * file that was distributed with this source code.
 */

namespace Twig;

/**
 * @author Fabien Potencier <fabien@symfony.com>
 */
abstract class AbstractTwigCallable implements TwigCallableInterface
{
    protected $options;

    private $name;
    private $dynamicName;
    private $callable;
    private $arguments;

    public function __construct(string $name, $callable = null, array $options = [])
    {}

    public function __toString(): string
    {}

    public function getName(): string
    {}

    public function getDynamicName(): string
    {}

    /**
     * @return callable|array{class-string, string}|null
     */
    public function getCallable()
    {}

    public function getNodeClass(): string
    {}

    public function needsCharset(): bool
    {}

    public function needsEnvironment(): bool
    {}

    public function needsContext(): bool
    {}

    public function needsIsSandboxed(): bool
    {}

    public function isAlwaysAllowedInSandbox(): bool
    {}

    /**
     * @return static
     */
    public function withDynamicArguments(string $name, string $dynamicName, array $arguments): self
    {}

    /**
     * @deprecated since Twig 3.12, use withDynamicArguments() instead
     */
    public function setArguments(array $arguments): void
    {}

    public function getArguments(): array
    {}

    public function isVariadic(): bool
    {}

    public function isDeprecated(): bool
    {}

    public function triggerDeprecation(?string $file = null, ?int $line = null): void
    {}

    /**
     * @deprecated since Twig 3.15
     */
    public function getDeprecatingPackage(): string
    {}

    /**
     * @deprecated since Twig 3.15
     */
    public function getDeprecatedVersion(): string
    {}

    /**
     * @deprecated since Twig 3.15
     */
    public function getAlternative(): ?string
    {}

    public function getMinimalNumberOfRequiredArguments(): int
    {}
}
