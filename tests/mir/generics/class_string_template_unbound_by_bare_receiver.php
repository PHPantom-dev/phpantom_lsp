<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/class_string_template_unbound_by_bare_receiver.phpt. See README.md.
//
// A class-string<T> property or return read through a bare receiver widens
// to the template's bound instead of leaking T as a class name; bound
// receivers and in-scope reads keep T.

namespace MirClassStringTemplateUnboundByBareReceiver;

use function PHPStan\Testing\assertType;
use ReflectionClass;

interface HasEvents {
    public static function events(): array;
}

final class Subscriber implements HasEvents {
    public static function events(): array { return []; }
}

/** @template T of object */
class Box {
    /** @var class-string<T> */
    public string $name;
    /** @var interface-string<T> */
    public string $contract;

    /**
     * @param class-string<T> $name
     * @param interface-string<T> $contract
     */
    public function __construct(string $name, string $contract) {
        $this->name = $name;
        $this->contract = $contract;
    }

    /** @return class-string<T> */
    public function getName(): string {
        $own = $this->name;
        assertType('class-string<T>', $own);
        return $this->name;
    }
}

/** @template T of HasEvents */
class EventBox {
    /** @var class-string<T> */
    public string $name;

    /** @param class-string<T> $name */
    public function __construct(string $name) {
        $this->name = $name;
    }
}

class Registry {
    /** @var class-string<Subscriber> */
    public string $subscriber = Subscriber::class;
}

function bare(Box $box, EventBox $events, Registry $registry): void {
    $name = $box->name;
    assertType('class-string<object>', $name); // mir says `class-string`; the same type.
    $contract = $box->contract;
    assertType('interface-string<object>', $contract); // mir says `interface-string`; the same type.
    $returned = $box->getName();
    assertType('class-string<object>', $returned); // mir says `class-string`; the same type.
    if (is_subclass_of($box->name, HasEvents::class)) {
        print_r($box->name::events());
        print_r($box->getName()::events());
    }

    $bounded = $events->name;
    assertType('class-string<HasEvents>', $bounded);
    print_r($events->name::events());

    $literal = $registry->subscriber;
    assertType('class-string<Subscriber>', $literal);
}

/** @param Box<Subscriber> $box */
function bound(Box $box): void {
    $name = $box->name;
    assertType('class-string<Subscriber>', $name);
    print_r($box->getName()::events());
}

function reflection(ReflectionClass $class): void {
    $name = $class->name;
    assertType('class-string<object>', $name); // mir says `class-string`; the same type.
    if ($class->isSubclassOf(HasEvents::class)) {
        print_r($class->name::events());
    }
}
