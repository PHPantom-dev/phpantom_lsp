<?php

namespace Illuminate\Support;

use ArrayAccess;
use ArrayObject;
use Illuminate\Support\Traits\Macroable;

class Optional implements ArrayAccess
{
    use Macroable {
        __call as macroCall;
    }

    /**
     * Create a new optional instance.
     *
     * @param  mixed  $value  The underlying object.
     */
    public function __construct(protected $value)
    {}

    /**
     * Dynamically access a property on the underlying object.
     *
     * @param  string  $key
     * @return mixed
     */
    public function __get($key)
    {}

    /**
     * Dynamically check a property exists on the underlying object.
     *
     * @param  mixed  $name
     * @return bool
     */
    public function __isset($name)
    {}

    /**
     * Determine if an item exists at an offset.
     *
     * @param  mixed  $offset
     */
    public function offsetExists($offset): bool
    {}

    /**
     * Get an item at a given offset.
     *
     * @param  mixed  $offset
     */
    public function offsetGet($offset): mixed
    {}

    /**
     * Set the item at a given offset.
     *
     * @param  mixed  $offset
     * @param  mixed  $value
     */
    public function offsetSet($offset, $value): void
    {}

    /**
     * Unset the item at a given offset.
     *
     * @param  mixed  $offset
     */
    public function offsetUnset($offset): void
    {}

    /**
     * Dynamically pass a method to the underlying object.
     *
     * @param  string  $method
     * @param  array  $parameters
     * @return mixed
     */
    public function __call($method, $parameters)
    {}
}
