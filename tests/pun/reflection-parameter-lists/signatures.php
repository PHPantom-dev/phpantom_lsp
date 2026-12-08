<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/reflection-parameter-lists/signatures.php. See README.md.

declare(strict_types=1);

namespace ReflectionParameterLists;


final class Signature
{
    /** @return list<string> */
    public function names(\ReflectionMethod $method): array
    {
        return array_map(static fn (\ReflectionParameter $parameter): string => $parameter->getName(), $method->getParameters());
    }

    public function dumps(\ReflectionMethod $method, \ReflectionFunction $function, \ReflectionClass $class): void
    {
        assertType('list<ReflectionParameter>', $method->getParameters());
        assertType('list<ReflectionParameter>', $function->getParameters());
        assertType('list<class-string>', $class->getInterfaceNames());
    }
}
