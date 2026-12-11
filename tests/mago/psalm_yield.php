<?php
// Ported from Mago (MIT OR Apache-2.0)
// crates/analyzer/tests/cases/issue_2944.php. The values Mago checks through
// a member access or a `return` became assertType() calls. See README.md.
namespace MagoPsalmYield;

use function PHPStan\Testing\assertType;

/**
 * @template-covariant T
 *
 * @psalm-yield T
 */
interface Request {}

/**
 * @template-covariant T
 *
 * @implements Request<T>
 */
final readonly class Load implements Request
{
    public function __construct(
        public string $key,
    ) {}
}

final readonly class User
{
    public function __construct(
        public int $id,
    ) {}
}

/** @return Load<User> */
function loadUser(int $id): Load
{
    return new Load((string) $id);
}

/** @return Load<int> */
function countPosts(User $user): Load
{
    return new Load((string) $user->id);
}

/** @return \Generator<int, Load<mixed>, mixed, int> */
function postCount(int $userId): \Generator
{
    $user = yield loadUser($userId);
    assertType('MagoPsalmYield\User', $user); // SKIP T81: `@psalm-yield` is not read

    $count = yield countPosts($user);
    assertType('int', $count); // SKIP T81: `@psalm-yield` is not read

    return $count + 1;
}

/** @return \Generator<string, Load<mixed>, mixed, int> */
function keyedPostCount(int $userId): \Generator
{
    $user = yield 'user' => loadUser($userId);
    assertType('MagoPsalmYield\User', $user); // SKIP T81: `@psalm-yield` is not read

    return $user->id;
}

/** @return \Generator<int, Load<mixed>|string, string, string> */
function mixedYields(int $userId): \Generator
{
    $value = yield 'plain';
    assertType('string', $value);

    $user = yield loadUser($userId);
    assertType('MagoPsalmYield\User', $user); // SKIP T81: `@psalm-yield` is not read

    return $value . $user->id;
}
