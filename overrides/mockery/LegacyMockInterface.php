<?php

namespace Mockery;

interface LegacyMockInterface
{
    /**
     * Declared `self`, but the mock builds a verification director, which
     * is what carries `->with()`, `->once()` and the rest of the chain.
     *
     * @return \Mockery\VerificationDirector
     */
    public function shouldHaveBeenCalled();

    /**
     * Called with no method name, the mock returns a message for the
     * `shouldHaveReceived()->methodName()` shorthand.
     *
     * @return \Mockery\VerificationDirector|\Mockery\HigherOrderMessage
     */
    public function shouldHaveReceived($method = null, $args = null);
}
