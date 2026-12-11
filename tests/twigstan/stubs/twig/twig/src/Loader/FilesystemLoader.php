<?php

/*
 * This file is part of Twig.
 *
 * (c) Fabien Potencier
 *
 * For the full copyright and license information, please view the LICENSE
 * file that was distributed with this source code.
 */

namespace Twig\Loader;

use Twig\Error\LoaderError;
use Twig\Source;

/**
 * Loads template from the filesystem.
 *
 * @author Fabien Potencier <fabien@symfony.com>
 */
class FilesystemLoader implements LoaderInterface
{
    /** Identifier of the main namespace. */
    public const MAIN_NAMESPACE = '__main__';

    /**
     * @var array<string, list<string>>
     */
    protected $paths = [];
    protected $cache = [];
    protected $errorCache = [];

    private $rootPath;

    /**
     * @param string|string[] $paths    A path or an array of paths where to look for templates
     * @param string|null     $rootPath The root path common to all relative paths (null for getcwd())
     */
    public function __construct($paths = [], ?string $rootPath = null)
    {}

    /**
     * Returns the paths to the templates.
     *
     * @return list<string>
     */
    public function getPaths(string $namespace = self::MAIN_NAMESPACE): array
    {}

    /**
     * Returns the path namespaces.
     *
     * The main namespace is always defined.
     *
     * @return list<string>
     */
    public function getNamespaces(): array
    {}

    /**
     * @param string|string[] $paths A path or an array of paths where to look for templates
     */
    public function setPaths($paths, string $namespace = self::MAIN_NAMESPACE): void
    {}

    /**
     * @param bool $check Whether to check that the directory exists; pass false when the caller already checked it
     *
     * @throws LoaderError
     */
    public function addPath(string $path, string $namespace = self::MAIN_NAMESPACE/* , bool $check = true */): void
    {}

    /**
     * @param bool $check Whether to check that the directory exists; pass false when the caller already checked it
     *
     * @throws LoaderError
     */
    public function prependPath(string $path, string $namespace = self::MAIN_NAMESPACE/* , bool $check = true */): void
    {}

    public function getSourceContext(string $name): Source
    {}

    public function getCacheKey(string $name): string
    {}

    /**
     * @return bool
     */
    public function exists(string $name)
    {}

    public function isFresh(string $name, int $time): bool
    {}

    /**
     * @return string|null
     */
    protected function findTemplate(string $name, bool $throw = true)
    {}

    private function normalizeName(string $name): string
    {}

    private function parseName(string $name, string $default = self::MAIN_NAMESPACE): array
    {}

    private function validateName(string $name, string $originalName): void
    {}

    private function isAbsolutePath(string $file): bool
    {}
}
