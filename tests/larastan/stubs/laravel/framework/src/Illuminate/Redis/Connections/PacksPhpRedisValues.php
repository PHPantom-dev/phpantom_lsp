<?php

namespace Illuminate\Redis\Connections;

use Redis;
use RuntimeException;
use UnexpectedValueException;

trait PacksPhpRedisValues
{
    /**
     * Indicates if Redis supports packing.
     *
     * @var bool|null
     */
    protected $supportsPacking;

    /**
     * Indicates if Redis supports LZF compression.
     *
     * @var bool|null
     */
    protected $supportsLzf;

    /**
     * Indicates if Redis supports Zstd compression.
     *
     * @var bool|null
     */
    protected $supportsZstd;

    /**
     * Prepares the given values to be used with the `eval` command, including serialization and compression.
     *
     * @param  array<int|string,string>  $values
     * @return array<int|string,string>
     *
     * @throws \RuntimeException
     * @throws \UnexpectedValueException
     */
    public function pack(array $values): array
    {}

    /**
     * Execute the given callback without serialization or compression when applicable.
     *
     * @template TReturn
     *
     * @param  (callable(): TReturn)  $callback
     * @return TReturn
     */
    public function withoutSerializationOrCompression(callable $callback)
    {}

    /**
     * Determine if serialization is enabled.
     */
    public function serialized(): bool
    {}

    /**
     * Determine if compression is enabled.
     */
    public function compressed(): bool
    {}

    /**
     * Determine if LZF compression is enabled.
     */
    public function lzfCompressed(): bool
    {}

    /**
     * Determine if ZSTD compression is enabled.
     */
    public function zstdCompressed(): bool
    {}

    /**
     * Determine if LZ4 compression is enabled.
     */
    public function lz4Compressed(): bool
    {}

    /**
     * Determine if the current PhpRedis extension version supports packing.
     */
    protected function supportsPacking(): bool
    {}

    /**
     * Determine if the current PhpRedis extension version supports LZF compression.
     */
    protected function supportsLzf(): bool
    {}

    /**
     * Determine if the current PhpRedis extension version supports Zstd compression.
     */
    protected function supportsZstd(): bool
    {}

    /**
     * Determine if the PhpRedis extension version is at least the given version.
     */
    protected function phpRedisVersionAtLeast(string $version): bool
    {}
}
