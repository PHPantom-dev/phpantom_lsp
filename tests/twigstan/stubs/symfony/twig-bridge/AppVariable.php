<?php

/*
 * This file is part of the Symfony package.
 *
 * (c) Fabien Potencier <fabien@symfony.com>
 *
 * For the full copyright and license information, please view the LICENSE
 * file that was distributed with this source code.
 */

namespace Symfony\Bridge\Twig;

use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpFoundation\RequestStack;
use Symfony\Component\HttpFoundation\Session\FlashBagAwareSessionInterface;
use Symfony\Component\HttpFoundation\Session\SessionInterface;
use Symfony\Component\Security\Core\Authentication\Token\Storage\TokenStorageInterface;
use Symfony\Component\Security\Core\Authentication\Token\TokenInterface;
use Symfony\Component\Security\Core\User\UserInterface;
use Symfony\Component\Translation\LocaleSwitcher;

/**
 * Exposes some Symfony parameters and services as an "app" global variable.
 *
 * @author Fabien Potencier <fabien@symfony.com>
 */
class AppVariable
{
    private TokenStorageInterface $tokenStorage;
    private RequestStack $requestStack;
    private string $environment;
    private bool $debug;
    private LocaleSwitcher $localeSwitcher;
    private array $enabledLocales;

    public function setTokenStorage(TokenStorageInterface $tokenStorage): void
    {}

    public function setRequestStack(RequestStack $requestStack): void
    {}

    public function setEnvironment(string $environment): void
    {}

    public function setDebug(bool $debug): void
    {}

    public function setLocaleSwitcher(LocaleSwitcher $localeSwitcher): void
    {}

    public function setEnabledLocales(array $enabledLocales): void
    {}

    /**
     * Returns the current token.
     *
     * @throws \RuntimeException When the TokenStorage is not available
     */
    public function getToken(): ?TokenInterface
    {}

    /**
     * Returns the current user.
     *
     * @see TokenInterface::getUser()
     */
    public function getUser(): ?UserInterface
    {}

    /**
     * Returns the current request.
     */
    public function getRequest(): ?Request
    {}

    /**
     * Returns the current session.
     */
    public function getSession(): ?SessionInterface
    {}

    /**
     * Returns the current app environment.
     */
    public function getEnvironment(): string
    {}

    /**
     * Returns the current app debug mode.
     */
    public function getDebug(): bool
    {}

    public function getLocale(): string
    {}

    public function getEnabled_locales(): array
    {}

    /**
     * Returns some or all the existing flash messages:
     *  * getFlashes() returns all the flash messages
     *  * getFlashes('notice') returns a simple array with flash messages of that type
     *  * getFlashes(['notice', 'error']) returns a nested array of type => messages.
     */
    public function getFlashes(string|array|null $types = null): array
    {}

    public function getCurrent_route(): ?string
    {}

    /**
     * @return array<string, mixed>
     */
    public function getCurrent_route_parameters(): array
    {}
}
