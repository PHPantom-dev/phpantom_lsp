<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/isset_empty_array_key_exists_shape_key_on_property_base.phpt. See README.md.
//
// isset()/!empty()/array_key_exists() shape-key narrowing on a nested array
// access now also works when the array base is a property receiver
// (`$this->data['key']`), not just a plain variable.

namespace MirIssetEmptyArrayKeyExistsShapeKeyOnPropertyBase;

use function PHPStan\Testing\assertType;

class Config {
    /** @var array{name?: string} */
    public array $data = [];

    /** @var array{sub?: array{name?: string}} */
    public array $nested = [];

    public function issetNarrowsProp(): string {
        if (isset($this->data['name'])) {
            assertType('array{name: string}', $this->data);
            $_ = 1;
            return $this->data['name'];
        }
        return 'default';
    }

    public function notEmptyNarrowsProp(): string {
        if (!empty($this->data['name'])) {
            assertType('array{name: non-falsy-string}', $this->data); // SKIP A check on a key of an array property does not narrow the property (PHPantom gives `array{name?: string}`)
            $_ = 1;
            return $this->data['name'];
        }
        return 'default';
    }

    public function arrayKeyExistsNarrowsProp(): string {
        if (array_key_exists('name', $this->data)) {
            assertType('array{name: string}', $this->data);
            $_ = 1;
            return $this->data['name'];
        }
        return 'default';
    }

    public function arrayKeyExistsNarrowsNestedPropBase(): string {
        if (array_key_exists('name', $this->nested['sub'])) {
            assertType('array{sub: array{name: string}}', $this->nested); // SKIP A check on a key of an array property does not narrow the property (PHPantom gives `array{sub?: array{name?: string}}`)
            $_ = 1;
            return $this->nested['sub']['name'];
        }
        return 'default';
    }
}
