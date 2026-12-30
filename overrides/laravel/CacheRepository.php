<?php

namespace Illuminate\Cache;

/**
 * `__call()` forwards to the store, and the class names only the `Store`
 * contract, which leaves out the locks the bundled drivers provide.
 *
 * @mixin \Illuminate\Contracts\Cache\LockProvider
 */
class Repository
{
}
