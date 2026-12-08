<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/ini-get/ini.php. See README.md.

declare(strict_types=1);

namespace App;


final class Memory
{
    public function limit(): int
    {
        return ini_parse_quantity(ini_get('memory_limit'));
    }

    /** @param 'memory_limit'|'precision' $either */
    public function types(string $name, string $either, bool $flag): void
    {
        assertType('string', ini_get('date.timezone'));
        assertType('string', ini_get('max_memory_limit'));
        assertType('string', ini_get($either));
        assertType('string|false', ini_get($flag ? 'memory_limit' : 'display_errors'));
        assertType('string|false', ini_get('display_errors'));
        assertType('string|false', ini_get($name));
    }
}
