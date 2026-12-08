<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/exception-codes/codes.php. See README.md.

declare(strict_types=1);

namespace ExceptionCodes;

use Exception;
use PDOException;
use RuntimeException;
use Throwable;


final class InvalidConfigurationException extends Exception
{
    public static function withContext(string $context, self $previous): self
    {
        return new self(
            sprintf('%s: %s', $context, $previous->getMessage()),
            $previous->getCode(),
            $previous,
        );
    }
}

class DomainFailure extends RuntimeException
{
}

final class QueryFailure extends PDOException
{
}

function takesInt(int $code): int
{
    return $code;
}

function codes(
    InvalidConfigurationException $final,
    DomainFailure $domain,
    \LogicException $logic,
    Exception $exception,
    RuntimeException $runtime,
    PDOException $pdo,
    QueryFailure $query,
    Throwable $throwable,
    \Error $error,
    DomainFailure|QueryFailure $either,
): void {
    assertType('int', $final->getCode());
    assertType('int', $domain->getCode());
    assertType('int', $logic->getCode());
    assertType('(int|string)', $exception->getCode());
    assertType('(int|string)', $runtime->getCode());
    assertType('(int|string)', $pdo->getCode());
    assertType('(int|string)', $query->getCode());
    assertType('(int|string)', $throwable->getCode());
    assertType('int', $error->getCode());
    assertType('(int|string)', $either->getCode());
    takesInt($exception->getCode());
    takesInt($pdo->getCode());
}
