<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/isset_empty_array_key_exists_shape_key_on_static_prop_base.phpt. See README.md.
//
// isset()/!empty()/array_key_exists() shape-key narrowing on a nested array
// access now also works when the array base is a static-property receiver
// (`self::$data['key']`), not just a plain variable or instance property.

namespace MirIssetEmptyArrayKeyExistsShapeKeyOnStaticPropBase;

use function PHPStan\Testing\assertType;

class Config {
    /** @var array{name?: string} */
    public static array $data = [];

    /** @var array{sub?: array{name?: string}} */
    public static array $nested = [];

    public static function issetNarrowsStaticProp(): string {
        if (isset(self::$data['name'])) {
            assertType('array{name: string}', self::$data);
            $_ = 1;
            return self::$data['name'];
        }
        return 'default';
    }

    public static function notEmptyNarrowsStaticProp(): string {
        if (!empty(self::$data['name'])) {
            assertType('array{name: non-falsy-string}', self::$data); // SKIP A check on a key of an array property does not narrow the property (PHPantom gives `array{name?: string}`)
            $_ = 1;
            return self::$data['name'];
        }
        return 'default';
    }

    public static function arrayKeyExistsNarrowsStaticProp(): string {
        if (array_key_exists('name', self::$data)) {
            assertType('array{name: string}', self::$data);
            $_ = 1;
            return self::$data['name'];
        }
        return 'default';
    }

    public static function arrayKeyExistsNarrowsNestedStaticPropBase(): string {
        if (array_key_exists('name', self::$nested['sub'])) {
            assertType('array{sub: array{name: string}}', self::$nested); // SKIP A check on a key of an array property does not narrow the property (PHPantom gives `array{sub?: array{name?: string}}`)
            $_ = 1;
            return self::$nested['sub']['name'];
        }
        return 'default';
    }
}
