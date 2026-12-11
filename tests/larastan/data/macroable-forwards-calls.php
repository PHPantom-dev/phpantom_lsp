<?php

namespace MacroableForwardsCalls;

use App\UserResource;
use Illuminate\Cache\Repository as CacheRepository;
use Illuminate\Cache\TaggedCache;
use Illuminate\Database\DatabaseManager;
use Illuminate\Filesystem\FilesystemAdapter;
use Illuminate\Http\Client\Factory as HttpClientFactory;
use Illuminate\Http\Client\Response as HttpClientResponse;
use Illuminate\Process\Factory as ProcessFactory;
use Illuminate\Testing\TestResponse;

use function PHPStan\Testing\assertType;

function test(
    CacheRepository $cacheRepository,
    TaggedCache $taggedCache,
    DatabaseManager $databaseManager,
    FilesystemAdapter $filesystemAdapter,
    HttpClientFactory $httpClientFactory,
    HttpClientResponse $httpClientResponse,
    ProcessFactory $processFactory,
    TestResponse $testResponse,
    UserResource $userResource,
): void {
    assertType('string', $databaseManager->getDriverName());
    assertType('int', $filesystemAdapter->fileSize('file.txt'));
    assertType('Illuminate\Http\Client\PendingRequest', $httpClientFactory->withHeaders([])); // SKIP: a call a class forwards through `__call` is not typed from the class it forwards to
    assertType('string', $httpClientResponse->getProtocolVersion());
    assertType('Illuminate\Process\PendingProcess', $processFactory->path('/tmp')); // SKIP: a call a class forwards through `__call` is not typed from the class it forwards to
    assertType('bool', $testResponse->isOk());

    assertType('Illuminate\Contracts\Cache\Store', $taggedCache->cacheRepositoryMacro());

    assertType('App\UserResource', $userResource->jsonResourceMacro()); // SKIP: a macro returning `$this` is typed as the class it is registered on, not the receiver
    assertType('string', $userResource->getTable());

    assertType('Illuminate\Contracts\Cache\Store', $cacheRepository->cacheRepositoryMacro());
    assertType('*ERROR*', $processFactory->doesNotExist());
}
