<?php

/*
 * This file is part of the Symfony package.
 *
 * (c) Fabien Potencier <fabien@symfony.com>
 *
 * For the full copyright and license information, please view the LICENSE
 * file that was distributed with this source code.
 */

namespace Symfony\Component\DependencyInjection\Loader\Configurator;

use Symfony\Component\Config\Loader\ParamConfigurator;
use Symfony\Component\DependencyInjection\Argument\AbstractArgument;
use Symfony\Component\DependencyInjection\Argument\IteratorArgument;
use Symfony\Component\DependencyInjection\Argument\ServiceLocatorArgument;
use Symfony\Component\DependencyInjection\Argument\TaggedIteratorArgument;
use Symfony\Component\DependencyInjection\ContainerBuilder;
use Symfony\Component\DependencyInjection\Definition;
use Symfony\Component\DependencyInjection\Exception\InvalidArgumentException;
use Symfony\Component\DependencyInjection\Extension\ExtensionInterface;
use Symfony\Component\DependencyInjection\Loader\PhpFileLoader;
use Symfony\Component\DependencyInjection\Loader\UndefinedExtensionHandler;
use Symfony\Component\ExpressionLanguage\Expression;

/**
 * @author Nicolas Grekas <p@tchwork.com>
 */
class ContainerConfigurator extends AbstractConfigurator
{
    public const FACTORY = 'container';

    private array $instanceof;
    private int $anonymousCount = 0;

    public function __construct(
        private ContainerBuilder $container,
        private PhpFileLoader $loader,
        array &$instanceof,
        private string $path,
        private string $file,
        private ?string $env = null,
    ) {}

    final public function extension(string $namespace, array $config, bool $prepend = false): void
    {}

    final public function import(string $resource, ?string $type = null, bool|string $ignoreErrors = false, string|array|null $exclude = null): void
    {}

    final public function parameters(): ParametersConfigurator
    {}

    final public function services(): ServicesConfigurator
    {}

    /**
     * Get the current environment to be able to write conditional configuration.
     */
    final public function env(): ?string
    {}

    final public function withPath(string $path): static
    {}
}

/**
 * Creates a parameter.
 */
function param(string $name): ParamConfigurator
{}

/**
 * Creates a reference to a service.
 */
function service(string $serviceId): ReferenceConfigurator
{}

/**
 * Creates an inline service.
 */
function inline_service(?string $class = null): InlineServiceConfigurator
{}

/**
 * Creates a service locator.
 *
 * @param array<ReferenceConfigurator|InlineServiceConfigurator> $values
 */
function service_locator(array $values): ServiceLocatorArgument
{}

/**
 * Creates a lazy iterator.
 *
 * @param ReferenceConfigurator[] $values
 */
function iterator(array $values): IteratorArgument
{}

/**
 * Creates a lazy iterator by tag name.
 *
 * @param string          $tag            The name of the tag identifying the target services
 * @param string|null     $indexAttribute The name of the attribute that defines the key referencing each service in the tagged collection
 * @param string|string[] $exclude        Services to exclude from the iterator
 * @param bool            $excludeSelf    Whether to automatically exclude the referencing service from the iterator
 */
function tagged_iterator(string $tag, ?string $indexAttribute = null, string|array|null $exclude = [], bool|string|null $excludeSelf = true, ...$_): TaggedIteratorArgument
{}

/**
 * Creates a service locator by tag name.
 *
 * @param string          $tag            The name of the tag identifying the target services
 * @param string|null     $indexAttribute The name of the attribute that defines the key referencing each service in the tagged collection
 * @param string|string[] $exclude        Services to exclude from the iterator
 * @param bool            $excludeSelf    Whether to automatically exclude the referencing service from the iterator
 */
function tagged_locator(string $tag, ?string $indexAttribute = null, string|array|null $exclude = [], bool|string|null $excludeSelf = true, ...$_): ServiceLocatorArgument
{}

/**
 * Creates an expression.
 */
function expr(string $expression): ExpressionConfigurator
{}

/**
 * Creates an abstract argument.
 */
function abstract_arg(string $description): AbstractArgument
{}

/**
 * Creates an environment variable reference.
 */
function env(string $name): EnvConfigurator
{}

/**
 * Creates a closure service reference.
 */
function service_closure(string $serviceId): ClosureReferenceConfigurator
{}

/**
 * Creates a closure.
 */
function closure(string|array|\Closure|ReferenceConfigurator|Expression $callable): InlineServiceConfigurator
{}
