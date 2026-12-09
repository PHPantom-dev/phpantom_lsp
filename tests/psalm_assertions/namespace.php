<?php
// Source: Psalm NamespaceTest.php
// Auto-extracted by scripts/extract_psalm_tests.php
// Do not edit manually — re-run the extraction script instead.

// Test: varsAreNotScoped
namespace A {
    $a = "1";
}
namespace B\C {
    $bc = "2";
}
namespace {
    echo $a . PHP_EOL;
    echo $bc . PHP_EOL;
}

namespace {
    assertType('\'1\'', $a);
    assertType('\'2\'', $bc);
}

// Test: namespaceRelativeNameInDocblock
namespace App\Model\Sub {
    final class Role {}
}

namespace App\Model {
    use Vendor\Sub;

    final class User {}

    /**
     * @param namespace\User $user
     * @return Namespace\Sub\Role
     */
    function roleOf($user) {
        return new namespace\Sub\Role();
    }

    $role = roleOf(new User());
}

namespace {
    assertType('App\\Model\\Sub\\Role', $role);
}

// Test: namespaceRelativeNameInDocblockOfGlobalNamespace
namespace {
    final class Logger {}

    /** @return namespace\Logger */
    function logger() {
        return new Logger();
    }

    $logger = logger();
}

namespace {
    assertType('Logger', $logger);
}

// Test: namespaceRelativeConstantWithANamespaceSegment
// Requires PHP 8.0
namespace App\namespace {
    const FLAG = 7;
}

namespace App {
    const FLAG = "wrong";

    final class Config {
        const LIMIT = namespace\namespace\FLAG;
    }

    $flag = namespace\namespace\FLAG;
    $limit = Config::LIMIT;
}

namespace {
    assertType('7', $flag);
    assertType('7', $limit); // SKIP: PHPantom gives no type
}
