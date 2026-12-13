<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/unbound_class_template_return_falls_back_to_native_hint.phpt. See README.md.
//
// A bare receiver leaves a class `@template T` unbound; a method returning
// `@return T` with a native hint yields the native type to the caller. Bound
// receivers still substitute, and a template in the caller's own scope stays
// raw.

namespace MirUnboundClassTemplateReturnFallsBackToNativeHint;

use function PHPStan\Testing\assertType;

class Config {}
final class SpanConfig extends Config {}

/** @template T */
final class Configurator {
    /** @return T */
    public function resolve(string $scope): Config { return new SpanConfig(); }

    /** @return T|null */
    public function maybe(string $scope): ?Config { return null; }

    /** @return T */
    public function viaSelf(): Config {
        $r = $this->resolve('x');
        assertType('T', $r);
        return $r;
    }
}

/** @template T of Config */
final class BoundConfigurator {
    /** @return T */
    public function resolve(): Config { return new SpanConfig(); }
}

final class Holder {
    private Config $config;
    private ?Config $maybe = null;

    public function __construct(?Configurator $c = null, ?BoundConfigurator $b = null) {
        $this->config = $c ? $c->resolve('x') : new SpanConfig();
        $this->maybe = $c?->maybe('x');
        if ($b !== null) {
            $r = $b->resolve();
            assertType('Config', $r);
            $this->config = $r;
        }
    }

    /** @param Configurator<SpanConfig> $c */
    public function bound(Configurator $c): SpanConfig {
        $r = $c->resolve('x');
        assertType('SpanConfig', $r);
        return $r;
    }

    public function bare(Configurator $c): Config {
        $r = $c->resolve('x');
        assertType('Config', $r); // SKIP An unbound class template in a return type does not fall back to the native return type (PHPantom gives `SpanConfig`)
        return $r;
    }

    public function bareNullable(Configurator $c): Config {
        $r = $c->maybe('x');
        assertType('Config|null', $r); // SKIP An unbound class template in a return type does not fall back to the native return type (PHPantom gives `mixed`)
        return $r;
    }
}
