<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/class_exists_narrows_static_property.phpt. See README.md.
//
// `class_exists(self::$prop)`/`interface_exists(self::$prop)` narrow a
// static-property argument to class-string/interface-string, like their
// var/instance-property counterparts already do.

use function PHPStan\Testing\assertType;

class Foo {}
interface Bar {}

class Container {
    private static string $className = 'Foo';
    private static string $interfaceName = 'Bar';

    public static function testClassExists(): void {
        if (class_exists(self::$className)) {
            assertType('class-string', self::$className);
            $_ = self::$className;
        }
    }

    public static function testInterfaceExists(): void {
        if (interface_exists(self::$interfaceName)) {
            assertType('class-string', self::$interfaceName); // mir says `interface-string`; PHPantom narrows to `class-string`.
            $_ = self::$interfaceName;
        }
    }
}
