<?php

/**
 * Compare two `phpantom_lsp analyze --resolutions` dumps of the same
 * project, typically one built from `main` and one from a branch.
 *
 * A diagnostic count only moves when a change adds or removes a report, so
 * a change that sends a call to a different declaration, or drops the
 * target of a call that never produced a diagnostic, goes unseen. This
 * lists, per reference:
 *
 *   - lost:    resolved in the base dump, unresolved (or gone) in the new one
 *   - changed: resolved in both, to different declarations
 *   - gained:  unresolved (or absent) in the base dump, resolved in the new one
 *
 * followed by how many member accesses each dump resolves.
 *
 * Usage:
 *   phpantom_lsp analyze --resolutions --project-root <dir> > base.txt
 *   (switch to the branch and rebuild)
 *   phpantom_lsp analyze --resolutions --project-root <dir> > new.txt
 *   php scripts/resolution-diff.php base.txt new.txt
 *
 * Exits 1 when a reference was lost or changed, 0 otherwise.
 */

if ($argc !== 3) {
    fwrite(STDERR, "usage: php {$argv[0]} <base-dump> <new-dump>\n");
    exit(2);
}

/**
 * Read a dump into `"location\tkind\tname" => target`, where an
 * unresolved target is `null`.
 *
 * @return array<string, ?string>
 */
function readDump(string $path): array
{
    $handle = fopen($path, 'r');
    if ($handle === false) {
        fwrite(STDERR, "cannot read {$path}\n");
        exit(2);
    }
    $references = [];
    while (($line = fgets($handle)) !== false) {
        $line = rtrim($line, "\r\n");
        if ($line === '') {
            continue;
        }
        $fields = explode("\t", $line);
        if (count($fields) !== 4) {
            fwrite(STDERR, "{$path}: not a resolution dump line: {$line}\n");
            exit(2);
        }
        [$location, $kind, $name, $target] = $fields;
        $key = "{$location}\t{$kind}\t{$name}";
        $target = $target === '-' ? null : $target;
        // Two references of the same kind and name at one position are
        // compared as one, with both targets.
        if (array_key_exists($key, $references)) {
            $target = implode(',', array_filter([$references[$key], $target], 'is_string')) ?: null;
        }
        $references[$key] = $target;
    }
    fclose($handle);

    return $references;
}

/**
 * The resolved and total member accesses (methods, properties and class
 * constants) in a dump.
 *
 * @param array<string, ?string> $references
 * @return array{int, int}
 */
function memberCoverage(array $references): array
{
    $resolved = 0;
    $total = 0;
    foreach ($references as $key => $target) {
        $kind = explode("\t", $key)[1];
        if ($kind === 'method' || $kind === 'property' || $kind === 'constant') {
            $total++;
            if ($target !== null) {
                $resolved++;
            }
        }
    }

    return [$resolved, $total];
}

function describe(string $key): string
{
    [$location, $kind, $name] = explode("\t", $key);

    return "{$location} {$kind} {$name}";
}

$base = readDump($argv[1]);
$new = readDump($argv[2]);

$lost = [];
$changed = [];
$gained = [];
foreach ($base as $key => $before) {
    $after = $new[$key] ?? null;
    if ($before === null) {
        if ($after !== null) {
            $gained[] = describe($key) . ": {$after}";
        }
    } elseif ($after === null) {
        $lost[] = describe($key) . ": {$before}" . (array_key_exists($key, $new) ? '' : ' (reference gone)');
    } elseif ($before !== $after) {
        $changed[] = describe($key) . ": {$before} -> {$after}";
    }
}
foreach ($new as $key => $after) {
    if ($after !== null && !array_key_exists($key, $base)) {
        $gained[] = describe($key) . ": {$after} (new reference)";
    }
}

foreach (['Lost' => $lost, 'Changed' => $changed, 'Gained' => $gained] as $title => $lines) {
    if ($lines === []) {
        continue;
    }
    echo "{$title} (" . count($lines) . "):\n";
    foreach ($lines as $line) {
        echo "  {$line}\n";
    }
    echo "\n";
}

foreach (['base' => $base, 'new' => $new] as $label => $references) {
    [$resolved, $total] = memberCoverage($references);
    $share = $total === 0 ? 0.0 : $resolved * 100 / $total;
    printf("Member accesses resolved (%s): %d/%d (%.1f%%)\n", $label, $resolved, $total, $share);
}
printf("Lost: %d, changed: %d, gained: %d\n", count($lost), count($changed), count($gained));

exit($lost === [] && $changed === [] ? 0 : 1);
