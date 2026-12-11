<?php

/**
 * Copy framework classes out of a Composer install as stubs: every
 * declaration and docblock kept, every function body emptied.
 *
 * The PHPStan extension fixture projects (`tests/phpstan_symfony/`,
 * `tests/phpstan_doctrine/`) carry the slice of Symfony and Doctrine their
 * fixtures touch this way, so the fixtures measure what the framework
 * itself declares without a `composer install` in the test run.
 *
 * Usage:
 *   php scripts/extract-framework-stubs.php [--installed] <vendor-dir> <out-dir> <class-list-file>
 *
 * The class list names one class, interface, or trait per line (`#` starts
 * a comment). Their parents, interfaces, and traits are copied as well,
 * except for a class that cannot be loaded because one of them is not
 * installed. A line `file: <path>` names a file by its path under the
 * vendor directory instead, for the functions a package declares outside
 * any class (Laravel's `helpers.php`). A line `keep: <class>` names a class
 * whose file is copied whole, bodies included, for what a method's body
 * declares (the filters a Twig extension's `getFilters()` returns).
 * Each file lands at `<out-dir>/<package>/<path inside the package>`, and
 * each package's license file beside its copies. With `--installed`, the
 * copies are the project's vendor directory: `<out-dir>/composer/installed.json`
 * lists the packages copied from, as Composer installed them, so they are
 * indexed as installed packages rather than as the project's own code.
 */

$args = array_slice($argv, 1);
$installed = $args !== [] && $args[0] === '--installed';
if ($installed) {
    array_shift($args);
}
if (count($args) !== 3) {
    fwrite(STDERR, "usage: php {$argv[0]} [--installed] <vendor-dir> <out-dir> <class-list-file>\n");
    exit(1);
}

[$vendorDir, $outDir, $listFile] = $args;
$vendorDir = (string) realpath($vendorDir);
$loader = require $vendorDir . '/autoload.php';

$queue = [];
$files = [];
$keep = [];
foreach (file($listFile, FILE_IGNORE_NEW_LINES) as $line) {
    $line = trim((string) preg_replace('/#.*/', '', $line));
    if (str_starts_with($line, 'file:')) {
        $file = realpath($vendorDir . '/' . trim(substr($line, 5)));
        if ($file === false) {
            fwrite(STDERR, "not found: $line\n");
            continue;
        }
        $files[$file] = true;
    } elseif (str_starts_with($line, 'keep:')) {
        $name = ltrim(trim(substr($line, 5)), '\\');
        $keep[strtolower($name)] = true;
        $queue[] = $name;
    } elseif ($line !== '') {
        $queue[] = ltrim($line, '\\');
    }
}

$seen = [];
while ($queue !== []) {
    $name = array_shift($queue);
    if (isset($seen[strtolower($name)])) {
        continue;
    }
    $seen[strtolower($name)] = true;
    try {
        if (!class_exists($name) && !interface_exists($name) && !trait_exists($name)) {
            fwrite(STDERR, "not found: $name\n");
            continue;
        }
    } catch (Throwable $e) {
        // A class whose parent is not installed (a test case extending
        // PHPUnit's) is copied on its own.
        $file = $loader->findFile($name);
        if ($file === false) {
            fwrite(STDERR, "cannot load $name: {$e->getMessage()}\n");
            continue;
        }
        $files[(string) realpath($file)] = true;
        fwrite(STDERR, "copied without its ancestors: $name\n");
        continue;
    }
    $class = new ReflectionClass($name);
    $file = $class->getFileName();
    if ($file === false || !str_starts_with($file, $vendorDir . '/')) {
        continue;
    }
    $files[$file] = !isset($keep[strtolower($name)]);
    if ($parent = $class->getParentClass()) {
        $queue[] = $parent->getName();
    }
    foreach ($class->getInterfaceNames() as $interface) {
        $queue[] = $interface;
    }
    foreach ($class->getTraitNames() as $trait) {
        $queue[] = $trait;
    }
}

ksort($files);
$packages = [];
foreach ($files as $file => $strip) {
    // vendor/<org>/<package>/... becomes <org>/<package>/...
    $relative = substr($file, strlen($vendorDir) + 1);
    $target = $outDir . '/' . $relative;
    if (!is_dir(dirname($target))) {
        mkdir(dirname($target), 0777, true);
    }
    $source = (string) file_get_contents($file);
    file_put_contents($target, $strip ? strip_bodies($source) : $source);
    echo $relative, "\n";
    $packages[implode('/', array_slice(explode('/', $relative), 0, 2))] = true;
}

// The copies keep each package's license beside them.
foreach (array_keys($packages) as $package) {
    foreach (['LICENSE', 'LICENSE.md', 'LICENSE.txt'] as $name) {
        if (is_file("$vendorDir/$package/$name")) {
            copy("$vendorDir/$package/$name", "$outDir/$package/$name");
            break;
        }
    }
}

if ($installed) {
    $source = json_decode((string) file_get_contents("$vendorDir/composer/installed.json"), true);
    $packageList = [];
    foreach ($source['packages'] ?? $source as $package) {
        if (isset($packages[$package['name']])) {
            $packageList[] = array_intersect_key($package, array_flip(['name', 'version', 'type', 'autoload', 'install-path']));
        }
    }
    if (!is_dir("$outDir/composer")) {
        mkdir("$outDir/composer", 0777, true);
    }
    file_put_contents(
        "$outDir/composer/installed.json",
        json_encode(['packages' => $packageList], JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES) . "\n",
    );
}

/** The source with every function and method body replaced by `{}`. */
function strip_bodies(string $source): string
{
    $tokens = token_get_all($source);
    $out = '';
    $count = count($tokens);
    for ($i = 0; $i < $count; $i++) {
        $token = $tokens[$i];
        $out .= is_array($token) ? $token[1] : $token;
        if (!is_array($token) || $token[0] !== T_FUNCTION) {
            continue;
        }
        // Copy the signature up to the body's `{`, or to the `;` of an
        // abstract or interface method.
        $parens = 0;
        for ($i++; $i < $count; $i++) {
            $token = $tokens[$i];
            $text = is_array($token) ? $token[1] : $token;
            if ($text === '(') {
                $parens++;
            } elseif ($text === ')') {
                $parens--;
            } elseif ($parens === 0 && ($text === ';' || $text === '{')) {
                break;
            }
            $out .= $text;
        }
        if ($i >= $count || $tokens[$i] === ';') {
            $out .= ';';
            continue;
        }
        $depth = 0;
        for (; $i < $count; $i++) {
            $text = is_array($tokens[$i]) ? $tokens[$i][1] : $tokens[$i];
            if ($text === '{' || $text === '${' || (is_array($tokens[$i]) && $tokens[$i][0] === T_CURLY_OPEN) || (is_array($tokens[$i]) && $tokens[$i][0] === T_DOLLAR_OPEN_CURLY_BRACES)) {
                $depth++;
            } elseif ($text === '}') {
                $depth--;
                if ($depth === 0) {
                    break;
                }
            }
        }
        $out .= '{}';
    }

    return $out;
}
