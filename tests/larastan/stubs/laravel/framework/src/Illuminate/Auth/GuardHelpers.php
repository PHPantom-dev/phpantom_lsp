<?php

namespace Illuminate\Auth;

use Illuminate\Contracts\Auth\Authenticatable as AuthenticatableContract;
use Illuminate\Contracts\Auth\UserProvider;

/**
 * These methods are typically the same across all guards.
 */
trait GuardHelpers
{
    /**
     * The currently authenticated user.
     *
     * @var \Illuminate\Contracts\Auth\Authenticatable|null
     */
    protected $user;

    /**
     * The user provider implementation.
     *
     * @var \Illuminate\Contracts\Auth\UserProvider
     */
    protected $provider;

    /**
     * Determine if the current user is authenticated. If not, throw an exception.
     *
     * @return \Illuminate\Contracts\Auth\Authenticatable
     *
     * @throws \Illuminate\Auth\AuthenticationException
     */
    public function authenticate()
    {}

    /**
     * Determine if the guard has a user instance.
     *
     * @return bool
     */
    public function hasUser()
    {}

    /**
     * Determine if the current user is authenticated.
     *
     * @return bool
     */
    public function check()
    {}

    /**
     * Determine if the current user is a guest.
     *
     * @return bool
     */
    public function guest()
    {}

    /**
     * Get the ID for the currently authenticated user.
     *
     * @return int|string|null
     */
    public function id()
    {}

    /**
     * Set the current user.
     *
     * @return $this
     */
    public function setUser(AuthenticatableContract $user)
    {}

    /**
     * Forget the current user.
     *
     * @return $this
     */
    public function forgetUser()
    {}

    /**
     * Get the user provider used by the guard.
     *
     * @return \Illuminate\Contracts\Auth\UserProvider
     */
    public function getProvider()
    {}

    /**
     * Set the user provider used by the guard.
     *
     * @return void
     */
    public function setProvider(UserProvider $provider)
    {}
}
